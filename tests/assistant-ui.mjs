// Invoked by node tests/mobile-ui.mjs --assistant. Use the normal React
// component and the Rust QA database. No provider network or real credentials.
function installAssistantFixture() {
  const fallback = window.__TAURI_INTERNALS__.invoke
  const d = new Date()
  if (d.getHours() < 4) d.setDate(d.getDate() - 1)
  const date = [
    d.getFullYear(),
    String(d.getMonth() + 1).padStart(2, '0'),
    String(d.getDate()).padStart(2, '0'),
  ].join('-')
  let configured = false
  window.requests = []
  window.scenario = 'meal'
  window.__TAURI_INTERNALS__.invoke = async (command, args) => {
    if (command === 'secret_has') return configured
    if (command === 'secret_set') {
      if (args.name !== 'deepseek' || (args.value !== '' && args.value !== 'synthetic-qa-fixture'))
        throw Error('Unexpected secret')
      configured = !!args.value
      return
    }
    if (command === 'agent_tools') {
      return ['meal_preview', 'food_search', 'meal_save', 'food_save', 'measure_save'].map((name) => ({
        name,
        description: name,
        inputSchema: { type: 'object', properties: {} },
      }))
    }
    if (command === 'agent_call') {
      const { name, payload, mode } = args
      if (name === 'ledger_status')
        return {
          ledgerId: 'assistant-test',
          revision: (await read('list')).version,
          diaryDate: date,
          today: date,
          mode,
        }
      if (name === 'food_search') return read('food.search', payload)
      if (name === 'meal_preview') return read('preview', payload)
      if (name === 'day_summary') return read('summary', payload)
      if (mode === 'read-only') throw Error('Unexpected write')
      if (['measure_save', 'meal_save', 'food_save'].includes(name)) {
        const row = await read('save', { ...payload, kind: name.split('_')[0] })
        if (window.scenario === 'lost') {
          window.scenario = 'meal'
          throw Error('模拟返回中断')
        }
        return name === 'meal_save' ? { record: row } : row
      }
      throw Error('Unexpected tool ' + name)
    }
    if (command === 'assistant_model') {
      window.requests.push(args.payload)
      if (!configured) throw Error('Request without test credential')
      if (window.scenario === 'timeout') throw Error('模型请求超时')
      if (window.scenario === 'wait')
        return new Promise((resolve) => {
          window.finish = resolve
        })
      if (args.payload.images) {
        if (args.payload.approvedImages !== args.payload.images.length || args.payload.tools)
          throw Error('Unauthorized photo')
        return {
          content:
            window.scenario === 'body'
              ? JSON.stringify({ analysis: '姿势和光线可能影响结果。', fatLow: 15, fatHigh: 20 })
              : '合成包装标签：每 100 g 为 418.4 kJ。',
        }
      }
      if (window.scenario === 'query') return { content: '还需核对本日摄入。' }
      let name = 'meal_save'
      let value = {
        date,
        items: [
          { foodId: 'usda-168930', qty: window.scenario === 'lost' ? 120 : 150, unit: 'g' },
          { foodId: 'usda-173424', qty: 2, unit: '个' },
        ],
      }
      if (window.scenario === 'label') {
        name = 'food_save'
        value = {
          name: '测试酸奶',
          brand: '合成',
          source: 'label',
          basis: 100,
          unit: 'g',
          kj: 418.4,
          protein: 6,
          fat: 2,
          carbs: 12,
        }
      }
      return {
        tool_calls: [
          { id: 'test', type: 'function', function: { name, arguments: JSON.stringify({ value }) } },
        ],
        tokens: 80,
      }
    }
    return fallback(command, args)
  }
  window.stored = () => localStorage.getItem('bodyledger.assistant.v1.assistant-test') || ''
}
export async function runAssistantTests({ evaluate, until, verify, shot, click, fill }) {
  const type = async (text) => {
    await fill('.ba-compose textarea', text)
    await click('发送')
  }
  const close = () => click('[aria-label="关闭"]')
  const open = () => click('.quick-log .speak')
  await evaluate('(' + installAssistantFixture.toString() + ')()')
  await open()
  await click('设置密钥')
  await fill('.ba-options input[type=password]', 'synthetic-qa-fixture')
  await click('保存密钥')
  await verify(
    "ready($('[aria-label=拍照]'))&&!stored().includes('synthetic-qa-fixture')",
    '模型密钥不写入会话',
  )
  await click('[aria-label=拍照]')
  await click('[aria-label=选择相册图片]')
  await verify("all('.ba-photos img').length===2&&requests.length===0", '选图只在本机预览')
  await click('[aria-label="裁剪第 1 张"]')
  await fill('.ba-editor input', '35')
  await click('应用裁剪')
  await verify("$('.ba-photos img').naturalHeight<192 && requests.length===0", '本地裁掉顶部，不上传')
  await shot('crop')
  await click('不发图，移除全部')
  await evaluate("window.scenario='query'")
  await type('今天还剩多少？')
  await verify(
    "requests.length===1&&!requests[0].images&&$('.ba-msg.ba-assistant')?.innerText.includes('没有更改')",
    '拒绝授权后文字请求不含图',
  )
  await evaluate("window.scenario='meal'")
  const prompt = '已吃中粒熟米饭 150 克、两个大号水煮蛋'
  await type(prompt)
  await verify(
    "all('.ba-food').length===2&&$('.ba-total')?.innerText.includes('350')&&$('.ba-total').innerText.includes('16.15')",
    '明确两项直接记录，显示时间和营养',
  )
  await shot('receipt')
  await type(prompt)
  await verify("!!btn('确认又吃了一次')&&$('.ba-feed').innerText.includes('疑似重复')", '重复不自动写入')
  await click('放弃')
  await close()
  await verify(
    "all('.meal-detail').length===2&&$('.energy-text').innerText.includes('350')",
    '看板总计和两个独立明细同步刷新',
  )
  await evaluate(
    "window.scenario='label';window.shared=[image(),image()];window.dispatchEvent(new Event('bodyledger-share'))",
  )
  await until("all('.ba-photos img').length===2")
  await fill('.ba-card select', '食品标签')
  await click('发给 DeepSeek 识别 2 张')
  await verify(
    "!!btn('确认食物档案')&&requests.filter(r=>r.images).length===1&&!stored().includes('data:image/')",
    '两张图只授权一次，标签先核对',
  )
  await shot('label')
  await close()
  await open()
  await verify("!!btn('确认食物档案')&&!$('.ba-photos')", '关闭后恢复核对草稿，不恢复图片')
  await click('确认食物档案')
  await until("$('.ba-feed').innerText.includes('食物档案已保存')")
  await type('刚吃了 82 克')
  await verify(
    "$('.ba-food')?.innerText.includes('82 g')&&$('.ba-total')?.innerText.includes('82 kcal')",
    '标签后回复份量直接按本机数据记账',
  )
  await click('[aria-label=拍照]')
  await fill('.ba-card select', '身体变化')
  await evaluate("window.scenario='body'")
  await click('发给 DeepSeek 识别 1 张')
  await verify(
    "!!btn('确认身体测量')&&$('.ba-feed').innerText.includes('15–20%')",
    '身体照单独授权及区间确认',
  )
  await shot('body')
  await click('确认身体测量')
  await verify(
    "read('list').then(r=>r.rows.some(row=>row.fatLow===15&&row.fatHigh===20&&row.method==='照片估算'&&!row.image))",
    '只保存区间、方法和局限',
  )
  await evaluate("window.scenario='timeout'")
  await click('[aria-label=拍照]')
  await click('发给 DeepSeek 识别 1 张')
  await verify("$('.ba-error')?.innerText.includes('超时')&&!$('.ba-photos')", '超时后不自动重传')
  await evaluate("window.scenario='wait'")
  await type('暂时不处理这条')
  await until("typeof window.finish==='function'")
  await click('停止')
  await evaluate("window.finish({content:'late'})")
  await verify(
    "$('.ba-error')?.innerText.includes('已停止')&&$('.ba-compose textarea').value==='暂时不处理这条'",
    '停止请求保留输入',
  )
  await evaluate("window.scenario='lost'")
  await type('已吃中粒熟米饭 120 克、两个大号水煮蛋')
  await verify("!!btn('按原请求重试')", '模拟写入成功后响应断开')
  await close()
  await open()
  await click('按原请求重试')
  await verify(
    "$('.ba-total')?.innerText.includes('311 kcal')&&!btn('按原请求重试')",
    '重开后复用凭据恢复回执',
  )
  await verify("read('list').then(r=>r.rows.filter(row=>row.kind==='meal').length===3)", '恢复时未重复记账')
  await click('.ba-top .text-btn')
  await fill('.ba-options select', 'read-only')
  await click('返回对话')
  await type(prompt)
  await verify("$('.ba-error')?.innerText.includes('越权')", '只读模式拦截模拟模型的强写')
  await verify(
    "!stored().includes('synthetic-qa-fixture')&&!stored().includes('data:image/')&&requests.filter(r=>r.images).length===3",
    '会话无图片或密钥，授权次数对应请求次数',
  )
}
