// Replay one synthetic user's full workflow twice. Neither transport may fill
// gaps in the other's coverage, even when both expose the same catalogue.
import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { once } from 'node:events'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { fileURLToPath } from 'node:url'

const binary = process.platform === 'win32' ? 'bodyledger-mcp.exe' : 'bodyledger-mcp'
const exe = process.argv[2]
  ? resolve(process.argv[2])
  : fileURLToPath(new URL('../src-tauri/target/debug/' + binary, import.meta.url))

async function mcp(options, auth, run) {
  const child = spawn(exe, auth, { ...options, stdio: ['pipe', 'pipe', 'inherit'] })
  const closed = once(child, 'close')
  const timeout = setTimeout(() => child.kill(), 90000)
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]()
  let seq = 0
  async function rpc(method, params = {}, notify = false) {
    const id = notify ? undefined : ++seq
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n')
    if (notify) return
    for (;;) {
      const { done, value } = await lines.next()
      assert(!done, 'MCP closed before responding to ' + method)
      const msg = JSON.parse(value)
      if (msg.id == null) continue
      assert.equal(msg.id, id)
      assert(!msg.error, JSON.stringify(msg.error))
      return msg.result
    }
  }
  try {
    const init = await rpc('initialize', {
      protocolVersion: '2025-11-25',
      capabilities: {},
      clientInfo: { name: 'bodyledger-tool-coverage', version: '1' },
    })
    assert.equal(init.serverInfo.name, 'bodyledger-mcp')
    await rpc('notifications/initialized', {}, true)
    const catalog = await rpc('tools/list')
    assert(!catalog.nextCursor, 'Tool list pagination requires another page')
    return await run(catalog, async (name, args) => {
      const result = await rpc('tools/call', { name, arguments: args })
      assert(!result.isError, name + ' ' + result.structuredContent?.reason)
      assert.deepEqual(JSON.parse(result.content[0].text), result.structuredContent, name)
      return result.structuredContent
    })
  } finally {
    child.stdin.end()
    try {
      const [code] = await closed
      assert.equal(code, 0, 'MCP exit')
    } finally {
      clearTimeout(timeout)
    }
  }
}

const insert = (value) => ({ value, requestId: randomUUID() })
const save = (kind, value) => ({ action: 'save', kind, value })
const ref = ({ id, rev }) => ({ id, rev })
const confirm = (version) => ({ version, confirmed: true, requestId: randomUUID() })
const commit = (input, plan) => ({ ...input, batch: plan.batch, ...confirm(plan.version) })

async function reminderRoundTrip(call, batch) {
  // startsAt is the commit minute. If the minute rolled over after reading
  // the clock, reschedule this same rule using the server's new wall time.
  let rule
  for (let attempt = 0; attempt < 3; attempt++) {
    const minute = (await call('ledger_status')).localTime.slice(0, 16)
    const [saved] = await batch(
      save('reminder', {
        ...(rule && ref(rule)),
        topic: 'steps',
        enabled: true,
        days: [1, 2, 3, 4, 5, 6, 7],
        clock: minute.slice(11),
        delivery: 'agent',
      }),
    )
    rule = saved
    if (rule.startsAt === minute) break
  }
  const { due } = await call('reminders_due')
  assert.equal(due.length, 1)
  assert.equal(due[0].topic, 'steps')
  const message = '今天的步数还没有记录，请核对手机。'
  const published = await call('reminder_reply', {
    token: due[0].token,
    action: 'publish',
    message,
    requestId: randomUUID(),
  })
  assert.equal(published.status, 'publish')
  assert.deepEqual((await call('reminders_due')).due, [])
  const local = (await call('local_reminders_due')).due
  assert.equal(local.length, 1)
  assert.equal(local[0].message, message)
  const reply = await call('local_reminder_reply', {
    token: local[0].token,
    action: 'skip',
    requestId: randomUUID(),
  })
  assert.equal(reply.status, 'skip')
  assert.deepEqual((await call('local_reminders_due')).due, [])
}

