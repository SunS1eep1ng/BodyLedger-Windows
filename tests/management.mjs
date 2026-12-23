// Full management QA. Every process receives an isolated data directory.
// Optional real inputs MUST be read-only copies. No health records in stdout.
import assert from 'node:assert/strict'
import { spawnSync, spawn } from 'node:child_process'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { randomUUID, createHash } from 'node:crypto'
import { mkdtempSync, readFileSync, statSync, rmSync, copyFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { tmpdir } from 'node:os'
const exe = resolve(process.argv[2] || 'src-tauri/target/debug/bodyledger-mcp.exe')
const root = mkdtempSync(join(tmpdir(), 'BodyLedger 管理测试 '))
const conf = (name) => ({
  env: { ...process.env, BODYLEDGER_DATA_DIR: join(root, name) },
  cwd: root,
  windowsHide: true,
})
function cli(args, p, negative = false, name = 'main') {
  const result = spawnSync(exe, args, {
    ...conf(name),
    encoding: 'utf8',
    input: JSON.stringify(p),
    maxBuffer: 32e6,
    timeout: 20000,
  })
  assert.ifError(result.error)
  if (result.status !== (negative ? 1 : 0))
    throw Error(
      'unexpected ' +
        args.at(-1) +
        ' exit ' +
        result.status +
        ' ' +
        (result.stderr ? JSON.parse(result.stderr).code : ''),
    )
  const output = JSON.parse(negative ? result.stderr : result.stdout)
  if (negative) assert(output.code && output.reason && output.recovery)
  return output
}
const id = cli(['--status']).ledgerId
const auth = ['--full', '--expect', id]
const shell = (name, p = {}, fail = false) => cli([...auth, '--call', name], p, fail)
const status = () => cli([...auth, '--status'])
const child = spawn(exe, auth, { ...conf('main'), stdio: ['pipe', 'pipe', 'inherit'] })
const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]()
let seq = 0
const closed = once(child, 'close')
const timeout = setTimeout(() => child.kill(), 140000)
async function rpc(method, params = {}, notification = false) {
  const id = notification ? undefined : ++seq
  child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n')
  if (notification) return
  for (;;) {
    const { value, done } = await lines.next()
    assert(!done)
    const msg = JSON.parse(value)
    if (msg.id === id) {
      if (msg.error) throw Error(method + ' RPC ' + msg.error.code)
      return msg.result
    }
  }
}
async function call(name, p = {}, failure = false) {
  const result = await rpc('tools/call', { name, arguments: p })
  const data = result.structuredContent
  if (Boolean(result.isError) !== failure)
    throw Error(
      'unexpected ' + name + ' ' + (data?.code || 'success') + ' ' + (data?.reason?.slice(0, 100) || ''),
    )
  if (failure) assert(data.code && data.recovery && data.reason)
  return data
}
const ref = ({ id, rev }) => ({ id, rev })
const query = async (kind, args = {}) => (await call('record_query', { kind, ...args })).records
const save = (kind, value) => ({ action: 'save', kind, value })
const apply = (p, v) => ({
  ...p,
  batch: v.batch,
  version: v.version,
  confirmed: true,
  requestId: randomUUID(),
})
async function batch(...operations) {
  const p = { operations }
  const trial = await call('batch_preview', p)
  const request = apply(p, trial)
  const out = await call('batch_commit', request)
  assert.deepEqual(out, await call('batch_commit', request))
  assert.equal(out.version, status().revision)
  return out
}
const undo = (batch) =>
  call('import_undo', { batch, confirmed: true, version: status().revision, requestId: randomUUID() })
async function load(p) {
  const v = await call('import_preview', p)
  assert(v.canCommit, 'unresolved conflicts')
  return call('import_commit', apply(p, v))
}
const checksum = (p) => createHash('sha256').update(readFileSync(p)).digest('hex')
const date = '2024-05-06',
  other = '2024-05-07'
