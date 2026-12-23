// node tests/mobile-ui.mjs — temporary SQLite + the production React UI.
// Chromium emulates viewport sizes, not Android's native permissions or camera.
import { spawn, execFileSync } from 'node:child_process'
import { createInterface } from 'node:readline'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { randomUUID } from 'node:crypto'
import { setTimeout as delay } from 'node:timers/promises'
import { build, preview } from 'vite'

const chromium = [
  process.env.BODYLEDGER_TEST_CHROME,
  'C:/Program Files/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
  '/usr/bin/chromium',
  '/usr/bin/google-chrome',
].find((path) => path && existsSync(path))
if (!chromium) throw Error('Set BODYLEDGER_TEST_CHROME to the Chromium executable.')
const root = resolve('.local', 'phone-ui-' + randomUUID())
const outDir = join(root, 'site')
mkdirSync(root, { recursive: true })
console.log('Screenshots and report:', root)
const example = 'mobile-ui-qa'
execFileSync('cargo', ['build', '--manifest-path', 'src-tauri/Cargo.toml', '--example', example], {
  stdio: 'inherit',
})
await build({ build: { outDir }, logLevel: 'error' })
const server = await preview({
  build: { outDir },
  preview: { host: '127.0.0.1', port: 0, open: false },
  logLevel: 'error',
})
const page = 'http://127.0.0.1:' + server.httpServer.address().port
const helper = resolve(
  process.env.CARGO_TARGET_DIR || 'src-tauri/target',
  'debug',
  'examples',
  example + (process.platform === 'win32' ? '.exe' : ''),
)
const db = spawn(helper, [], { stdio: ['pipe', 'pipe', 'inherit'], windowsHide: true })
const profile = join(root, 'browser')
const browser = spawn(
  chromium,
  [
    '--headless',
    '--disable-background-networking',
    '--no-first-run',
    '--disable-extensions',
    '--no-default-browser-check',
    '--remote-debugging-port=0',
    '--user-data-dir=' + profile,
    'about:blank',
  ],
  { stdio: 'ignore', windowsHide: true },
)
let socket,
  id = 0
const queue = [],
  requests = new Map(),
  checks = [],
  screens = [],
  errors = []
function send(method, params = {}) {
  return new Promise((resolve, reject) => {
    requests.set(++id, { resolve, reject })
    socket.send(JSON.stringify({ id, method, params }))
  })
}
async function evaluate(expression) {
  const answer = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true })
  if (answer.exceptionDetails) throw Error(answer.exceptionDetails.exception?.description || expression)
  return answer.result.value
}
async function until(expression) {
  const deadline = Date.now() + 7000
  do {
    if (errors.length) throw Error(errors.join('\n'))
    if (await evaluate(expression)) return
    await delay(55)
  } while (Date.now() < deadline)
  throw Error(expression + ' timed out. ' + (await evaluate('document.body.innerText.slice(-600)')))
}
const verify = async (expression, name) => {
  await until(expression)
  checks.push(name)
}
const click = async (selector) => {
  const node =
    selector.startsWith('.') || selector.startsWith('[') || selector.startsWith('#')
      ? '$(' + JSON.stringify(selector) + ')'
      : 'btn(' + JSON.stringify(selector) + ')'
  await until('ready(' + node + ')')
  await evaluate('tap(' + node + ')')
}
const fill = async (selector, value) => {
  await until('$(' + JSON.stringify(selector) + ')!==null')
  await evaluate('fill($(' + JSON.stringify(selector) + '),' + JSON.stringify(value) + ')')
}
const view = (width, height) =>
  send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: true })
