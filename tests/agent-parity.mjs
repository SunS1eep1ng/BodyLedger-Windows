// Simulate a local client with no GUI or database access. Use only synthetic data.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const binary = process.platform === 'win32' ? 'bodyledger-mcp.exe' : 'bodyledger-mcp'
const exe = process.argv[2]
  ? resolve(process.argv[2])
  : fileURLToPath(new URL('../src-tauri/target/debug/' + binary, import.meta.url))
const dir = mkdtempSync(join(tmpdir(), 'BodyLedger 完整管理 '))
const options = {
  cwd: dir,
  env: { ...process.env, BODYLEDGER_DATA_DIR: dir },
  windowsHide: true,
  encoding: 'utf8',
  maxBuffer: 8 * 1024 * 1024,
  timeout: 15000,
}
function cli(args, data = {}, reject = false) {
  const p = spawnSync(exe, args, { ...options, input: JSON.stringify(data) })
  assert.ifError(p.error)
  assert.equal(p.status, reject ? 1 : 0, args.at(-1) + ' ' + (p.stderr || 'unexpected success'))
  const value = JSON.parse(reject ? p.stderr : p.stdout)
  if (reject) assert(value.code && value.reason && value.recovery)
  return value
}
let auth
const call = (tool, data = {}, reject = false) => cli([...auth, '--call', tool], data, reject)
const query = (kind, filter = {}) => call('record_query', { kind, ...filter }).records
const ref = ({ id, rev }) => ({ id, rev })
const save = (kind, value) => ({ action: 'save', kind, value })
const update = (row, fields) => save(row.kind, { ...ref(row), ...fields })
const remove = (row) => ({ action: 'delete', kind: row.kind, value: ref(row) })
const restore = (row) => ({ action: 'restore', ...ref(row) })
function batch(...operations) {
  const { batch, version } = call('batch_preview', { operations })
  const response = call('batch_commit', {
    operations,
    batch,
    version,
    confirmed: true,
    requestId: randomUUID(),
  })
  assert.equal(response.results.length, operations.length)
  return response.results.map((r) => r.records[0])
}
function fields(actual, expected) {
  for (const [key, value] of Object.entries(expected)) assert.deepEqual(actual[key], value, key)
}
const date = '2024-05-08'
const summary = (date) => call('day_summary', { date })
const checkIn = (topic, meal) => call('check_in', { date, topic, meal })
const image =
  'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII='

function profileAndPlans() {
  const content = {
    name: '测试者',
    sex: '其他',
    height: 170,
    birthYear: 1999,
    baseline: '合成基线',
    background: '办公室',
    preferences: '三餐',
    diet: '少盐',
    training: '每周三次',
    limits: '模拟限制',
    rules: '午夜后归前一天',
    note: '合成档案',
  }
  const plan = {
    date: '2024-05-05',
    phase: '阶段一',
    kcal: 2000,
    weekly: 14000,
    protein: 120,
    pMin: 110,
    pMax: 140,
    fat: 60,
    fMin: 50,
    fMax: 75,
    carbs: 245,
    flexMeals: 1,
    rules: '按周预算',
  }
  const next = { ...plan, date, phase: '阶段二', kcal: 2200, weekly: 15400, flexMeals: 2 }
  const [profile, first, second] = batch(save('profile', content), save('target', plan), save('target', next))
  fields(query('profile')[0], content)
  fields(summary(date).goal, next)
  assert.equal(summary(date).week.budget, plan.weekly)
  assert.equal(summary('2024-05-12').week.budget, next.weekly)
  const patch = {
    pMin: 115,
    pMax: 145,
    fMin: 56,
    fMax: 80,
    flexMeals: 0,
    date: '2024-05-09',
    rules: '新规则',
  }
  const [edited, changed] = batch(update(profile, { training: '休息', limits: null }), update(second, patch))
  assert.equal(edited.limits, undefined)
  fields(query('profile')[0], { training: '休息', diet: content.diet, background: content.background })
  fields(summary(date).goal, ref(first))
  fields(summary(patch.date).goal, { ...next, ...patch })
  call('batch_preview', { operations: [update(changed, { pMin: 150 })] }, true)
  const removed = batch(remove(edited), remove(changed))
  assert.equal(query('profile').length, 0)
  fields(summary(patch.date).goal, ref(first))
  batch(...removed.map(restore))
  fields(query('profile')[0], { name: content.name, training: '休息' })
  fields(summary(patch.date).goal, { ...next, ...patch })
  console.log('Profile fields, effective dates, weekly budgets, target ranges and recovery passed.')
}