try {
  await rpc('initialize', {
    protocolVersion: '2025-11-25',
    capabilities: {},
    clientInfo: { name: 'local-qa', version: '1' },
  })
  await rpc('notifications/initialized', {}, true)
  const tools = (await rpc('tools/list')).tools
  assert.deepEqual(
    tools.map((t) => t.name).sort(),
    cli([...auth, '--tools'])
      .tools.map((t) => t.name)
      .sort(),
  )
  assert.equal(tools.length, 35)
  assert.equal((await call('batch_commit', { bad: true }, true)).code, 'INVALID_INPUT')
  assert.equal((await call('record_query', { limit: 'invalid' }, true)).code, 'INVALID_INPUT')
  for (const { name } of tools) {
    assert.deepEqual(
      cli([...auth, '--schema', name]).inputSchema,
      tools.find((t) => t.name === name).inputSchema,
    )
  }
  const malformed = await call('import_validate', {
    format: 'markdown',
    libraryText: '| P123 |',
    logText: 'x',
  })
  assert(!malformed.canCommit && malformed.report.unrecognized.length > 0)
  for (const flags of [['--daily'], ['--read-only']]) {
    for (const name of [
      'import_commit',
      'backup_create',
      'record_query',
      'batch_commit',
      'photo_get',
      'backup_restore',
      'desktop_update',
      'sync_now',
      'desktop_preferences',
    ])
      assert.equal(cli([...flags, '--call', name], {}, true).code, 'PERMISSION_DENIED')
  }
  assert.equal(cli(['--full', '--status'], {}, true).code, 'LEDGER_MISMATCH')
  assert.equal((await call('ledger_status')).mode, 'full')
  assert.equal((await call('ledger_status')).ledgerId, id)
  const local = await call('desktop_preferences')
  assert.equal(local.notificationsSuppressed, true)
  assert.equal(local.tray, false)
  const tray = { version: local.version, tray: true, confirmed: true, requestId: randomUUID() }
  const changedTray = await call('desktop_update', tray)
  assert(changedTray.tray)
  assert.deepEqual(shell('desktop_update', tray), changedTray)
  assert.deepEqual(shell('desktop_preferences'), changedTray)
  assert.equal(
    shell('desktop_update', { ...tray, tray: false, requestId: randomUUID() }, true).code,
    'STALE_VERSION',
  )
  const test = {
    version: changedTray.version,
    testNotification: true,
    confirmed: true,
    requestId: randomUUID(),
  }
  await call('desktop_update', { ...test, message: '禁止自定义通知' }, true)
  await call('desktop_update', { ...test, tray: true }, true)
  const notification = shell('desktop_update', test)
  assert.equal(notification.notification, 'simulated')
  assert.deepEqual(await call('desktop_update', test), notification)
  assert.equal(
    (
      await call('desktop_update', {
        ...tray,
        version: notification.version,
        tray: false,
        requestId: randomUUID(),
      })
    ).tray,
    false,
  )
  console.log(
    'Discovery and isolation passed. MCP and CLI expose the same ' + tools.length + ' management tools.',
  )
  if (process.env.BODYLEDGER_LEGACY_DIR) {
    const dir = process.env.BODYLEDGER_LEGACY_DIR
    const log = join(dir, '减脂与体成分追踪.md'),
      library = join(dir, '食物库.md')
    for (const path of [log, library]) assert(!(statSync(path).mode & 0o222), 'use read-only source copies')
    const hashes = [checksum(log), checksum(library)]
    const p = { format: 'markdown', log, library }
    const journal = readFileSync(log, 'utf8'),
      foods = readFileSync(library, 'utf8')
    const lines = journal
      .split(/\r?\n/)
      .filter((t) => /^\| 20\d\d-/.test(t))
      .map((t) =>
        t
          .split('|')
          .slice(1, -1)
          .map((s) => s.trim()),
      )
    const weights = lines.filter((t) => t.length === 14 && Number(t[1]) > 0)
    const [current, existingWeight] = weights.at(-1)
    const recorded = await call('measure_save', {
      requestId: randomUUID(),
      value: { date: current, weight: Number(existingWeight), morning: true, include: false },
    })
    const before = status().revision
    const trial = shell('import_preview', p)
    const raw = await call('import_validate', { format: 'markdown', logText: journal, libraryText: foods })
    assert.deepEqual(raw.report, trial.report)
    assert.equal(before, status().revision)
    assert(trial.canCommit)
    assert.equal(trial.report.duplicates, 1)
    assert(trial.changes.some((r) => r.action === 'skip' && r.id === recorded.id))
    const commit = apply(p, trial)
    const imported = await call('import_commit', commit)
    assert.deepEqual(imported, shell('import_commit', commit))
    assert(statSync(imported.backup).size > 0)
    const profile = (await query('profile'))[0]
    assert(profile.baseline && profile.training && profile.diet && profile.background && profile.rules)
    const measures = await query('measure')
    const base = profile.baseline.match(/(\d{4}-\d\d-\d\d).*?([\d.]+)\s*kg/)
    assert(measures.some((x) => x.date === base[1] && x.weight === Number(base[2]) && x.include === false))
    for (const observation of weights) {
      const measure = measures.find((m) => m.date === observation[0] && m.weight === Number(observation[1]))
      assert(measure)
      const correction = observation[13].match(/折算约?\s*([\d.]+)\s*[-–—~至]\s*([\d.]+)/)
      if (correction)
        assert(
          measure.low === Number(correction[1]) &&
            measure.high === Number(correction[2]) &&
            measure.include === false,
        )
    }
    const matched = await query('measure', { date: current })
    assert.equal(matched.length, 1)
    assert.deepEqual(matched[0], recorded)
    const meals = await query('meal')
    assert.equal(meals.length, trial.report.meals)
    const labels = (await query('food', { limit: 500 })).filter((f) => f.id.startsWith('legacy-'))
    const sourceFoods = foods.split(/\r?\n/).filter((l) => /^\|\s*(?:[PE]\d+|\d{6})(?:\s|\|)/.test(l))
    assert.equal(labels.length, sourceFoods.length)
    for (const food of labels) {
      assert(sourceFoods.includes(food.legacyRaw))
      const cells = food.legacyRaw
        .split('|')
        .slice(1, -1)
        .map((s) => s.trim())
      assert.equal(food.code, cells[0].split(/\s/)[0])
      const columns =
        food.source === 'label' ? [5, 6, 7, 8] : food.source === 'usda' ? [2, 3, 4, 7] : [2, 3, 4, 5]
      for (const [j, key] of ['kcal', 'protein', 'fat', 'carbs'].entries()) {
        const field = cells[columns[j]].replace(/^约/, '')
        if (/^\d+(\.\d+)?$/.test(field))
          assert(Math.abs(Number(field) - food[key]) < 0.011, food.code + ' ' + key)
      }
      if (food.source === 'label') {
        assert([food.brand, food.name].filter(Boolean).join(' ') === cells[1])
        assert(
          (food.package ?? '') === cells[2] && (food.state ?? '') === cells[3],
          JSON.stringify([
            food.code,
            food.package?.length,
            cells[2].length,
            food.state?.length,
            cells[3].length,
          ]),
        )
        assert(cells[3].toLowerCase().includes(food.unit.toLowerCase()))
        assert((food.note || '') === cells[11])
      }
      if (food.source === 'estimate') {
        assert((food.note || '') === cells[6])
        const range = cells[2].match(/([\d.]+)\s*[-–—~至]\s*([\d.]+)/)
        if (range) assert(food.minKcal === +range[1] && food.maxKcal === +range[2])
      }
    }
    const sourceItems = lines.filter((t) => t.length === 9)
    assert.equal(meals.flatMap((m) => m.items).length, sourceItems.length)
    for (const meal of meals)
      for (const item of meal.items) {
        const cells = item.legacyRaw
          .split('|')
          .slice(1, -1)
          .map((s) => s.trim())
        assert(cells[0] === meal.date && cells[1] === meal.name && cells[2].split(' ')[0] === item.food.code)
        assert(cells[3] === item.portion && cells[8] === item.note)
        assert(cells[3].toLowerCase().includes(item.unit.toLowerCase()))
        for (const [i, key] of ['kcal', 'protein', 'fat', 'carbs'].entries())
          assert(item[key] === Number(cells[4 + i].replace(/^约/, '')))
        const range = cells[8].match(/([\d.]+)\s*[-–—~至]\s*([\d.]+)\s*kcal/)
        if (range) assert(item.minKcal === +range[1] && item.maxKcal === +range[2])
      }
    for (const day of trial.report.nutrition) {
      const actual = await call('day_summary', { date: day.date })
      assert.deepEqual(day.after, day.expected)
      assert.deepEqual(actual.total, day.expected)
    }
    const sourceDay = weights.find((t) => t[7] && t[10] && /补觉|午睡|小睡/.test(t[13]))
    const daily = (await query('daily', { date: sourceDay[0] }))[0]
    const nap = sourceDay[13].match(/(?:补觉|午睡|小睡)\s*([\d.]+)/)
    assert(
      daily.steps === Number(sourceDay[7]) &&
        daily.sleep === Number(sourceDay[10]) &&
        daily.nap === Number(nap[1]) &&
        daily.training === false,
    )
    const goal = (await query('target')).find((r) => r.legacyRaw)
    const goalFields = goal.legacyRaw
      .split('|')
      .slice(1, -1)
      .map((s) => s.trim())
    assert(
      goal.flexMeals === 1 &&
        goal.weekly === parseFloat(goalFields[5]) &&
        goal.kcal === parseFloat(goalFields[1]) &&
        goal.carbs === parseFloat(goalFields[4]),
    )
    for (const [i, k, low, high] of [
      [2, 'protein', 'pMin', 'pMax'],
      [3, 'fat', 'fMin', 'fMax'],
    ]) {
      const [target, min, max] = goalFields[i].match(/[\d.]+/g).map(Number)
      assert(goal[k] === target && goal[low] === min && goal[high] === max)
    }
    const repeated = await load(p)
    assert(repeated.unchanged && repeated.report.added === 0)
    const extra = {
      format: 'markdown',
      logText: journal + '\n| 2024-04-02 | 补记 | P001 食物 | 10 g | 20 | 1 | 0 | 4 | 追加示例 |\n',
      libraryText: foods,
    }
    const second = await load(extra)
    assert.equal(second.report.added, 1)
    assert.equal((await query('meal')).length, meals.length + 1)
    await undo(second.batch)
    assert.equal((await query('meal')).length, meals.length)
    assert.equal((await call('import_status', { batch: second.batch })).batches[0].status, 'undone')
    assert.equal((await call('import_status', { batch: imported.batch })).batches[0].status, 'active')
    assert.deepEqual(hashes, [checksum(log), checksum(library)])
    console.log(
      'Read-only migration verified',
      JSON.stringify({
        foods: labels.length,
        meals: meals.length,
        items: sourceItems.length,
        days: trial.report.matchedDays,
        added: trial.report.added,
        duplicates: trial.report.duplicates,
        missing: trial.report.missing.length,
        delta: trial.report.nutrition.map((d) => d.difference),
      }),
    )
  }

  let profile = (await query('profile'))[0]
  let plan = {
    date,
    phase: '阶段 A',
    kcal: 2000,
    protein: 150,
    pMin: 135,
    pMax: 165,
    fat: 60,
    fMin: 55,
    fMax: 65,
    carbs: 215,
    weekly: 14000,
    flexMeals: 2,
    rules: '按周预算',
  }
  const reminder = {
    topic: 'meal',
    meal: '午餐',
    clock: '12:00',
    days: [1, 2, 3, 4, 5, 6, 7],
    delivery: 'agent',
    enabled: false,
  }
  const p = await batch(
    save('profile', { ...(profile ? ref(profile) : {}), name: '模拟档案', preferences: '偏好' }),
    save('target', plan),
    save('reminder', reminder),
  )
  assert((await query('profile'))[0].preferences === '偏好')
  const target = p.results[1].records[0]
  const rule = p.results[2].records[0]
  assert.equal((await call('day_summary', { date })).goal.phase, '阶段 A')
  const revised = await batch(
    save('target', { ...ref(target), flexMeals: 1, date: '2024-05-05' }),
    save('reminder', { ...ref(rule), clock: '13:00' }),
  )
  assert.equal((await call('day_summary', { date })).week.budget, 14000)
  assert.equal((await query('reminder'))[0].clock, '13:00')
  await batch({ action: 'delete', kind: 'reminder', value: ref(revised.results[1].records[0]) })
  assert.equal((await query('reminder')).length, 0)
  const byCode = async (code) => (await query('food', { query: code })).find((f) => f.code === code)
  const egg = await byCode('173424'),
    rice = await byCode('168930')
  assert(egg.kcal === 155 && rice.kcal === 130)
  const meal = (date, name) => ({
    date,
    name,
    items: [
      { foodId: egg.id, unit: 'g', qty: 100 },
      { foodId: rice.id, unit: 'g', qty: 150 },
    ],
  })
  const forecast = {
    operations: [save('meal', meal('2099-01-01', '计划1')), save('meal', meal('2099-01-01', '计划2'))],
  }
  const projected = await call('batch_preview', forecast)
  assert.equal(projected.days[0].total.kcal, 700)
  await call('batch_commit', apply(forecast, projected), true)
  assert.equal((await query('meal', { date: '2099-01-01' })).length, 0)
  const m = await batch(save('meal', meal(date, '正餐')), save('meal', meal(date, '加餐')))
  assert.equal(m.days[0].total.kcal, 700)
  const first = m.results[0].records[0]
  const edit = await batch({ action: 'item', ...ref(first), index: 0, value: { qty: 50 } })
  assert.equal(edit.days[0].total.kcal, 622.5)
  const changed = edit.results[0].records[0]
  const split = await batch({ action: 'split', ...ref(changed), indices: [1], time: '23:55', date: other })
  const [a, b] = split.results[0].records
  assert.equal(b.kcal, 195)
  assert.equal(b.time, '23:55')
  const moved = (await batch({ action: 'move', ...ref(b), date })).results[0].records[0]
  assert.equal(moved.time, '23:55')
  const merged = (await batch({ action: 'mergeMeals', ...ref(a), other: ref(moved) })).results[0].records[0]
  assert.deepEqual(merged.items, changed.items)
  await call(
    'import_undo',
    { batch: merged.id, version: status().revision, confirmed: true, requestId: randomUUID() },
    true,
  )
  const logDate = '2023-03-12'
  const snack = (qty) => ({ date: logDate, items: [{ foodId: rice.id, qty, unit: 'g' }] })
  const value = { ...snack(60), time: '23:40' }
  assert.equal((await call('meal_preview', { value })).meal.time, value.time)
  assert.equal((await call('meal_save', { value, requestId: randomUUID() })).record.time, value.time)
  const history = {
    format: 'records',
    records: [
      { kind: 'meal', ...snack(70), time: '01:15' },
      { kind: 'meal', ...snack(75), time: '01:15' },
      { kind: 'meal', ...snack(80) },
    ],
  }
  assert.equal((await load(history)).report.added, 3)
  assert((await load(history)).unchanged)
  const times = (rows) => rows.map((r) => r.time ?? '').sort()
  const expectedTimes = ['', '01:15', '01:15', '23:40']
  assert.deepEqual(times(await query('meal', { date: logDate })), expectedTimes)
  const snap = await call('backup_create')
  assert((await call('import_history')).batches.some((b) => b.type === 'batch'))
  assert((await call('backup_list')).backups.some((b) => b.path === snap.path))
  const deleted = await batch({ action: 'delete', kind: 'meal', value: ref(merged) })
  assert.equal((await query('meal', { date })).length, 1)
  const absent = deleted.results[0].records[0]
  await batch({ action: 'restore', ...ref(absent) })
  assert.equal((await query('meal', { date })).length, 2)
  const paused = { operations: [save('daily', { date, sleep: 7, steps: 1300 })] }
  const stale = await call('batch_preview', paused)
  await batch(save('daily', { date, sleep: 6, steps: 0 }))
  assert.equal((await call('batch_commit', apply(paused, stale), true)).code, 'STALE_VERSION')
  const conflict = { format: 'records', records: [{ kind: 'daily', date, sleep: 8, nap: 1 }] }
  const clash = await call('import_preview', conflict)
  assert.equal(clash.report.conflicts, 1)
  await call('import_commit', apply(conflict, clash), true)
  const fix = { ...conflict, resolutions: [{ index: 0, action: 'merge' }] }
  const decision = await call('import_resolve_conflicts', fix)
  const fixed = await call('import_commit', apply(fix, decision))
  const readDay = async () => (await query('daily', { date }))[0]
  assert.equal((await readDay()).sleep, 6)
  assert.equal((await readDay()).nap, 1)
  await undo(fixed.batch)
  assert.equal((await readDay()).nap, undefined)
  const replaced = await load({ ...conflict, resolutions: [{ index: 0, action: 'overwrite' }] })
  assert.equal((await readDay()).sleep, 8)
  await undo(replaced.batch)
  assert.equal((await readDay()).steps, 0)
  const keep = await load({ ...conflict, strategy: 'missing' })
  assert(keep.unchanged)
  const csv = await load({
    format: 'csv',
    text: 'kind,date,weight,waist,morning,include\nmeasure,2024-01-02,71.2,73,true,true\n',
  })
  assert.equal(csv.report.added, 1)
  const allowed = await load({
    format: 'records',
    records: [{ kind: 'measure', date: '2024-01-02', weight: 71.2 }],
    resolutions: [{ index: 0, action: 'duplicate' }],
  })
  assert.equal((await query('measure', { date: '2024-01-02' })).length, 2)
  await undo(allowed.batch)
  const bad = await call('import_preview', {
    format: 'records',
    records: [
      { kind: 'measure', date: '2024-02-01', weight: 80 },
      { kind: 'daily', date, steps: -1 },
    ],
  })
  assert.equal(bad.report.unrecognized.length, 1)
  assert(!bad.canCommit)
  const originalRevision = status().revision
  const invalidRows = {
    format: 'records',
    records: [
      { kind: 'daily', date: '2023-01-01', steps: 123 },
      { kind: 'measure', date: '2023-01-01', weight: 76, waisst: 12 },
    ],
  }
  const invalidPlan = await call('import_preview', invalidRows)
  assert(!invalidPlan.canCommit && invalidPlan.report.unrecognized[0].reason.includes('waisst'))
  await call('import_commit', apply(invalidRows, invalidPlan), true)
  assert.equal(status().revision, originalRevision)
  assert.equal((await query('daily', { date: '2023-01-01' })).length, 0)
  const generated = {
    format: 'records',
    records: [
      {
        kind: 'meal',
        name: '早茶',
        date: '2023-02-02',
        items: [{ foodId: 'test-food', qty: 100, unit: 'g' }],
      },
      {
        kind: 'food',
        id: 'test-food',
        name: '试样',
        unit: 'g',
        basis: 100,
        kcal: 140,
        protein: 10,
        fat: 4,
        carbs: 16,
        source: 'measured',
      },
    ],
  }
  const loaded = await load(generated)
  assert.equal((await query('meal', { date: '2023-02-02' }))[0].kcal, 140)
  assert((await load(generated)).unchanged)
  await undo(loaded.batch)
  assert.equal((await query('measure', { date: '2024-02-01' })).length, 0)
  const food = {
    name: '重复试样',
    basis: 100,
    unit: 'g',
    source: 'label',
    kcal: 100,
    carbs: 20,
    protein: 5,
    fat: 0,
  }
  const fs = await batch(save('food', food), save('food', { ...food, alias: '别名', kcal: 110 }))
  const [x, y] = fs.results.map((r) => r.records[0])
  const eaten = { date, name: '测试餐', items: [{ qty: 100, unit: 'g', foodId: y.id }] }
  const eatenId = (await batch(save('meal', eaten))).results[0].records[0].id
  assert((await call('integrity_check')).duplicates.length > 0)
  const combined = await batch({ action: 'mergeFoods', ...ref(x), other: ref(y) })
  const after = (await query('meal', { id: eatenId }))[0]
  assert(after.items[0].foodId === x.id && after.kcal === 110 && after.items[0].food.kcal === 110)
  assert.equal((await query('food', { id: y.id, deleted: true })).length, 1)
  await undo(combined.batch)
  assert.equal((await query('food', { id: y.id })).length, 1)
  assert((await call('operation_history')).events.length > 0)
  const image =
    'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII='
  const photo = (await batch(save('photo', { date, image, pose: '侧面' }))).results[0].records[0]
  assert.equal((await call('photo_get', { id: photo.id })).image, image)
  const revisedPhoto = (await batch(save('photo', { ...ref(photo), pose: '正面' }))).results[0].records[0]
  await batch({ action: 'undo', ...ref(revisedPhoto) })
  assert.equal((await query('photo'))[0].pose, '侧面')
  const imagePath = join(root, '测试图片.png')
  const withImage = {
    operations: [
      save('photo', { date: other, imagePath, pose: '正面' }),
      save('food', { ...ref((await query('food', { id: x.id }))[0]), imagePath }),
    ],
  }
  writeFileSync(imagePath, 'invalid image')
  await call('batch_preview', withImage, true)
  const badExt = join(root, '文件.txt')
  copyFileSync(resolve('src-tauri/icons/128x128.png'), badExt)
  await call('batch_preview', { operations: [save('photo', { date, imagePath: badExt })] }, true)
  copyFileSync(badExt, imagePath)
  const initial = shell('batch_preview', withImage)
  writeFileSync(imagePath, Buffer.from(image.split(',')[1], 'base64'))
  await call('batch_commit', apply(withImage, initial), true)
  assert.equal((await query('photo', { date: other })).length, 0)
  const reviewed = await call('batch_preview', withImage)
  assert.notEqual(reviewed.batch, initial.batch)
  const receipt = shell('batch_commit', apply(withImage, reviewed))
  for (const {
    records: [row],
  } of receipt.results) {
    assert(!JSON.stringify(row).includes('测试图片'))
    const stored = (await query(row.kind, { id: row.id }))[0]
    assert(!('imagePath' in stored))
    const jpeg = await call('photo_get', { id: row.id })
    assert.match(jpeg.image, /^data:image\/jpeg;base64,\/9j\//)
  }
  const activity = (
    await batch(
      save('daily', { date: other, training: true, cardio: true, trainingMinutes: 60, cardioMinutes: 25 }),
    )
  ).results[0].records[0]
  const cleared = (await batch(save('daily', { ...ref(activity), training: null, cardio: null }))).results[0]
    .records[0]
  for (const k of ['training', 'trainingMinutes', 'cardio', 'cardioMinutes']) assert(cleared[k] == null)
  for (const metric of [
    'weight',
    'bodyFat',
    'waist',
    'chest',
    'kcal',
    'booked',
    'protein',
    'steps',
    'training',
    'trainingMinutes',
    'restHr',
    'sleep',
    'fatigue',
  ]) {
    const input = { metric, start: date, end: other }
    assert.deepEqual(shell('stats', input), await call('stats', input))
  }
  console.log(
    'Desktop preferences, notification simulation, local image paths, activity clearing and 13 trends passed.',
  )
  const restore = { confirmed: true, path: snap.path, version: status().revision, requestId: randomUUID() }
  const recovered = await call('backup_restore', restore)
  assert(statSync(recovered.safety).size > 0)
  assert.deepEqual(await call('backup_restore', restore), recovered)
  assert.deepEqual(times(await query('meal', { date: logDate })), expectedTimes)
  assert.equal((await query('daily', { date })).length, 0)
  assert.equal((await query('meal', { date })).length, 2)
  for (const ext of ['csv', 'json']) {
    const path = join(root, '导出.' + ext)
    const exported = await call('export_data', { path })
    const fresh = cli(['--status'], undefined, false, ext)
    const params = ['--full', '--expect', fresh.ledgerId, '--call']
    const src = { format: ext, path }
    const verified = cli([...params, 'import_preview'], src, false, ext)
    assert(verified.canCommit, 'export not round-trippable ' + ext)
    assert.equal(verified.report.added, exported.count)
    cli([...params, 'import_commit'], apply(src, verified), false, ext)
    const imported = cli([...params, 'record_query'], { kind: 'meal', date: logDate }, false, ext)
    assert.deepEqual(times(imported.records), expectedTimes)
    assert.equal(cli([...params, 'day_summary'], { date }, false, ext).total.kcal, 622.5)
  }
  assert((await call('integrity_check')).consistent)
  // A restore can reuse a row revision even though the two edits differ.
  const measured = await call('measure_save', { requestId: randomUUID(), value: { date, weight: 73 } })
  const point = shell('backup_create')
  const patchWeight = (row, weight, version) => ({
    confirmed: true,
    requestId: randomUUID(),
    version,
    value: { date, ...ref(row), weight },
  })
  const change = await call('measure_save', patchWeight(measured, 74, status().revision))
  const old = patchWeight(change, 75, status().revision)
  const recovery = shell('backup_restore', {
    path: point.path,
    confirmed: true,
    version: old.version,
    requestId: randomUUID(),
  })
  const recent = await call('records', { kind: 'measure', date })
  assert.equal(recent.version, recovery.version)
  const fresh = shell('measure_save', patchWeight(measured, 76, recent.version))
  assert.equal(fresh.rev, change.rev)
  assert.equal((await call('measure_save', old, true)).code, 'STALE_VERSION')
  assert.equal(shell('measure_save', { ...old, version: undefined }, true).code, 'STALE_VERSION')
  const operations = [save('measure', old.value)]
  assert.equal((await call('batch_preview', { operations }, true)).code, 'STALE_VERSION')
  const check = shell('record_query', { kind: 'measure', id: measured.id })
  assert.equal(check.records[0].weight, 76)
  await call('batch_preview', { operations, version: check.version })
  console.log('Same-revision stale corrections after restore rejected in daily and full management modes.')
  console.log(
    'Full management passed: batch previews, edits, meals, profiles, goals, reminders, conflicts, version guards, CSV/JSON roundtrip, images, backup and rollback.',
  )
} finally {
  child.stdin.end()
  await closed
  clearTimeout(timeout)
  rmSync(root, { recursive: true, force: true, maxRetries: 3 })
}
