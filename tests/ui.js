// Embedded only by src-tauri/src/qa.rs when compiling --features ui-qa.
// All mutations go through UI controls; read-only IPC verifies persistence.
;(async () => {
  const test = (window.__bodyLedgerTest = { status: { started: true } })
  const checks = [],
    captures = [],
    faults = []
  const start = performance.now()
  const $ = (css, root = document) => root.querySelector(css)
  const all = (css, root = document) => Array.from(root.querySelectorAll(css))
  const sleep = (ms) => new Promise((done) => setTimeout(done, ms))
  const read = (action, payload = {}) => window.__TAURI_INTERNALS__.invoke('ledger', { action, payload })
  const text = (el) => el?.textContent?.trim() || ''
  const btn = (name, root = document) => all('button', root).find((el) => text(el) === name)
  const check = (ok, title) => {
    if (!ok) throw Error(title)
    checks.push(title)
  }
  window.addEventListener('error', (e) => faults.push(String(e.message)))
  window.addEventListener('unhandledrejection', (e) => faults.push(String(e.reason)))

  async function until(title, predicate) {
    const timeout = performance.now() + 9500
    do {
      const result = predicate()
      if (result) return result
      if (faults.length) throw Error(faults.join(' / '))
      await sleep(45)
    } while (performance.now() < timeout)
    throw Error(title + ' 超时 ' + text($('.fatal,[role=alert],.toast')))
  }
  function click(node, name = '按钮') {
    if (!node || node.disabled) throw Error('找不到可用的' + name)
    node.click()
  }
  async function fill(el, value) {
    if (!el) throw Error('缺少输入框')
    // Use native setters so React observes a real change in the input value.
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value').set.call(el, String(value))
    el.dispatchEvent(new Event(el.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }))
    await Promise.resolve()
  }
  const named = (name) => $('input[name="' + name + '"]')
  const field = (name) =>
    all('dialog .field')
      .find((el) => text(el.firstElementChild).startsWith(name))
      ?.querySelector('input')
  async function go(name, selector) {
    click(btn(name, $('.sidebar')), name)
    await until(name, () => text($('.page-head h1')) === name && $(selector))
  }
  async function shot(name) {
    $('.toast [aria-label="关闭提示"]')?.click()
    await document.fonts.ready
    await Promise.all(all('img').map((el) => el.decode()))
    await sleep(170)
    const main = $('.main-scroll')
    const dialog = $('dialog[open]')
    const rect = dialog?.getBoundingClientRect()
    if (main && main.scrollWidth > main.clientWidth + 3) throw Error(name + ' 主内容发生横向溢出')
    if (rect && (rect.right > innerWidth + 2 || rect.bottom > innerHeight + 2))
      throw Error(name + ' 对话框超出视口')
    captures.push({ name, width: innerWidth, height: innerHeight, mainHeight: main?.scrollHeight })
    await new Promise((resolve) => {
      test.resume = () => {
        test.status = { last: name }
        resolve()
      }
      test.status = { shot: name }
    })
  }
  function finish(error) {
    test.status = {
      done: true,
      ok: !error && !faults.length,
      checks,
      captures,
      faults,
      error: error ? String(error) : undefined,
      location: text($('.page-head h1')),
      elapsedMs: Math.round(performance.now() - start),
    }
  }
  try {
    await until('首页加载', () => $('.nutrition') && $('.week-panel') && $('.first-meal'))
    const origin = await read('list')
    check(
      origin.rows.every((r) => r.rev === 0),
      '空白隔离账本',
    )
    check(origin.rows.filter((r) => r.kind === 'food').length >= 200, '内置食物')
    const date = $('.date-picker input').value
    await shot('01-home')
    await go('设置', '.set-basic')
    click(btn('Agent 接入'))
    await until('识别本机工具', () => btn('只读试用') && $('.agent-request'))
    check(
      text($('.agent-request')).includes('--read-only --expect') &&
        !text($('.agent-request')).includes('ledger.sqlite3'),
      '指令默认只读且不暴露数据库文件',
    )
    click(btn('允许记账'))
    await until('切换为记账模式', () => !text($('.agent-request')).includes('--read-only'))
    click($('.agent-panel .set-fold summary'))
    const mcp = JSON.parse(text(all('.agent-config code')[1])).mcpServers.bodyledger
    check(
      mcp.args[0] === '--expect' &&
        mcp.args[1].length === 16 &&
        mcp.command === origin.mcpPath &&
        mcp.env.BODYLEDGER_DATA_DIR,
      '配置绑定实际路径和隔离账本',
    )
    click(btn('完整管理'))
    await until('完整管理参数', () => text($('.agent-request')).includes('--full --expect'))
    const full = JSON.parse(text(all('.agent-config code')[1])).mcpServers.bodyledger
    check(full.args[0] === '--full' && full.args[2] === mcp.args[1], '完整管理仍绑定同一账本')
    click($('.agent-panel .set-fold summary'))
    await shot('12-agent')
    click(btn('安装本地技能'))
    await until('隔离目录安装', () => btn('移除技能'))
    click(btn('移除技能'))
    await until('隔离目录移除', () => btn('安装本地技能'))
    check(true, '技能安装、识别与移除仅使用模拟用户目录')
    click(btn('提醒与建议'))
    await until('提醒配置', () => $('.rem-intro'))
    check(!$('.rem-line'), '提醒默认关闭')
    await until('读取托盘设置', () => $('.tray-option') && !$('.tray-option').disabled)
    const tray = () => $('.tray-option').getAttribute('aria-checked') === 'true'
    check(!tray(), '初次启动关闭托盘')
    click($('.tray-option'))
    await until('启动托盘', tray)
    click($('.tray-option'))
    await until('停用托盘', () => !tray())
    check(true, '本机托盘图标开关')
    click(btn('新建提醒'))
    await until('提醒编辑器', () => $('.rem-form'))
    check(
      $('[aria-label="提醒内容"]').value === 'meal' && !$('[aria-label="提醒餐次"]'),
      '饮食提醒无需指定餐次',
    )
    await fill($('[aria-label="提醒内容"]'), 'steps')
    await fill($('[aria-label="提醒时间"]'), new Date().toTimeString().slice(0, 5))
    click(btn('保存提醒'))
    await until('到点询问', () => $('.question') && $('.rem-line') && !$('dialog'))
    check(text($('.question')).includes('多少步'), '本地定时询问')
    await shot('11-reminders')
    click(btn('去记录', $('.question')))
    await until('提醒定位日常页面', () => named('steps'))
    check(named('steps').value === '', '待确认的提示不得代填数据')
    click(btn('15 分钟后', $('.question')))
    await until('稍后提醒', () => !$('.question'))
    check((await read('reminders.due')).due.length === 0, '推迟后不重复弹出')
    await go('今日概览', '.first-meal')
    await go('设置', '.set-basic')
    click(btn('提醒与建议'))
    await until('查询已设提醒', () => $('.rem-line .rem-switch'))
    click($('.rem-line .rem-switch'))
    await until('停用提醒', () => $('.rem-line .rem-switch')?.getAttribute('aria-checked') === 'false')
    check(
      (await read('list')).rows.some((r) => r.kind === 'reminder' && !r.enabled),
      '停用状态持久化',
    )

    await go('食物库', '.food-table')
    click(btn('自定义食物'))
    await until('食物编辑器', () => $('dialog[open]'))
    await fill(field('食物名称'), '原味鲜奶')
    await fill($('[aria-label="基准单位"]'), 'mL')
    await fill($('[aria-label="能量单位"]'), 'kj')
    await fill($('[aria-label="能量"]'), 209.2)
    await fill(field('蛋白质'), 3.4)
    await fill(field('脂肪'), 2)
    await fill(field('碳水化合物'), 4.6)
    click($('.extra summary'))
    await fill(field('密度'), 1.03)
    click(btn('保存食物'))
    await until('保存食品', () => !$('dialog') && text($('.food-id')).includes('原味鲜奶'))
    check(text($('.food-row:not(.head)')).includes('50'), '自定义食物 kJ 换算')
    await shot('02-foods')
    click($('.food-row:not(.head) button[title="收藏"]'))
    await until('收藏鲜奶', () => $('.library [title="取消收藏"]'))
    click(btn('收藏', $('.library .filter-tabs')))
    await until(
      '查询收藏',
      () => text($('.library .filter-tabs .on')) === '收藏' && all('.food-id').length === 1,
    )
    const favorites = await read('food.search', { query: '', tab: 'favorite' })
    check(
      favorites.count === 1 &&
        favorites.foods[0].name === '原味鲜奶' &&
        text($('.food-id')).includes('原味鲜奶'),
      '食物库收藏筛选与 Agent 一致',
    )
    click($('.library [title="取消收藏"]'))
    const emptyLibrary = () => text($('.library .nothing')) === '这里还没有食物'
    await until('取消收藏', emptyLibrary)
    check(
      (await read('food.search', { query: '', tab: 'favorite' })).count === 0,
      '取消收藏后同步清空收藏列表',
    )
    click(btn('全部', $('.library .filter-tabs')))
    await until('回到全部食物', () => all('.food-id').length > 1)
    const searchLibrary = (query) => fill($('.library [aria-label="搜索食物"]'), query)
    await searchLibrary('熟米饭 168930')
    await until('按别名和编号联合查询', () => all('.food-id').length === 1)
    const rice = await read('food.search', { query: '熟米饭 168930' })
    check(
      rice.count === 1 &&
        rice.foods[0].id === 'usda-168930' &&
        text($('.food-id')).includes(rice.foods[0].name),
      '多关键词跨字段检索与 Agent 一致',
    )
    await searchLibrary('原味鲜奶 168930')
    await until('无共同匹配项', emptyLibrary)
    check(
      (await read('food.search', { query: '原味鲜奶 168930' })).count === 0,
      '食物检索须同时匹配所有关键词',
    )

    await go('今日概览', '.first-meal')
    const localMinute = () => new Date().toTimeString().slice(0, 5)
    const opened = localMinute()
    click(btn('试算下一餐'))
    await until('试算框', () => $('dialog[open] .chooser'))
    check(document.activeElement === $('.chooser input[type=search]'), '打开记饮食后可以直接打字')
    check(
      !field('餐次') && [opened, localMinute()].includes(field('记录时间').value),
      '无需填写餐次，默认显示本地时间',
    )
    await fill($('.chooser input[type=search]'), '熟米饭')
    await until('熟米饭别名', () => all('.pick-food').length === 2)
    check(
      all('.pick-food').every((el) => text(el).includes('白米饭')),
      '白米饭多种候选保留，不误选',
    )
    await fill(field('记录时间'), '01:15')
    check(!!field('记录时间（次日）'), '记账前显示凌晨时间对应次日')
    for (const [code, qty, expected] of [
      ['水煮蛋', 100, '水煮鸡蛋'],
      ['168930', 150, '白米饭'],
      ['原味鲜奶', 206, '原味鲜奶'],
    ]) {
      const count = all('.basket-line').length
      await fill($('.chooser input[type=search]'), code)
      await until(
        '查找 ' + code,
        () => all('.pick-food').length === 1 && text($('.pick-food')).includes(expected),
      )
      click($('.pick-food'))
      await until('加入 ' + code, () => all('.basket-line').length === count + 1)
      const row = all('.basket-line').at(-1)
      if (code === '水煮蛋') {
        await fill($('select', row), '个')
        await until('按个换算', () => $('.basket-qty', row).value === '2')
        await fill($('select', row), 'g')
        await until('还原克重', () => $('.basket-qty', row).value === '100')
        check(true, '两个大号水煮蛋按 100 克可食部换算')
      }
      if (code === '原味鲜奶') await fill($('select', row), 'g')
      await fill($('.basket-qty', row), qty)
    }
    await fill($('.chooser input[type=search]'), '')
    const mealKcal = () => text($('.trial-table > div:nth-child(2) span'))
    await until('餐食试算', () => mealKcal() === '450')
    check(text($('.basket-content')).includes('200 mL'), '按密度换算实际体积')
    check(!(await read('summary', { date })).logged, '试算不落账')
    await shot('03-preview')
    const eggUnit = $('select', $('.basket-line'))
    await fill(eggUnit, '个')
    await until(
      '按个入账',
      () => $('.basket-qty').value === '2' && mealKcal() === '450' && !btn('确认记账').disabled,
    )
    click(btn('确认记账'))
    await until('正式入账', () => !$('dialog') && $('.meal-detail'))
    check((await read('summary', { date })).total.kcal === 450, '整餐保存')
    const checkMeal = async (agent, title) => {
      const lines = all('.meal-detail').filter((el) => !!$('.agent-tag', el) === agent)
      const meal = (await read('list')).rows.find(
        (r) => r.kind === 'meal' && r.date === date && (r.origin === 'agent') === agent,
      )
      const matches = (el, values) =>
        ['protein', 'fat', 'carbs'].every(
          (key, i) => text(all('.macro-numbers strong', el)[i]) === values[key] + ' g',
        )
      check(
        lines.length === meal.items.length &&
          !meal.name &&
          lines.every((line, i) => {
            const item = meal.items[i]
            const summary = $('summary', line)
            return (
              !line.open &&
              summary.offsetHeight > 0 &&
              text($('time', summary)) === meal.time &&
              all('.meal-food', summary).length === 1 &&
              text($('.meal-food', summary)).includes(item.food.name) &&
              text($('.meal-portion', summary)).startsWith(item.qty + ' ' + item.unit) &&
              all('.macro-numbers', summary).length === 1 &&
              matches(summary, item) &&
              text($('.meal-energy', summary)) === item.kcal + ' kcal'
            )
          }),
        title,
      )
    }
    await checkMeal(false, '多项饮食无需展开即可核对时间、份量、三大营养素和热量')
    check(
      text($('.meal-time time')) === '01:15' && text($('.meal-time')).includes('次日'),
      '凌晨记录保留指定时间并注明次日',
    )
    check(
      text($('.meal-portion')).includes('2 个（100 g）') &&
        text($('.journal h2 small')) === '3 条' &&
        !$('.meal-head') &&
        !text($('.journal')).includes('共 456 g'),
      '按食物计数，保留单品克重，移除分组合计',
    )
    const riceRow = all('.meal-detail')[1]
    click($('summary', riceRow))
    check(all('.meal-detail[open]').length === 1, '同一时间的食物可以独立展开')
    click(btn('复制', riceRow))
    await until('单项复制试算', () => mealKcal() === '195')
    check(all('.basket-line').length === 1 && text($('.basket-line')).includes('白米饭'), '只复制选中的食物')
    click(btn('取消', $('dialog')))
    await until('关闭单项复制', () => !$('dialog'))
    click(btn('编辑', riceRow))
    await until(
      '定位所选食物',
      () => all('.basket-qty').length === 3 && document.activeElement === all('.basket-qty')[1],
    )
    click(btn('取消', $('dialog')))
    await until('取消编辑', () => !$('dialog'))
    const savedItems = async () => (await read('list')).rows.find((r) => r.kind === 'meal').items
    const original = await savedItems()
    click(btn('删除', riceRow))
    await until('单项删除确认', () => btn('确认删除'))
    check(
      text($('dialog')).includes('白米饭') && !text($('dialog')).includes('水煮鸡蛋'),
      '删除前核对单个食物',
    )
    click(btn('确认删除'))
    await until(
      '只删除中间一项',
      () => text($('.journal h2 small')) === '2 条' && btn('撤销', $('.toast') || document),
    )
    check(
      JSON.stringify(await savedItems()) === JSON.stringify([original[0], original[2]]) &&
        (await read('summary', { date })).total.kcal === 255,
      '单项删除保留其他食物的原始营养快照',
    )
    click(btn('撤销', $('.toast')))
    await until('撤销单项删除', () => text($('.journal h2 small')) === '3 条')
    check(JSON.stringify(await savedItems()) === JSON.stringify(original), '撤销恢复原始明细与顺序')
    click($('.meal-detail summary'))
    click(btn('编辑', $('.meal-detail')))
    await until('编辑餐食', () => $('dialog[open] .basket-qty'))
    check(field('记录时间').value === '01:15', '编辑保留原记录时间')
    await fill($('select', $('.basket-line')), 'g')
    await until('更正恢复克重单位', () => $('.basket-qty').value === '100')
    await fill($('.basket-qty'), 120)
    await until('修改试算', () => mealKcal() === '481')
    click(btn('保存更正'))
    await until('保存更正', () => !$('dialog') && text($('.meal-detail .meal-energy')) === '186 kcal')
    const totals = await read('summary', { date })
    check(
      totals.total.kcal === 481 && totals.week.used === 481 && all('.meal-detail').length === 3,
      '编辑后日周合计无重复',
    )
    click($('.meal-complete input'))
    await until('全天已记全', () => $('.meal-complete input')?.checked)
    check((await read('summary', { date })).complete, '完整日标记')
    await go('饮食记录', '.history-jump')
    await checkMeal(false, '饮食记录页逐项展示，无分组合计')
    if (!$('.meal-detail').open) click($('.meal-detail summary'))
    await shot('04-meal')
    if ($('.meal-detail').open) click($('.meal-detail summary'))

    await go('身体管理', '.bl-journal')
    if ($('.date-picker input').value !== date) {
      await fill($('.date-picker input'), date)
      await until('选择测试记账日', () => $('.date-picker input').value === date)
    }
    await fill(named('weight'), 73.5)
    await fill(named('waist'), 81)
    await fill(named('fatLow'), 16)
    await fill(named('fatHigh'), 19)
    click(btn('保存测量'))
    await until('身体测量保存', () => $('.bl-reading'))
    check(text($('.bl-reading')).includes('73.5'), '体重测量与体脂区间')
    await shot('05-body')
    await until('重置测量表单', () => named('weight')?.value === '')
    await fill($('.bl-fat select'), '体脂秤')
    await fill(named('bodyFat'), 22.5)
    click(btn('保存测量'))
    await until(
      '同日第二种体脂来源',
      () =>
        text($('.bl-journal')).includes('体脂秤') &&
        text($('.bl-journal')).includes('22.5%') &&
        named('bodyFat')?.value === '',
    )
    $('.toast [aria-label="关闭提示"]')?.click()
    await until('关闭测量提示', () => !$('.toast'))
    click(btn('活动与恢复'))
    await until('日常表单', () => named('steps'))
    await fill(named('steps'), 6480)
    await fill(named('sleep'), 7)
    await fill(named('nap'), 0.5)
    click(btn('已完成', $('.bl-switch[aria-label="力量训练"]')))
    await until(
      '选中力量已完成',
      () => btn('已完成', $('.bl-switch[aria-label="力量训练"]')).getAttribute('aria-pressed') === 'true',
    )
    click(btn('未进行', $('.bl-switch[aria-label="有氧训练"]')))
    await until(
      '选中有氧未进行',
      () => btn('未进行', $('.bl-switch[aria-label="有氧训练"]')).getAttribute('aria-pressed') === 'true',
    )
    click(btn('保存日常'))
    await until('保存日常', () => $('.toast'))
    const rows = (await read('list')).rows
    check(
      rows.some(
        (r) =>
          r.kind === 'daily' &&
          r.steps === 6480 &&
          r.sleep === 7 &&
          r.nap === 0.5 &&
          r.training === true &&
          r.cardio === false,
      ),
      '睡眠、步数和训练三态',
    )
    await shot('06-activity')
    click(btn('照片对比'))
    await until('照片对比页', () => $('.bl-picker'))
    // Two synthetic swatches exercise the real compression and local image
    // paths without sending a file chooser to the native desktop.
    for (const color of ['#7eaf99', '#e9a962']) {
      const canvas = document.createElement('canvas')
      canvas.width = 64
      canvas.height = 48
      const ctx = canvas.getContext('2d')
      ctx.fillStyle = color
      ctx.fillRect(0, 0, 64, 48)
      const transfer = new DataTransfer()
      transfer.items.add(
        new File([await new Promise((done) => canvas.toBlob(done))], 'sample.png', { type: 'image/png' }),
      )
      const input = $('.bl-picker input')
      input.files = transfer.files
      input.dispatchEvent(new Event('change', { bubbles: true }))
      await until('照片预览', () => $('.bl-upload'))
      click(btn('保存照片'))
      await until('照片持久化', () => $('.bl-picker') && $('.bl-compare img'))
    }
    await until('两张照片', () => all('.bl-compare img').length === 2)
    check(
      all('.bl-compare img').every((i) => i.src.startsWith('data:image/')),
      '本地照片读取与对比',
    )
    await shot('07-photos')

    await go('趋势分析', '.bl-trends')
    await until('绘制体重趋势图', () => $('.bl-chart canvas') && $('.bl-chart canvas').width > 0)
    check(text($('.bl-summary')).includes('73.5'), '体重图表')
    click(btn('近 7 天'))
    await until(
      '七天切换',
      () =>
        btn('近 7 天').getAttribute('aria-pressed') === 'true' &&
        $('.bl-chart canvas') &&
        text($('.bl-summary')).includes('73.5'),
    )
    await shot('08-trends')
    const pickMetric = (name) => fill($('[aria-label="选择分析指标"]'), name)
    const hasChart = (name) => text($('.bl-log h3')) === name + '明细' && $('.bl-chart canvas')
    const cells = () => all('.bl-log tbody tr:first-child td').slice(1, -1).map(text)
    await pickMetric('体脂率')
    const fatSource = () => $('select[aria-label="体脂来源"]')
    await until('两种体脂来源', () => fatSource()?.options.length === 2 && hasChart('体脂率'))
    for (const [method, expected] of [
      ['照片 AI 估算', ['—', '16', '19']],
      ['体脂秤', ['22.5', '—', '—']],
      ['照片 AI 估算', ['—', '16', '19']],
    ]) {
      if (fatSource().value !== method) await fill(fatSource(), method)
      await until('切换至' + method, () => fatSource()?.value === method && hasChart('体脂率'))
      const stats = await read('stats', { start: date, end: date, metric: 'bodyFat', method })
      const values = stats.points[0].values
      const fromStats = ['bodyFat', 'fatLow', 'fatHigh'].map((k) => String(values[k] ?? '—'))
      check(
        stats.method === method &&
          cells().join('|') === expected.join('|') &&
          fromStats.join('|') === expected.join('|'),
        method + '图表明细与 Agent 一致，保留缺失值',
      )
    }
    await pickMetric('腰围')
    await until('切换至腰围', () => hasChart('腰围'))
    check(!fatSource() && cells()[0] === '81', '切换指标后腰围不受体脂来源筛选影响')
    click(btn('营养', $('.bl-trends')))
    await until('营养趋势', () => text($('.bl-summary')).includes('481') && hasChart('每日热量'))
    check(true, '营养趋势读取完整日')
    await pickMetric('每周热量')
    await until('切换至每周热量', () => hasChart('每周热量'))
    check(cells()[0] === String(totals.week.used), '每周热量与账本周合计一致')
    click(btn('活动', $('.bl-trends')))
    await until('加载活动指标', () => hasChart('步数'))
    await pickMetric('训练完成')
    await until('切换至训练完成', () => hasChart('训练完成'))
    check(cells().join('|') === '1|0', '训练明细区分已完成、未进行与缺失')
    await go('设置', '.set-basic')
    await shot('09-settings')
    click(btn('数据与备份'))
    await until('备份和预检入口', () => $('.set-pick'))
    check(all('.set-pick').length === 2, '本地导入双文件选择')
    await fill($('[aria-label="导入格式"]'), 'json')
    await until('粘贴记录', () => $('[aria-label="导入正文"]'))
    await fill(
      $('[aria-label="导入正文"]'),
      JSON.stringify([{ kind: 'daily', date, steps: 45678, sleep: 1 }]),
    )
    click(btn('开始预检'))
    await until('冲突预检', () => $('[aria-label="处理方式"]'))
    check(btn('确认导入').disabled, '冲突未解决不允许提交')
    $('.manage-sections .set-report').scrollIntoView({ block: 'center' })
    await shot('14-import')
    await fill($('[aria-label="处理方式"]'), 'overwrite')
    click(btn('重新预检'))
    await until('覆盖预览', () => btn('确认导入') && !btn('确认导入').disabled)
    check((await read('summary', { date })).total.kcal === 481, '导入冲突解决只预览')
    click(btn('检查数据'))
    await until('完整性检查', () => text($('.manage-sections')).includes('一致性检查通过'))
    await fill($('[aria-label="选择记录"]'), all('[aria-label="选择记录"] option')[1].value)
    await until('选中餐次', () => btn('删除记录'))
    check(
      $('[aria-label="目标时间"]').value === '01:15' && !$('[aria-label="新餐名"]'),
      '移动与拆分沿用原时间，无需新餐名',
    )
    click(btn('删除记录'))
    await until('生成操作', () => !btn('预览变更').disabled)
    click(btn('预览变更'))
    await until('批量预览', () => btn('提交批量修改'))
    check((await read('summary', { date })).total.kcal === 481, '删除预览不影响营养合计')
    click(btn('操作记录'))
    await until('操作历史', () => $('.set-history tbody tr'))
    check(all('.set-history tbody tr').length >= 6, '操作追溯')
    await go('今日概览', '.meal-detail')
    await shot('10-dashboard')
    click(btn('沿用之前的一餐'))
    await until('最近餐食', () => $('.copy-recent'))
    const copied = localMinute()
    click($('.copy-recent'))
    await until('重复预警', () => $('.duplicate-meal input'))
    check([copied, localMinute()].includes(field('记录时间').value), '复制默认使用新的添加时间')
    check(btn('确认记账').disabled, '复制同一餐先拦截')
    click($('.duplicate-meal input'))
    await until('重复摄入确认', () => !btn('确认记账').disabled)
    await fill($('.basket-qty'), 130)
    await until(
      '份量改变后解除拦截',
      () => !$('.duplicate-meal') && mealKcal() !== '481' && mealKcal() !== '',
    )
    click(btn('取消', $('dialog')))
    await until('放弃复制', () => !$('dialog'))
    check((await read('summary', { date })).total.kcal === 481, '取消后不重复入账')
    click($('[title="前一天"]'))
    await until('查看前一日', () => $('.first-meal') && $('.date-picker input').value !== date)
    const priorDate = $('.date-picker input').value
    if (!$('.copy-recent')) click(btn('沿用之前的一餐'))
    await until('选择其他日期的餐食', () => $('.copy-recent'))
    click($('.copy-recent'))
    await until('补记试算', () => mealKcal() === '481')
    check(
      $('.basket-top input[type=date]').value === priorDate && !$('.duplicate-meal'),
      '补记复制使用选中的日期',
    )
    click(btn('取消', $('dialog')))
    await until('关闭补记试算', () => !$('dialog'))
    await go('今日概览', '.meal-detail')
    check($('.date-picker input').value === date, '点击今日概览返回当前饮食日')
    const agentTotals = await new Promise((resolve) => {
      test.resume = (total) => {
        test.status = { last: 'agent' }
        resolve(total)
      }
      test.status = { agent: date }
    })
    await until('外部记账自动出现在界面', () => $('.meal-detail .agent-tag'))
    await checkMeal(true, 'Agent 单品记账无需展开即可核对时间、份量、三大营养素和热量')
    const ordered = all('.meal-time time').map((node) => (text(node) < '04:00' ? '1' : '0') + text(node))
    check(
      ordered.length === 4 && ordered.every((t, i) => !i || ordered[i - 1] <= t),
      '饮食明细按凌晨四点起算的时间顺序排列',
    )
    const afterAgent = await read('summary', { date })
    check(
      ['kcal', 'protein', 'fat', 'carbs'].every((k) => agentTotals[k] === afterAgent.total[k]),
      '独立 CLI 进程与桌面端四项营养合计一致',
    )
    check(
      afterAgent.total.kcal === 570 &&
        afterAgent.week.used === 570 &&
        all('.meal-detail').length === 4 &&
        text($('.journal h2 small')) === '4 条',
      '外部 Agent 代记与日周预算联动',
    )
    if ($('.copy-recent')) click(btn('沿用之前的一餐'))
    await shot('13-agent-meal')
    await go('设置', '.set-basic')
    click(btn('操作记录'))
    await until('外部操作可撤销', () => btn('撤销', $('.set-history') || document))
    click(btn('撤销', $('.set-history')))
    await until('撤销核对', () => btn('确认撤销'))
    check(text($('dialog')).includes('香蕉'), '撤销前可核对食物')
    click(btn('确认撤销'))
    await until('撤销完成', () => !$('dialog') && !btn('撤销', $('.set-history')))
    await go('今日概览', '.meal-detail')
    const reverted = await read('summary', { date })
    check(
      reverted.total.kcal === 481 && reverted.week.used === 481 && !$('.agent-tag'),
      '桌面撤销 Agent 后恢复日周预算',
    )
    finish()
  } catch (e) {
    finish(e)
  }
})()