function labelAndMeal() {
  const label = {
    name: '模拟奶',
    source: 'label',
    brand: '本地测试',
    code: 'BL01',
    barcode: '0012345678901',
    alias: '合成牛奶',
    flavor: '无糖',
    package: '200 mL/盒',
    state: '即饮',
    unit: 'mL',
    basis: 100,
    density: 1.05,
    kj: 418.4,
    protein: 4,
    fat: 4,
    carbs: 12,
    fiber: 1,
    sugar: 0,
    sodium: 50,
    saturated: 1,
    note: '合成食品',
  }
  const [food] = batch(save('food', { ...label, image }))
  const lookup = (query) => call('food_search', { query })
  const photo = () => call('photo_get', { id: food.id }).image
  fields(lookup(label.barcode).foods[0], { ...label, kcal: 100 })
  assert.equal(photo(), image)
  const edit = {
    brand: '测试工坊',
    barcode: '0000765432100',
    alias: '无糖模拟饮品',
    package: '300 mL/瓶',
    favorite: true,
  }
  const [favorite] = batch(update(food, edit))
  const tab = (tab, query = '', options = {}) => call('food_search', { tab, query, ...options })
  assert.deepEqual(
    tab('favorite').foods.map((r) => r.id),
    [food.id],
  )
  assert.equal(tab('custom', '测试工坊 300 mL').foods[0].id, food.id)
  assert.equal(tab('recent').count, 0)
  const page = tab('all', '', { limit: 2 })
  const next = tab('all', '', { limit: 1, offset: 1 })
  assert.equal(page.count, next.count)
  assert.equal(page.foods[0].id, food.id)
  assert.deepEqual(next.foods, [page.foods[1]])
  fields(lookup('测试工坊 无糖模拟饮品').foods[0], { ...label, ...edit })
  assert.equal(lookup(label.barcode).count, 0)
  assert.equal(lookup(edit.barcode).count, 1)
  assert.equal(photo(), image)
  const meal = {
    date,
    name: '早餐',
    items: [{ foodId: food.id, foodRev: favorite.rev, qty: 210, unit: 'g' }],
  }
  const trial = call('meal_preview', { value: meal })
  assert.deepEqual(trial.meal.kcal, 200)
  assert.equal(checkIn('meal', '早餐').shouldAsk, true)
  const [saved] = batch(save('meal', meal))
  assert.equal(tab('recent').foods[0].id, food.id)
  assert.equal(checkIn('meal', '早餐').shouldAsk, false)
  const advice = checkIn('advice', '午餐')
  assert(advice.shouldAsk && advice.hint)
  assert.deepEqual(advice.nutrition.left, summary(date).left)
  assert.deepEqual(advice.nutrition.total, trial.after.total)
  const [archived] = batch(update(favorite, { archived: true, favorite: false, kcal: 115 }))
  assert.equal(tab('recent').count, 0)
  assert.equal(tab('favorite').count, 0)
  assert.equal(tab('archived', edit.alias).foods[0].id, food.id)
  cli(['--daily', '--expect', auth[2], '--call', 'food_search'], { query: edit.alias, tab: 'archived' }, true)
  assert.equal(lookup(edit.barcode).count, 0)
  fields(query('food', { id: food.id })[0], { archived: true, favorite: false, kcal: 115 })
  const current = { ...meal, items: [{ ...meal.items[0], foodRev: archived.rev }] }
  call('meal_preview', { value: current }, true)
  const [active] = batch(update(archived, { archived: false, clearImage: true }))
  call('photo_get', { id: active.id }, true)
  assert.equal(lookup(edit.barcode).foods[0].kcal, 115)
  assert.equal(
    call('meal_preview', { value: { ...meal, items: [{ ...meal.items[0], foodRev: active.rev }] } }).meal
      .kcal,
    230,
  )
  const [withPhoto] = batch(update(active, { image }))
  const [deleted] = batch(remove(withPhoto))
  assert.equal(lookup(edit.barcode).count, 0)
  assert.equal(query('food', { id: food.id, deleted: true })[0].id, food.id)
  call('photo_get', { id: food.id }, true)
  assert.deepEqual(query('meal', { id: saved.id })[0].items, saved.items)
  assert.equal(summary(date).total.kcal, 200)
  batch(restore(deleted))
  assert.equal(photo(), image)
  fields(lookup(edit.barcode).foods[0], { ...edit, favorite: false, kcal: 115 })
  console.log('Label edits, images, favorites, archive, conversion and immutable meal snapshots passed.')
}

