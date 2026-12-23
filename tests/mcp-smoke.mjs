// Run with Node 22+. No credentials, network connection or live profile needed.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { once } from 'node:events'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { fileURLToPath } from 'node:url'

const binary = process.platform === 'win32' ? 'bodyledger-mcp.exe' : 'bodyledger-mcp'
const executable = process.argv[2]
  ? resolve(process.argv[2])
  : fileURLToPath(new URL('../src-tauri/target/debug/' + binary, import.meta.url))
const dir = await mkdtemp(join(tmpdir(), 'bodyledger-mcp-test-'))
const session = async (args, run) => {
  const child = spawn(executable, args, {
    cwd: dir,
    env: { ...process.env, BODYLEDGER_DATA_DIR: dir },
    windowsHide: true,
    stdio: ['pipe', 'pipe', 'inherit'],
  })
  const exit = once(child, 'close')
  const timeout = setTimeout(() => child.kill(), 30000)
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]()
  let sequence = 0
  const request = async (method, params = {}, notification = false) => {
    const id = notification ? undefined : ++sequence
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n')
    if (notification) return
    for (;;) {
      const { value, done } = await lines.next()
      assert(!done, 'MCP server exited before returning a response')
      const message = JSON.parse(value)
      if (message.id == null) continue
      assert.equal(message.id, id)
      return message
    }
  }
  const tool = async (name, data, expectError = false) => {
    const response = await request('tools/call', { name, arguments: data })
    if (expectError) {
      assert(response.error || response.result?.isError, 'Expected rejection of ' + name)
      return
    }
    assert(!response.error && !response.result.isError, JSON.stringify(response))
    const { structuredContent, content } = response.result
    assert.deepEqual(JSON.parse(content[0].text), structuredContent)
    assert.doesNotMatch(JSON.stringify(structuredContent), /"(image|media|legacyRaw|legacyLine|path|batch)":/)
    return structuredContent
  }
  try {
    const init = await request('initialize', {
      protocolVersion: '2025-11-25',
      capabilities: {},
      clientInfo: { name: 'bodyledger-smoke', version: '1' },
    })
    assert.equal(init.result.serverInfo.name, 'bodyledger-mcp')
    assert.equal(init.result.protocolVersion, '2025-11-25')
    await request('notifications/initialized', {}, true)
    const { result } = await request('tools/list')
    const tools = result.tools.map((t) => t.name).sort()
    for (const t of result.tools) {
      assert.equal(t.inputSchema.type, 'object')
      assert.equal(t.annotations.readOnlyHint, !t.name.endsWith('_save') && t.name !== 'reminder_reply')
      assert.equal(t.annotations.openWorldHint, false)
    }
    await run(tool, tools)
  } finally {
    child.stdin.end()
    try {
      const [code] = await exit
      assert.equal(code, 0)
    } finally {
      clearTimeout(timeout)
    }
  }
}