async function workflow(call, dir, ledgerId) {
  const status = await call('ledger_status')
  assert.equal(status.mode, 'full')
  assert.equal(status.ledgerId, ledgerId)
  assert.equal(status.sync.paired, false)
  assert.deepEqual(await call('sync_now'), status.sync)
  const prefs = await call('desktop_preferences')
  assert.equal(prefs.notificationsSuppressed, true)
  assert.equal((await call('desktop_update', { ...confirm(prefs.version), tray: true })).tray, true)
  assert.equal((await call('desktop_preferences')).tray, true)
  async function batch(...operations) {
    const input = { operations }
    const plan = await call('batch_preview', input)
    const receipt = await call('batch_commit', commit(input, plan))
    assert.equal(receipt.results.length, operations.length)
    return receipt.results.map((r) => r.records[0])
  }
  await reminderRoundTrip(call, batch)

  const date = '2024-05-08'
  const image =
    'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII='
  const [, , photo] = await batch(
    save('profile', { name: '合成样本', diet: '三餐' }),
    save('target', {
      date: '2024-05-05',
      phase: '测试阶段',
      kcal: 2000,
      weekly: 14000,
      protein: 120,
      pMin: 100,
      pMax: 140,
      fat: 60,
      fMin: 50,
      fMax: 70,
      carbs: 245,
    }),
    save('photo', { date, pose: '正面', image }),
  )
  assert.equal((await call('record_query', { kind: 'profile' })).records[0].diet, '三餐')
  assert.equal((await call('photo_get', { id: photo.id })).image, image)
  const food = await call(
    'food_save',
    insert({
      name: '测试燕麦',
      brand: '样品',
      source: 'label',
      unit: 'g',
      basis: 100,
      kcal: 360,
      protein: 12,
      fat: 8,
      carbs: 60,
    }),
  )
  const result = await call('food_search', { query: '样品 燕麦' })
  assert.equal(result.count, 1)
  assert.equal(result.foods[0].id, food.id)
  const meal = { date, name: '早餐', items: [{ foodId: food.id, foodRev: food.rev, unit: 'g', qty: 50 }] }
  const trial = await call('meal_preview', { value: meal })
  assert.equal(trial.meal.kcal, 180)
  assert.equal((await call('check_in', { date, topic: 'meal', meal: meal.name })).shouldAsk, true)
  const saved = await call('meal_save', insert(meal))
  assert.equal(saved.record.kcal, trial.meal.kcal)
  const summary = await call('day_summary', { date })
  assert.deepEqual(summary.total, trial.after.total)
  assert.equal(summary.week.budget, 14000)
  const measurement = { date, weight: 70.5, include: true, morning: true }
  const measured = await call('measure_save', insert(measurement))
  assert.equal(measured.weight, measurement.weight)
  const daily = await call('daily_save', insert({ date, sleep: 7, complete: true }))
  const records = async (kind) => (await call('records', { kind, date })).records
  assert.equal((await records('daily'))[0].id, daily.id)
  assert.equal((await call('stats', { start: date, end: date })).meanKcal, 180)

  // A matching weight doesn't block an unrelated conflicting sleep value or
  // a new observation. Merge missing steps without replacing known sleep.
  const source = {
    format: 'records',
    records: [
      { kind: 'measure', ...measurement },
      { kind: 'daily', date, sleep: 8, steps: 2300 },
      { kind: 'measure', date: '2024-05-07', weight: 71 },
    ],
  }
  const validation = await call('import_validate', source)
  const preview = await call('import_preview', source)
  assert.deepEqual(validation.report, preview.report)
  assert.equal(preview.canCommit, false)
  assert.equal(preview.report.conflicts, 1)
  assert.equal(preview.report.duplicates, 1)
  const conflict = preview.changes.find((c) => c.action === 'conflict')
  assert.equal(conflict.id, daily.id)
  const resolved = { ...source, resolutions: [{ index: conflict.index, action: 'merge' }] }
  const decision = await call('import_resolve_conflicts', resolved)
  assert(decision.canCommit)
  const request = commit(resolved, decision)
  const imported = await call('import_commit', request)
  assert.deepEqual(await call('import_commit', request), imported)
  assert.equal(imported.report.added, 1)
  assert.equal(imported.report.updated, 1)
  assert.equal((await records('measure')).length, 1)
  const [merged] = await records('daily')
  assert.equal(merged.steps, 2300)
  assert.equal(merged.sleep, 7)
  const batchStatus = async () => (await call('import_status', { batch: imported.batch })).batches[0].status
  assert.equal(await batchStatus(), 'active')
  const history = await call('import_history')
  assert(history.batches.some((b) => b.batch === imported.batch))
  const undone = await call('import_undo', { batch: imported.batch, ...confirm(history.version) })
  assert.equal(undone.removed, 1)
  assert.equal(undone.restored, 1)
  assert.equal(await batchStatus(), 'undone')
  assert.equal((await records('daily'))[0].steps, undefined)

  const backup = await call('backup_create')
  assert.equal(dirname(backup.path), dir)
  assert((await call('backup_list')).backups.some((b) => b.path === backup.path))
  await batch({ action: 'delete', kind: 'photo', value: ref(photo) })
  const deleted = await call('record_query', { kind: 'photo' })
  assert.equal(deleted.records.length, 0)
  const restore = await call('backup_restore', { path: backup.path, ...confirm(deleted.version) })
  assert.equal(dirname(restore.safety), dir)
  assert.equal((await call('photo_get', { id: photo.id })).image, image)
  const path = join(dir, '合成记录.json')
  const exported = await call('export_data', { path })
  const rows = JSON.parse(readFileSync(path, 'utf8')).records
  assert.equal(rows.length, exported.count)
  assert.equal(rows.find((row) => row.id === saved.record.id).kcal, 180)
  assert((await call('operation_history')).events.length > 0)
  assert.equal((await call('integrity_check')).consistent, true)
}