function bodyAndActivity() {
  const measurement = {
    date,
    time: '07:15',
    weight: 70,
    low: 69.2,
    high: 69.6,
    morning: true,
    include: false,
    waist: 74,
    chest: 94,
    arm: 32,
    thigh: 52,
    hip: 91,
    bodyFat: 19.2,
    fatLow: 18,
    fatHigh: 20,
    method: '阻抗法',
    note: '原重与修正范围分开',
  }
  const activity = {
    date,
    sleep: 7.5,
    nap: 0.75,
    training: true,
    trainingMinutes: 45,
    cardio: true,
    cardioName: '单车',
    cardioMinutes: 30,
    resistance: 6,
    cardioHr: 130,
    restHr: 62,
    steps: 0,
    fatigue: 2,
    hunger: 3,
    recovery: 4,
    complete: true,
    note: '活动测试',
  }
  for (const topic of ['weight', 'steps', 'review']) assert.equal(checkIn(topic).shouldAsk, true)
  const [body, day, picture] = batch(
    save('measure', measurement),
    save('daily', activity),
    save('photo', { date, image, pose: '正面', note: '照片测试' }),
  )
  for (const topic of ['weight', 'steps', 'review']) assert.equal(checkIn(topic).shouldAsk, false)
  const stats = call('stats', { start: date, end: date })
  assert.equal(stats.completeDays, 1)
  assert.equal(stats.meanKcal, 200)
  const trend = (metric, method) => call('stats', { metric, method, start: date, end: date }).points[0]
  const expected = {
    waist: { waist: 74 },
    chest: { chest: 94, arm: 32, thigh: 52, hip: 91 },
    kcal: { kcal: 200, goal: 2000 },
    booked: { booked: 200, weekly: 14000 },
    protein: { protein: 8, fat: 8, carbs: 24 },
    steps: { steps: 0 },
    training: { training: 1, cardio: 1 },
    trainingMinutes: { trainingMinutes: 45, cardioMinutes: 30 },
    restHr: { restHr: 62, cardioHr: 130 },
    sleep: { sleep: 7.5, nap: 0.75 },
    fatigue: { fatigue: 2, hunger: 3, recovery: 4 },
  }
  for (const [metric, values] of Object.entries(expected)) fields(trend(metric).values, values)
  batch(save('measure', { date, time: '15:00', method: '其他来源', bodyFat: 22 }))
  fields(trend('bodyFat', measurement.method).values, { bodyFat: 19.2, fatLow: 18, fatHigh: 20 })
  assert.deepEqual(trend('bodyFat', '其他来源').values, { bodyFat: 22 })
  fields(stats.days[0].daily, activity)
  fields(stats.days[0].measurements[0], measurement)
  assert.equal(call('photo_get', { id: picture.id }).image, image)
  call('batch_preview', { operations: [update(body, { bodyFat: 22 })] }, true)
  call('batch_preview', { operations: [update(body, { morning: false, include: true })] }, true)
  call('batch_preview', { operations: [update(day, { nap: 20 })] }, true)
  const [edited, rest] = batch(
    update(body, { low: null, high: null, include: true }),
    update(day, { training: false, cardio: false, complete: false }),
  )
  fields(edited, { include: true, weight: 70, low: undefined, high: undefined })
  for (const key of ['trainingMinutes', 'cardioName', 'cardioMinutes', 'cardioHr', 'resistance'])
    assert.equal(rest[key], undefined)
  assert.equal(checkIn('review').shouldAsk, true)
  const partial = call('stats', { start: date, end: date })
  assert.equal(partial.completeDays, 0)
  assert.equal(partial.meanKcal, null)
  assert.equal(trend('kcal').status, '未记全')
  assert.deepEqual(trend('training').values, { training: 0, cardio: 0 })
  assert.equal(trend('booked').values.booked, 200)
  const deleted = batch(remove(edited), remove(rest), remove(picture))
  assert.equal(checkIn('weight').shouldAsk, true)
  assert.equal(checkIn('steps').shouldAsk, true)
  assert.equal(query('photo', { date }).length, 0)
  batch(...deleted.map(restore))
  assert.equal(call('photo_get', { id: picture.id }).image, image)
  fields(query('measure', { id: body.id })[0], {
    ...measurement,
    include: true,
    low: undefined,
    high: undefined,
  })
  fields(query('daily', { date })[0], {
    steps: 0,
    sleep: 7.5,
    nap: 0.75,
    recovery: 4,
    training: false,
    cardio: false,
  })
  console.log('Measurements, intervals, activity details, photo, gap checks and completeness passed.')
}