async function shot(
  name,
  widths = [
    [390, 844],
    [320, 568],
    [844, 390],
  ],
) {
  for (const [w, h] of widths) {
    await view(w, h)
    await delay(110)
    const layout = await evaluate('layout()')
    const file = name + '-' + w + 'x' + h
    const capture = await send('Page.captureScreenshot', { format: 'png' })
    writeFileSync(join(root, file + '.png'), Buffer.from(capture.data, 'base64'))
    if (layout.length) throw Error(file + ' layout: ' + JSON.stringify(layout))
    screens.push(file)
  }
  await view(390, 844)
}
// These functions run in a temporary Chromium profile, before the first React render.
function install() {
  const pending = new Map()
  let number = 0,
    granted = false,
    enabled = false
  window.$ = (selector, root = document) => root.querySelector(selector)
  window.all = (selector, root = document) => Array.from(root.querySelectorAll(selector))
  window.btn = (title) => all('button').find((b) => b.innerText.trim() === title && b.getClientRects().length)
  window.ready = (el) => !!(el && !el.disabled && el.getClientRects().length)
  window.fill = (el, value) => {
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value').set.call(el, String(value))
    el.dispatchEvent(new Event(el.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }))
  }
  window.tap = (el) => {
    el.scrollIntoView({ block: 'nearest' })
    const r = el.getBoundingClientRect()
    const hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)
    if (!el.contains(hit))
      throw Error('Obscured control ' + el.outerHTML.slice(0, 140) + ' by ' + hit?.outerHTML.slice(0, 140))
    el.click()
  }
  window.layout = () => {
    const bad = []
    for (const el of all(
      '.main-scroll,dialog[open],.dialog-body,.chooser,.basket,.phone-bar,.trial-table,.ba-feed,.set-dialog,.ba-compose,.food-row,.set-sheet',
    )) {
      if (!el.getClientRects().length || el.closest('details:not([open])')) continue
      if (el.scrollWidth > el.clientWidth + 2) bad.push([el.className, el.scrollWidth, el.clientWidth])
    }
    const rect = $('dialog[open]')?.getBoundingClientRect()
    if (rect && (rect.bottom > innerHeight + 1 || rect.right > innerWidth + 1 || rect.top < -1))
      bad.push(rect.toJSON())
    for (const el of all('dialog .food-list,.dialog-body,.ba-feed')) {
      if (el.getClientRects().length && el.clientHeight < 50)
        bad.push(['unusable scroll area', el.className, el.clientHeight])
    }
    return bad
  }
  window.receive = (id, response) => {
    const p = pending.get(id)
    pending.delete(id)
    if (response.error) p.reject(response.error)
    else p.resolve(response.result)
  }
  window.read = (action, payload = {}) =>
    new Promise((resolve, reject) => {
      pending.set(++number, { resolve, reject })
      window.bridge(JSON.stringify({ id: number, action, payload }))
    })
  window.image = () => {
    const c = document.createElement('canvas')
    c.width = c.height = 192
    const ctx = c.getContext('2d')
    ctx.fillStyle = '#40956c'
    ctx.fillRect(0, 0, 192, 192)
    return c.toDataURL('image/jpeg')
  }
  window.shared = []
  window.pickCount = 0
  window.__TAURI_INTERNALS__ = {
    invoke: async (command, args) => {
      if (command === 'ledger') return window.read(args.action, args.payload)
      if (command === 'device_action') {
        if (args.action === 'shared') return window.shared.splice(0)
        if (args.action === 'prepare' || args.action === 'pick') return '/cache/' + args.value
        if (args.action === 'finish') return true
        if (args.action === 'request') granted = true
        if (args.action === 'enable') enabled = true
        if (args.action === 'disable') enabled = false
        return { enabled, granted }
      }
      if (command === 'sync_ledger') return { paired: false, pending: 0, conflicts: 0 }
      if (command === 'agent_call' && args.name === 'ledger_status') return { ledgerId: 'phone-test' }
      if (command === 'secret_has') return false
      if (command === 'pick_images') {
        window.pickCount++
        return [window.image()]
      }
      if (command === 'plugin:dialog|message') return 'Yes'
      throw Error('Unexpected native call ' + command)
    },
  }
}
async function run() {
  const active = join(profile, 'DevToolsActivePort')
  for (let i = 0; i < 160 && !existsSync(active); i++) await delay(65)
  const port = readFileSync(active, 'utf8').split('\n')[0].trim()
  const targets = await (await fetch('http://127.0.0.1:' + port + '/json')).json()
  socket = new WebSocket(targets.find((t) => t.type === 'page').webSocketDebuggerUrl)
  await new Promise((resolve, reject) => {
    socket.onopen = resolve
    socket.onerror = reject
  })
  socket.onmessage = ({ data }) => {
    const event = JSON.parse(data)
    if (event.id) {
      const p = requests.get(event.id)
      requests.delete(event.id)
      if (event.error) p.reject(Error(event.error.message))
      else p.resolve(event.result)
    } else if (event.method === 'Runtime.bindingCalled') {
      const msg = JSON.parse(event.params.payload)
      queue.push({ id: msg.id, contextId: event.params.executionContextId })
      db.stdin.write(event.params.payload + '\n')
    } else if (event.method === 'Runtime.exceptionThrown') {
      errors.push(event.params.exceptionDetails.exception?.description || event.params.exceptionDetails.text)
    }
  }
  createInterface({ input: db.stdout }).on('line', (line) => {
    const { id, contextId } = queue.shift()
    send('Runtime.evaluate', { expression: 'receive(' + id + ',' + line + ')', contextId }).catch((e) => {
      if (!/context/i.test(e.message)) errors.push(e.message)
    })
  })
  await send('Runtime.enable')
  await send('Page.enable')
  await send('Runtime.addBinding', { name: 'bridge' })
  await send('Page.addScriptToEvaluateOnNewDocument', { source: '(' + install.toString() + ')()' })
  await view(390, 844)
  await send('Page.navigate', { url: page })
  await verify(
    "!!document.querySelector('.first-meal') && all('.phone-bar nav button').length===4 && all('.quick-log button').length===3",
    '首页及常用操作',
  )
  if (process.argv.includes('--assistant')) {
    const { runAssistantTests } = await import('./assistant-ui.mjs')
    await runAssistantTests({ evaluate, until, verify, shot, click, fill, view, send })
    if (errors.length) throw Error(errors.join('\n'))
    return
  }
  await shot('home')
  await click('.week-toggle')
  await verify("all('.week-grid button').length===7", '展开周预算')
  await click('.week-toggle')
  await click('手动记')
  await until("!!$('.pick-food')")
  await shot('choose', [
    [390, 844],
    [320, 568],
    [844, 390],
    [360, 362],
  ])
  await fill('.chooser input[type=search]', '中粒 熟米饭')
  await until("!!$('.pick-food') && $('.pick-food').innerText.includes('白米饭')")
  await click('.pick-food')
  await fill('.basket-qty', 150)
  await click('再选食物')
  await fill('.chooser input[type=search]', '大号水煮蛋')
  await until("!!$('.pick-food') && $('.pick-food').innerText.includes('水煮鸡蛋')")
  await click('.pick-food')
  await fill('.basket-line:nth-child(2) select', '个')
  await verify(
    "$('.trial-table')?.innerText.includes('350') && $('.basket-line:nth-child(2) input').value==='2'",
    '150 克米饭和 2 个鸡蛋换算，试算 350 kcal',
  )
  await shot('preview', [
    [390, 844],
    [320, 568],
    [844, 390],
    [360, 370],
  ])
  await click('确认记账')
  await verify(
    "all('.meal-detail').length===2 && all('.meal-detail:not([open]) summary .macro-numbers small').length===6 && all('.meal-time time').length===2",
    '独立显示时间、重量、热量和三大营养素',
  )
  await verify(
    `read('summary',{date:$('.date-picker input').value}).then(r=>r.total.kcal===350 && r.total.protein===16.15 && r.total.fat===10.93 && r.total.carbs===44.01)`,
    '真实 Rust 账本四项合计',
  )
  await click('[aria-label="关闭提示"]')
  await shot('saved')
  await click('.meal-detail summary')
  await click('编辑')
  await fill('.basket-qty', 120)
  await until("$('.trial-table')?.innerText.includes('311')")
  await click('保存更正')
  await verify(
    "$('.meal-portion').innerText.includes('120') && $('.energy-text').innerText.includes('311')",
    '单项更正',
  )
  await click('撤销')
  await verify("$('.energy-text').innerText.includes('350')", '撤销更正')
  await click('.meal-detail summary')
  await click('删除')
  await click('确认删除')
  await verify(
    "all('.meal-detail').length===1 && $('.meal-portion').innerText.includes('100 g')",
    '删除单项保留另一食物快照',
  )
  await click('撤销')
  await until("all('.meal-detail').length===2")
  await send('Page.reload')
  await delay(250)
  await verify(
    "document.querySelectorAll('.meal-detail').length===2 && $('.energy-text').innerText.includes('350')",
    '重开后恢复已保存明细',
  )
  await click('历史')
  await verify("all('.history-jump option').length===2", '历史饮食日期')
  await click('食物')
  await until("!!$('.food-id')")
  await shot('foods')
  await click('自定义食物')
  await shot('custom')
  await evaluate("window.dispatchEvent(new Event('bodyledger-back'))")
  await verify("!$('dialog[open]') && !!$('.library')", '系统返回先关弹窗')
  await click('身体')
  await fill('[name=weight]', 77.2)
  await shot('weight')
  await click('保存测量')
  await verify(
    "$('.bl-journal').innerText.includes('77.2') && $('.bl-morning + p')?.innerText.includes('有效晨重')",
    '有效晨重与同日重复提醒',
  )
  await click('活动与恢复')
  await fill('[name=steps]', 5120)
  await shot('daily')
  await click('保存日常')
  await verify("read('list').then(r=>r.rows.some(row=>row.steps===5120))", '日常记录持久化')
  await click('照片对比')
  await click('拍照')
  await until("!!$('.bl-upload img')")
  await click('用助手分析')
  await verify("!!$('.ba-photos img') && window.pickCount===1", '本机照片单独交由助手预览')
  await shot('assistant')
  await click('[aria-label="关闭"]')
  await click('保存照片')
  await verify("!!$('.bl-compare img')", '合成照片本地保存并读取')
  await shot('photo')
  await click('趋势')
  await verify("!!$('.bl-chart canvas')", '真实趋势数据绘图')
  await shot('trends')
  await click('自定义')
  await shot('range', [[320, 568]])
  await click('[aria-label="个人档案与设置"]')
  await until("!!$('.set-plan')")
  await shot('settings')
  await click('新增目标')
  await shot('target')
  await click('保存目标')
  await verify("!$('dialog') && $('.set-fold')?.innerText.includes('2')", '保存阶段目标')
  await click('提醒与建议')
  await click('新建提醒')
  await shot('reminder')
  await click('保存提醒')
  await verify("!!$('.rem-line') && !$('.tray-option')", '手机提醒，隐藏托盘设置')
  await click('[aria-label="手机系统通知"]')
  await verify("$('.rem-switch[aria-label=手机系统通知]').ariaChecked==='true'", '模拟授权并启用系统通知')
  await click('设备同步')
  await until("!!$('.ledger-sync input')")
  await shot('pair')
  await click('助手设置')
  await click('模型与权限')
  await until("!!$('.ba-options')")
  await shot('assistant-settings')
  await click('[aria-label="关闭"]')
  await click('操作记录')
  await verify("all('.set-history tbody tr').length>3", '查看修改历史')
  await click('数据与备份')
  await until("!!$('.manage-sections')")
  await shot('data')
  await click('创建备份')
  await verify("$('.set-notice')?.innerText.includes('完整备份已创建')", '创建隔离备份')
  await click('JSON')
  await verify("$('.set-notice')?.innerText.includes('已导出')", '导出 JSON')
  await fill('[aria-label=导入格式]', 'json')
  await click('选择文件')
  await click('开始预检')
  await verify("$('.set-report')?.innerText.includes('预检完成')", '导出文件重新预检')
  await shot('import')
  await click('今天')
  await evaluate("window.shared=[image(),image()];window.dispatchEvent(new Event('bodyledger-share'))")
  await verify(
    "all('.ba-photos img').length===2 && window.pickCount===1",
    '系统分享多图进入助手，不重复调取相册',
  )
  if (errors.length) throw Error(errors.join('\n'))
}
const timeout = setTimeout(() => {
  browser.kill()
  db.kill()
  console.error('mobile UI timed out')
  process.exit(1)
}, 150000)
try {
  await run()
} catch (e) {
  errors.push(e.stack)
  process.exitCode = 1
} finally {
  clearTimeout(timeout)
  db.stdin.end()
  if (socket?.readyState === 1) socket.send(JSON.stringify({ id: ++id, method: 'Browser.close' }))
  else browser.kill()
  socket?.close()
  await server.close()
  const report = { checks, screens, errors }
  writeFileSync(join(root, 'report.json'), JSON.stringify(report, null, 2))
  console.log(JSON.stringify(report, null, 2))
}