const date = '2020-02-03'
const range = { start: date, end: date }
const read = [
  'check_in',
  'day_summary',
  'food_search',
  'ledger_status',
  'meal_preview',
  'records',
  'reminders_due',
  'stats',
]
const write = ['daily_save', 'food_save', 'meal_save', 'measure_save', 'reminder_reply']
const insert = (value) => ({ requestId: randomUUID(), value })
const correct = (record, change) => ({
  ...insert({ id: record.id, rev: record.rev, ...change }),
  confirmed: true,
})
const label = {
  name: '麦片试样甲',
  source: 'label',
  basis: 100,
  unit: 'mL',
  density: 1.25,
  kj: 419,
  carbs: 10,
  fat: 0,
  protein: 2,
}
let mealRequest, savedMeal
try {
  await session([], async (tool, tools) => {
    assert.deepEqual(tools, [...read, ...write].sort())
    const status = await tool('ledger_status', {})
    assert.equal(status.readOnly, false)
    assert.match(status.ledgerId, /^[0-9a-f]{16}$/)
    assert.match(status.diaryDate, /^\d{4}-\d\d-\d\d$/)
    assert.deepEqual((await tool('reminders_due', {})).due, [])
    await tool(
      'reminder_reply',
      { requestId: randomUUID(), token: 'not-a-real-slot', action: 'publish', message: '不允许无关写入' },
      true,
    )
    assert.equal((await tool('check_in', { date, topic: 'meal', meal: '午餐' })).shouldAsk, true)
    const approx = {
      foodId: 'temp-one-off',
      qty: 120,
      unit: 'g',
      temporary: {
        name: '外食试样',
        unit: 'g',
        basis: 100,
        source: 'estimate',
        minKcal: 100,
        maxKcal: 150,
        protein: 9,
        carbs: 12,
        fat: 5,
        note: '照片估算，酱汁用量未知',
      },
    }
    const trial = await tool('meal_preview', { value: { date, name: '晚餐', items: [approx] } })
    assert.equal(trial.meal.kcal, 150)
    assert.equal(trial.meal.items[0].minKcal, 120)
    assert.equal(trial.meal.items[0].maxKcal, 180)
    assert.equal((await tool('food_search', { query: '外食试样' })).count, 0)
    const food = await tool('food_save', insert(label))
    const found = await tool('food_search', { query: label.name })
    assert.equal(found.foods[0].id, food.id)
    assert.equal(found.count, 1)
    const portion = { foodId: food.id, foodRev: food.rev, qty: 250, unit: 'g' }
    const value = { date, name: '午餐', items: [portion] }
    const { meal, after } = await tool('meal_preview', { value })
    assert.equal(meal.kcal, 200.29)
    assert.equal(after.total.protein, 4)
    assert.equal((await tool('day_summary', { date })).logged, false)
    const bad = { ...value, items: [{ ...portion, kcal: 0 }] }
    await tool('meal_save', insert(bad), true)
    await tool('meal_save', insert({ ...value, date: '2099-01-01' }), true)
    mealRequest = insert(value)
    savedMeal = await tool('meal_save', mealRequest)
    assert.equal((await tool('check_in', { date, topic: 'meal', meal: '午餐' })).shouldAsk, false)
    assert.equal(
      (await tool('check_in', { date, topic: 'advice', meal: '晚餐' })).nutrition.total.kcal,
      200.29,
    )
    assert.equal(savedMeal.record.kcal, meal.kcal)
    assert.equal(savedMeal.day.week.used, 200.29)
    await tool('meal_save', { ...mealRequest, value: { ...value, name: '别的餐次' } }, true)
    const change = correct(food, { kj: 838 })
    await tool('food_save', { ...change, confirmed: false }, true)
    await tool('food_save', change)
    await tool('food_save', { ...change, requestId: randomUUID() }, true)
    await tool('meal_preview', { value }, true)
    const edit = correct(savedMeal.record, { ...value, items: [{ ...portion, index: 0, qty: 125 }] })
    const result = await tool('meal_save', edit)
    assert.equal(result.day.total.kcal, 100.14)
    assert.equal(result.record.rev, savedMeal.record.rev + 1)
    const daily = await tool('daily_save', insert({ date, training: false, sleep: 6, complete: true }))
    const updated = await tool('daily_save', correct(daily, { date, steps: 4321 }))
    assert.equal(updated.sleep, 6)
    assert.equal(updated.training, false)
    await tool('measure_save', insert({ date, weight: 68, morning: true, include: true }))
    const stats = await tool('stats', range)
    assert.equal(stats.completeDays, 1)
    assert.equal(stats.meanKcal, 100.14)
    assert.equal(stats.days[0].measurements[0].weight, 68)
    await tool('records', { date, kind: 'photo' }, true)
    await tool('records', { date, kind: 'profile' }, true)
    await tool('food_save', insert({ ...label, image: 'private' }), true)
    await tool('food_save', insert({ ...label, archived: true }), true)
    await tool('target_save', insert({ date, kcal: 1000 }), true)
    await tool('delete', correct(savedMeal.record, {}), true)
  })
  // A lost write receipt can be recovered after restarting the agent client.
  await session([], async (tool) => {
    assert.deepEqual(await tool('meal_save', mealRequest), savedMeal)
    const rows = await tool('records', { kind: 'meal', ...range })
    assert.equal(rows.count, 1)
    assert.equal(rows.records[0].kcal, 100.14)
  })
  await session(['--read-only'], async (tool, tools) => {
    assert.deepEqual(tools, read)
    assert.equal((await tool('ledger_status', {})).readOnly, true)
    await tool('food_save', insert(label), true)
    await tool('reminder_reply', { requestId: randomUUID(), token: 'not-real', action: 'delivered' }, true)
    assert.equal((await tool('check_in', { date, topic: 'review' })).shouldAsk, false)
    assert.equal((await tool('day_summary', { date })).total.kcal, 100.14)
  })
  console.log(
    'MCP smoke passed: stdio, 13 tools, check-ins, estimates, edits, receipt replay, privacy, read-only mode.',
  )
} finally {
  await rm(dir, { recursive: true, force: true, maxRetries: 3 })
}
