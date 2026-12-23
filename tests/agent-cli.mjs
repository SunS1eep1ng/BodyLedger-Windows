// Agent with shell access but no MCP host. Exercise separate processes in
// a directory containing non-ASCII characters, without touching any account.
import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { once } from 'node:events'
import { mkdtemp, rm, readdir } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

const exe = resolve(process.argv[2] || 'src-tauri/target/debug/bodyledger-mcp.exe')
const root = await mkdtemp(join(tmpdir(), 'BodyLedger 代记 '))
const options = {
  env: { ...process.env, BODYLEDGER_DATA_DIR: root },
  cwd: root,
  windowsHide: true,
  timeout: 10000,
  encoding: 'utf8',
}
function invoke(args, input = '', error = false, opts = options) {
  const result = spawnSync(exe, args, { ...opts, input })
  assert.ifError(result.error)
  assert.equal(result.status, error ? 1 : 0, result.stderr || result.stdout)
  const value = JSON.parse(error ? result.stderr : result.stdout)
  if (error) assert(value.error)
  assert.doesNotMatch(
    JSON.stringify(value),
    /ledger\.sqlite3|"(image|media|legacyRaw|legacyLine|path|batch)":/,
  )
  return value
}
const insert = (value) => ({ value, requestId: randomUUID() })
try {
  const { ledgerId, today, diaryDate, readOnly } = invoke(['--status'])
  assert.equal(readOnly, false)
  assert(today >= diaryDate)
  const base = ['--expect', ledgerId]
  const call = (name, p, fail = false) => invoke([...base, '--call', name], JSON.stringify(p), fail)
  const ro = ['--read-only', ...base]
  assert(invoke([...ro, '--status']).readOnly)
  assert.equal(invoke([...ro, '--tools']).tools.length, 8)
  assert.equal(invoke(['--tools']).tools.length, 13)
  for (const { name } of invoke(['--tools']).tools)
    assert.equal(invoke(['--schema', name]).inputSchema.type, 'object')
  invoke([...ro, '--call', 'meal_save'], '{}', true)
  invoke([...ro, '--schema', 'food_save'], '', true)
  invoke(['--expect', 'aaaaaaaaaaaaaaaa', '--status'], '', true)
  invoke([...base, '--status'], '', true, {
    ...options,
    env: { ...options.env, BODYLEDGER_DATA_DIR: join(root, 'wrong') },
  })
  assert(!(await readdir(root)).includes('wrong'))
  invoke([...base, '--call', 'food_search'], 'not-json', true)
  call('records', { date: today, kind: 'photo' }, true)
  call('ledger_status', { path: 'not-allowed' }, true)
  call('restore', {}, true)
  assert.equal(call('ledger_status', {}).ledgerId, ledgerId)
  assert.equal(call('food_search', { query: '熟米饭' }).count, 2)
  const eggs = call('food_search', { query: '大号水煮蛋' }).foods
  assert.equal(eggs.length, 1)
  const rice = call('food_search', { query: '中粒白米饭' }).foods[0]
  const portion = (food, qty, unit = 'g') => ({ foodId: food.id, foodRev: food.rev, qty, unit })
  const breakfast = { date: diaryDate, name: '早餐', items: [portion(eggs[0], 2, '份'), portion(rice, 150)] }
  const trial = call('meal_preview', { value: breakfast })
  assert.equal(trial.meal.kcal, 350)
  assert.equal(trial.duplicateId, null)
  const summary = () => call('day_summary', { date: diaryDate })
  assert.equal(summary().logged, false)
  const first = insert(breakfast)
  const saved = call('meal_save', first)
  assert.deepEqual(call('meal_save', first), saved)
  const again = {
    ...breakfast,
    items: [portion(rice, 150), portion(eggs[0], 2, '个')],
    note: '另一个客户端重复提交',
  }
  const dup = call('meal_preview', { value: again }).duplicateId
  assert.equal(dup, saved.record.id)
  assert.match(call('meal_save', insert(again), true).error, /重复|已存在/)
  assert.equal(summary().total.kcal, 350)
  const intentional = insert({ ...again, repeatOf: dup })
  const repeated = call('meal_save', intentional)
  assert.equal(repeated.day.total.kcal, 700)
  call('meal_save', insert(intentional.value), true)
  const label = call(
    'food_save',
    insert({ name: '示例麦片', source: 'label', unit: 'g', basis: 100, kj: 418.4 }),
  )
  const edit = (row, fields) => ({ ...insert({ id: row.id, rev: row.rev, ...fields }), confirmed: true })
  const corrected = call('food_save', edit(label, { kcal: 135 }))
  assert.equal(corrected.kcal, 135)
  assert.equal(corrected.kj, undefined)
  const daily = call(
    'daily_save',
    insert({ date: today, steps: 0, sleep: 7.5, training: true, trainingMinutes: 50 }),
  )
  const updated = call('daily_save', edit(daily, { date: today, training: false }))
  assert.equal(updated.steps, 0)
  assert.equal(updated.trainingMinutes, undefined)
  assert.equal(updated.sleep, 7.5)
  call('measure_save', insert({ date: today, morning: true, include: true, weight: 70.5 }))
  assert.equal(call('check_in', { topic: 'weight', date: today }).shouldAsk, false)
  assert.equal(call('stats', { start: diaryDate, end: today }).completeDays, 0)
  assert.deepEqual(call('reminders_due', {}).due, [])
  call('reminder_reply', { requestId: randomUUID(), action: 'delivered', token: 'invalid' }, true)
  // Fresh request IDs, same meal, two independent clients race the first write.
  const race = async () => {
    const child = spawn(exe, [...base, '--call', 'meal_save'], options)
    const done = once(child, 'close')
    let err = ''
    child.stderr.on('data', (chunk) => {
      err += chunk
    })
    child.stdout.resume()
    child.stdin.end(JSON.stringify(insert({ ...breakfast, name: '午餐' })))
    const [code] = await done
    if (code) assert.match(JSON.parse(err).error, /已存在/)
    return code
  }
  assert.deepEqual((await Promise.all([race(), race()])).sort(), [0, 1])
  assert.equal(summary().total.kcal, 1050)
  assert.equal(call('records', { date: diaryDate, kind: 'meal' }).count, 3)
  const snack = { date: diaryDate, items: [portion(rice, 25)] }
  call('meal_save', insert({ ...snack, time: '24:00' }), true)
  call('meal_preview', { value: { ...snack, time: '09:60' } }, true)
  call('meal_preview', { value: { ...snack, time: ' 9:30' } }, true)
  const write = insert(snack)
  const localMinute = () => new Date().toTimeString().slice(0, 5)
  const before = localMinute()
  const automatic = call('meal_save', write).record
  assert([before, localMinute()].includes(automatic.time))
  assert(!automatic.name)
  assert.deepEqual(call('meal_save', write).record, automatic)
  assert.equal(call('meal_preview', { value: snack }).duplicateId, automatic.id)
  const timed = call('meal_save', edit(automatic, { ...snack, time: '01:15' })).record
  assert.equal(timed.time, '01:15')
  const adjusted = call('meal_save', edit(timed, { ...snack, items: [portion(rice, 30)] })).record
  assert.equal(adjusted.time, '01:15')
  assert.equal(adjusted.kcal, 39)
  console.log(
    'Agent CLI passed: discovery, binding, 13 tools, Chinese search, meal retry, explicit repeats, concurrent clients and corrections.',
  )
} finally {
  await rm(root, { recursive: true, force: true, maxRetries: 4 })
}