async function exercise(transport) {
  const dir = mkdtempSync(join(tmpdir(), 'BodyLedger ' + transport + ' 工具覆盖 '))
  const options = { cwd: dir, windowsHide: true, env: { ...process.env, BODYLEDGER_DATA_DIR: dir } }
  function cli(args, input = {}) {
    const result = spawnSync(exe, args, {
      ...options,
      input: JSON.stringify(input),
      encoding: 'utf8',
      timeout: 20000,
      maxBuffer: 8 * 1024 * 1024,
    })
    assert.ifError(result.error)
    assert.equal(result.status, 0, args.at(-1) + ' ' + result.stderr)
    return JSON.parse(result.stdout)
  }
  try {
    // Bootstrap identity only. This call cannot count toward either tool set.
    const { ledgerId } = cli(['--read-only', '--status'])
    const auth = ['--full', '--expect', ledgerId]
    async function run({ tools }, invoke) {
      const names = tools.map((t) => t.name).sort()
      const success = new Set()
      const call = async (name, args = {}) => {
        const data = await invoke(name, args)
        assert(data && typeof data === 'object' && !data.error, transport + ' ' + name)
        success.add(name)
        return data
      }
      await workflow(call, dir, ledgerId)
      assert.deepEqual([...success].sort(), names, transport + ' tool coverage')
      console.log(transport + ' success ' + success.size + '/' + names.length)
      return names
    }
    if (transport === 'MCP') return await mcp(options, auth, run)
    return await run(cli([...auth, '--tools']), (name, args) => cli([...auth, '--call', name], args))
  } finally {
    rmSync(dir, { recursive: true, force: true, maxRetries: 4 })
  }
}

const mcpTools = await exercise('MCP')
const cliTools = await exercise('CLI')
assert.deepEqual(cliTools, mcpTools, 'CLI successful calls must match MCP tools/list')
assert.equal(mcpTools.length, 35)
console.log('Verified on both transports: ' + mcpTools.join(', '))