function morningTrends() {
  const start = '2024-04-01',
    end = '2024-04-07'
  const observation = { date: start, time: '07:30', weight: 70, morning: true, include: true }
  const second = { ...observation, time: '08:30', weight: 77 }
  const measured = (v) => save('measure', v)
  call('batch_preview', { operations: [measured(observation), measured(second)] }, true)
  assert.equal(query('measure', { date: start }).length, 0)
  const days = Array.from({ length: 7 }, (_, i) =>
    measured({ ...observation, date: '2024-04-0' + (i + 1), weight: 70 + i }),
  )
  const [morning] = batch(...days)
  const trend = () => call('stats', { start, end, metric: 'weight' })
  const series = trend()
  assert.equal(series.observed, 7)
  assert.equal(series.summary.weight.change, 6)
  assert(series.points.slice(0, 6).every((p) => p.values.average == null))
  assert.equal(series.points[6].values.average, 73)
  fields(call('day_summary', { date: end }), { morningAverage: 73, morningDays: 7 })
  assert.equal(call('stats', { start: end, end, metric: 'weight' }).points[0].values.average, 73)
  call('measure_save', { value: second, requestId: randomUUID() }, true)
  const source = { format: 'records', records: [{ kind: 'measure', ...second }] }
  const plan = call('import_preview', source)
  assert.equal(plan.canCommit, false)
  assert.equal(plan.report.conflicts, 1)
  const duplicate = call('import_preview', { ...source, resolutions: [{ index: 0, action: 'duplicate' }] })
  assert.equal(duplicate.canCommit, false)
  assert.equal(duplicate.report.unrecognized.length, 1)
  const [ignored] = batch(measured({ ...second, include: false }))
  assert.equal(trend().points[0].values.weight, 70)
  call('batch_preview', { operations: [update(ignored, { include: true })] }, true)
  const [removed, substitute] = batch(remove(morning), update(ignored, { include: true }))
  assert.equal(trend().points[6].values.average, 74)
  call('batch_preview', { operations: [restore(removed)] }, true)
  batch(update(substitute, { include: false }))
  const incomplete = trend()
  assert.equal(incomplete.points[0].status, '不计均值')
  assert(incomplete.points[6].values.average == null)
  fields(call('day_summary', { date: end }), { morningAverage: null, morningDays: 6 })
  batch(restore(removed))
  assert.equal(trend().points[6].values.average, 73)
  console.log('Morning eligibility, import conflict, restoration, seven-day average and trend parity passed.')
}

// Schedule at the ledger wall clock in an isolated account. If the minute
// changes during the preview round-trip, advance all rules and retry.
function reminders() {
  const rules = [
    ['steps', 'local'],
    ['weight', 'local'],
    ['advice', 'agent'],
    ['review', 'agent'],
  ]
  let saved = []
  for (let i = 0; i < 3; i++) {
    const clock = call('ledger_status').localTime.slice(11, 16)
    saved = batch(
      ...rules.map(([topic, delivery], i) =>
        save('reminder', {
          topic,
          delivery,
          ...(topic === 'advice' ? { meal: '晚餐' } : {}),
          days: [1, 2, 3, 4, 5, 6, 7],
          enabled: true,
          clock,
          ...(saved[i] ? ref(saved[i]) : {}),
        }),
      ),
    )
    if (saved.every((rule) => rule.startsAt.endsWith(clock))) break
  }
  const local = () => call('local_reminders_due').due
  const external = () => call('reminders_due').due
  const first = local(),
    other = external()
  assert.deepEqual(first.map((x) => x.topic).sort(), ['steps', 'weight'])
  assert.deepEqual(other.map((x) => x.topic).sort(), ['advice', 'review'])
  const answer = (topic, action) => {
    const token = first.find((x) => x.topic === topic).token
    const payload = { requestId: randomUUID(), token, action }
    const result = call('local_reminder_reply', payload)
    assert.equal(result.status, action)
    assert.deepEqual(call('local_reminder_reply', payload), result)
  }
  answer('steps', 'skip')
  answer('weight', 'snooze')
  assert.equal(local().length, 0)
  const advice = other.find((x) => x.topic === 'advice')
  const message = '先核对已记餐食'
  call('reminder_reply', { requestId: randomUUID(), token: advice.token, action: 'publish', message })
  assert.equal(local()[0].message, message)
  const review = other.find((x) => x.topic === 'review')
  call('reminder_reply', { requestId: randomUUID(), token: review.token, action: 'delivered' })
  assert.equal(external().length, 0)
  // A new relevant fact invalidates an earlier prompt and its token.
  const stale = local()[0]
  batch(
    save('meal', {
      date: stale.date,
      name: stale.meal,
      items: [{ foodId: 'usda-173424', unit: 'g', qty: 50 }],
    }),
  )
  assert.equal(local().length, 0)
  call('local_reminder_reply', { requestId: randomUUID(), token: stale.token, action: 'skip' }, true)
  batch(...saved.map(remove))
  assert.equal(query('reminder').length, 0)
  console.log('Live local and Agent reminders, responses, snooze, skip and stale token rejection passed.')
}

try {
  const { ledgerId } = cli(['--read-only', '--status'])
  auth = ['--full', '--expect', ledgerId]
  assert.equal(call('ledger_status').mode, 'full')
  profileAndPlans()
  labelAndMeal()
  bodyAndActivity()
  morningTrends()
  reminders()
  assert.equal(call('integrity_check').consistent, true)
} finally {
  rmSync(dir, { recursive: true, force: true, maxRetries: 3 })
}
