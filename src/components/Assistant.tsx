import { useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Camera, Check, Crop as CropIcon, ImagePlus, Send, Settings2, Square, Undo2, X } from 'lucide-react'
import { foodName, fmt, sourceName } from '../api'
import { pickImages } from '../platform'
import { Dialog, Field, NumSummary } from './Shared'
import {
  commit,
  explain,
  remindersDue,
  replyReminder,
  revise,
  run,
  undoPreview,
  type Client,
  type Mode,
  type Outcome,
  type Purpose,
  type Reminder,
  type Ticket,
  type Turn,
} from '../assistant/session'
import { fullFrame, preparePhoto, type Crop } from '../assistant/images'
import './assistant.css'

export type AssistantEntry = 'chat' | 'camera' | 'photos' | 'body' | 'settings'
type Props = {
  initial: AssistantEntry
  sharedImages?: string[]
  date: string
  close: () => void
  refresh: () => Promise<unknown> | void
  notify: (text: string) => void
}
type Row = Record<string, any>
type Session = {
  input: string
  history: Turn[]
  mode: Mode
  modelName: string
  draft?: Ticket
  pending?: Ticket
  receipt?: Row
  day?: Row
  referenceDay?: string
}
const empty: Session = { mode: 'daily', modelName: 'deepseek-flash', input: '', history: [] }
const modes: Record<Mode, string> = { 'read-only': '只读', daily: '日常记录', full: '完整管理' }
const edgeNames: Record<keyof Crop, string> = { top: '上方', bottom: '下方', left: '左侧', right: '右侧' }
const automatic = '已吃中粒熟米饭 150 克、两个大号水煮蛋'
const examples = ['今天还差多少蛋白质？', automatic, '这周的体重趋势怎么样？']
const keyFor = (id: string) => 'bodyledger.assistant.v1.' + id
const toolsCall = (mode: Mode, name: string, payload: Row) =>
  invoke<Row>('agent_call', { mode, name, payload })

function Details({ row }: { row: Row }) {
  return (
    <details className="ba-data">
      <summary>查看完整内容</summary>
      <pre>{JSON.stringify(row, null, 2)}</pre>
    </details>
  )
}
function Meal({ row, day }: { row: Row; day?: Row }) {
  return (
    <div className="ba-meal">
      {row.items.map((i: Row, n: number) => (
        <div className="ba-food" key={n}>
          <div>
            <b>{foodName(i.food)}</b>
            <span>
              {fmt(i.qty, 2)} {i.unit}
            </span>
          </div>
          <div>
            <NumSummary v={i} />
            <b>{fmt(i.kcal, 2)} kcal</b>
          </div>
          <small>
            {sourceName[i.source] || i.source}
            {i.minKcal != null && i.maxKcal != null && ' · ' + i.minKcal + '–' + i.maxKcal + ' kcal'}
            {i.source === 'estimate' && i.food.note ? ' · ' + i.food.note : ''}
          </small>
        </div>
      ))}
      <div className="ba-total">
        <b>
          {row.date} {row.time && row.time < '04:00' ? '次日 ' : ''}
          {row.time} · {fmt(row.kcal, 2)} kcal
        </b>
        <NumSummary v={row} />
      </div>
      {day?.left && (
        <p>
          当日剩余 {fmt(day.left.kcal, 2)} kcal · 蛋白质 {fmt(day.left.protein, 2)} g
        </p>
      )}
    </div>
  )
}
function Review({
  ticket,
  replace,
  allow,
  busy,
  submit,
  discard,
}: {
  ticket: Ticket
  replace: (value: Row) => void
  allow: boolean
  busy: boolean
  submit: () => void
  discard: () => void
}) {
  const original = ticket.payload.value
  const [edit, setEdit] = useState<Row>()
  const meal = ticket.preview.meal
  const fields: Record<string, string> =
    ticket.name === 'food_save'
      ? {
          name: '名称',
          brand: '品牌',
          barcode: '条码',
          package: '包装',
          basis: '基准份量',
          unit: '单位',
          kj: '能量 kJ',
          kcal: '热量 kcal',
          protein: '蛋白质 g',
          fat: '脂肪 g',
          carbs: '碳水 g',
          note: '来源说明',
        }
      : ticket.name === 'measure_save'
        ? {
            date: '日期',
            weight: '体重 kg',
            fatLow: '体脂下限 %',
            fatHigh: '体脂上限 %',
            method: '测量方式',
            note: '备注',
          }
        : ticket.name === 'daily_save'
          ? { date: '日期', steps: '步数', sleep: '睡眠 h', nap: '补觉 h', note: '备注' }
          : { date: '日期', time: '时间' }
  return (
    <section className="ba-card">
      <b>
        {ticket.title} · {ticket.duplicate ? '疑似重复' : '尚未保存'}
      </b>
      {edit ? (
        <form
          onSubmit={(e) => {
            e.preventDefault()
            replace(edit)
          }}
          className="ba-grid"
        >
          {Object.entries(fields).map(([key, label]) => (
            <Field
              key={key}
              label={label}
              type={
                key === 'date'
                  ? 'date'
                  : key === 'time'
                    ? 'time'
                    : ['method', 'brand', 'name', 'barcode', 'note', 'unit', 'package'].includes(key)
                      ? 'text'
                      : 'number'
              }
              value={edit[key]}
              onChange={(v) => setEdit({ ...edit, [key]: v === '' || v == null ? undefined : v })}
            />
          ))}
          {edit.items?.map((row: Row, index: number) => (
            <Field
              key={index}
              label={foodName(meal.items[index].food)}
              unit={row.unit}
              type="number"
              value={row.qty}
              min={0.01}
              onChange={(qty) =>
                setEdit({
                  ...edit,
                  items: edit.items.map((x: Row, i: number) => (i === index ? { ...x, qty } : x)),
                })
              }
            />
          ))}
          <button type="button" disabled={busy} className="btn" onClick={() => setEdit(undefined)}>
            取消修改
          </button>
          <button type="submit" disabled={busy} className="btn primary">
            重新核对
          </button>
        </form>
      ) : (
        <>
          {meal ? (
            <Meal row={meal} day={ticket.preview.after} />
          ) : original ? (
            <>
              <dl className="ba-facts">
                {Object.entries(fields)
                  .filter(([k]) => original[k] != null)
                  .map(([k, v]) => (
                    <div key={k}>
                      <dt>{v}</dt>
                      <dd>{String(original[k])}</dd>
                    </div>
                  ))}
              </dl>
              {original.kj != null && <small>有原标千焦时，按千焦换算热量。</small>}
              <Details row={original} />
            </>
          ) : ticket.name === 'backup_create' ? (
            <p>在本机保存完整账本和本机附件。</p>
          ) : (
            <>
              <p>请核对下方所有变更和受影响的记录。写入前会先备份。</p>
              <pre className="ba-review">
                {JSON.stringify(
                  ticket.payload.operations || ticket.payload.records || ticket.preview,
                  null,
                  2,
                )}
              </pre>
              <Details row={ticket.preview} />
            </>
          )}
          <div className="ba-actions">
            <button disabled={busy} className="text-btn" onClick={discard}>
              放弃
            </button>
            {original && allow && (
              <button disabled={busy} className="btn compact" onClick={() => setEdit(original)}>
                修改
              </button>
            )}
            {allow && (
              <button disabled={busy} className="btn primary" onClick={submit}>
                <Check />
                {ticket.duplicate
                  ? '确认又吃了一次'
                  : ticket.name === 'meal_save'
                    ? original?.id
                      ? '确认更正'
                      : '确认已吃'
                    : '确认' + ticket.title}
              </button>
            )}
          </div>
          {!allow && <small>当前权限仅支持查看此草稿。</small>}
        </>
      )}
    </section>
  )
}

export default function Assistant({ initial, sharedImages, date, close, refresh, notify }: Props) {
  const [settings, setSettings] = useState(initial === 'settings')
  const [ledgerId, setLedgerId] = useState('')
  const [session, setSession] = useState<Session>(empty)
  const ref = useRef<Session>(empty)
  const [error, setError] = useState('')
  const [key, setKey] = useState('')
  const [configured, setConfigured] = useState(false)
  const [images, setImages] = useState<string[]>([])
  const [purpose, setPurpose] = useState<Purpose>(
    initial === 'body' ? '身体变化' : initial === 'photos' && !sharedImages?.length ? '食品标签' : '餐盘',
  )
  const [crop, setCrop] = useState<{ index: number; edges: Crop }>()
  const [loading, setLoading] = useState(false)
  const [stage, setStage] = useState('')
  const [tokens, setTokens] = useState<number>()
  const [reminders, setReminders] = useState<Reminder[]>([])
  const [clearPrompt, setClearPrompt] = useState(false)
  const task = useRef<AbortController | null>(null)
  const feed = useRef<HTMLDivElement>(null)
  const started = useRef(false)
  const lastShare = useRef<string[] | undefined>(undefined)
  const busy = loading || !!stage
  const { mode, input, history, modelName, draft, pending, receipt, day } = session

  function update(delta: Partial<Session>) {
    if (!ledgerId) throw new Error('正在核对账本')
    const next = { ...ref.current, ...delta }
    // Do not attempt a ledger mutation if its replay ticket cannot be saved.
    localStorage.setItem(keyFor(ledgerId), JSON.stringify(next))
    ref.current = next
    setSession(next)
  }
  useEffect(() => {
    let live = true
    toolsCall('read-only', 'ledger_status', {})
      .then((s) => {
        if (!live) return
        if (!s.ledgerId) throw new Error('无法识别本机账本')
        const stored = JSON.parse(localStorage.getItem(keyFor(s.ledgerId)) || 'null')
        const value = stored && Object.hasOwn(modes, stored.mode) ? stored : empty
        ref.current = value
        setSession(value)
        setLedgerId(s.ledgerId)
        return invoke<boolean>('secret_has', { name: 'deepseek' }).then((ok) => {
          if (live) setConfigured(ok)
        })
      })
      .catch((e) => {
        if (live) setError(explain(e))
      })
    return () => {
      live = false
      task.current?.abort()
    }
  }, [])
  useEffect(() => {
    if (!sharedImages?.length || lastShare.current === sharedImages) return
    lastShare.current = sharedImages
    setSettings(false)
    setImages([])
    setPurpose(initial === 'body' ? '身体变化' : '餐盘')
    void addPhotos(sharedImages)
  }, [sharedImages, initial])
  useEffect(() => {
    if (started.current || !ledgerId) return
    started.current = true
    if (!sharedImages?.length && (initial === 'camera' || initial === 'photos'))
      void pick(initial === 'camera' ? 'camera' : 'album')
  }, [ledgerId, initial, sharedImages])
  useEffect(() => {
    const el = feed.current
    if (el) el.scrollTop = el.scrollHeight
  }, [history, settings, draft, images, pending, stage])

  async function addPhotos(urls: string[]) {
    if (!urls.length) return
    setLoading(true)
    try {
      const processed: string[] = []
      for (const url of urls.slice(0, 4)) processed.push(await preparePhoto(url))
      setCrop(undefined)
      if (urls.length + images.length > 4) setError('一次最多 4 张，请核对下方实际选中的图片')
      setImages((prev) => [...prev, ...processed].slice(0, 4))
    } catch (e) {
      setError(explain(e))
    } finally {
      setLoading(false)
    }
  }
  async function pick(source: 'album' | 'camera') {
    setLoading(true)
    setError('')
    try {
      await addPhotos(await pickImages(source))
    } catch (e) {
      setError(explain(e))
    } finally {
      setLoading(false)
    }
  }
  async function applyCrop() {
    if (!crop) return
    setLoading(true)
    try {
      const edited = await preparePhoto(images[crop.index], crop.edges)
      setImages((prev) => prev.map((url, i) => (i === crop.index ? edited : url)))
      setCrop(undefined)
    } catch (e) {
      setError(explain(e))
    } finally {
      setLoading(false)
    }
  }
  async function changeKey(remove = false) {
    if (!remove && !key.trim()) return
    setLoading(true)
    setError('')
    try {
      await invoke('secret_set', { name: 'deepseek', value: remove ? '' : key.trim() })
      setConfigured(!remove)
      setKey('')
      notify(remove ? '已移除本机密钥' : '已在本机保存密钥')
      if (!remove) setSettings(false)
    } catch (e) {
      setError(explain(e))
    } finally {
      setLoading(false)
    }
  }
  function leave() {
    if (ref.current.pending && task.current) return
    task.current?.abort()
    close()
  }
  async function perform(job: (client: Client) => Promise<Outcome>, userText?: string) {
    if (task.current || !ledgerId || loading) return
    const controller = new AbortController()
    task.current = controller
    setError('')
    setStage('正在核对账本')
    setTokens(undefined)
    const client: Client = {
      mode,
      ledgerId,
      modelName,
      signal: controller.signal,
      tools: () => invoke('agent_tools', { mode }),
      call: (name, payload) => toolsCall(mode, name, payload),
      model: (payload) =>
        new Promise((resolve, reject) => {
          const stop = () => reject(new Error('已停止后续请求。已发出的模型请求可能仍会计费。'))
          controller.signal.addEventListener('abort', stop, { once: true })
          invoke<Row>('assistant_model', { payload })
            .then(resolve, reject)
            .finally(() => controller.signal.removeEventListener('abort', stop))
        }),
      stage: setStage,
      checkpoint: (ticket) => update({ pending: ticket, draft: undefined }),
    }
    try {
      const out = await job(client)
      if (controller.signal.aborted && !out.receipt) return
      const next: Turn[] = [...history]
      if (userText) next.push({ role: 'user', content: userText })
      next.push({ role: 'assistant', content: out.message })
      setTokens(out.tokens)
      setReminders(out.reminders || [])
      update({
        history: next.slice(-12),
        input: userText ? '' : input,
        pending: undefined,
        draft: out.draft,
        receipt: out.receipt,
        day: out.day,
        referenceDay: date,
      })
      if (out.receipt) await refresh()
    } catch (e) {
      setError(explain(e))
      // A structured rejection guarantees the transaction was rolled back.
      // Keep a retry ticket only for uncertain delivery or transient failure.
      if (
        ref.current.pending &&
        /"code"\s*:\s*"(INVALID_INPUT|DUPLICATE|STALE_VERSION|NOT_FOUND|CONFLICT|PERMISSION_DENIED)"/.test(
          String(e),
        )
      ) {
        update({ pending: undefined, draft: /STALE_VERSION|DUPLICATE/.test(String(e)) ? undefined : draft })
      }
    } finally {
      task.current = null
      setStage('')
    }
  }
  function send() {
    if (!configured || busy || crop || pending || !ledgerId || (!input.trim() && !images.length)) return
    const text = input.trim()
    const approvedImages = images
    const title = (images.length ? '[' + purpose + ' · ' + images.length + ' 张] ' : '') + text
    // Clear the one-shot selection even on errors, cancellation or app restart.
    setImages([])
    void perform(
      (client) =>
        run(client, {
          date,
          text,
          history,
          prior: session.referenceDay === date ? draft?.payload.value || receipt : undefined,
          purpose,
          approvedImages,
        }),
      title,
    )
  }
  const settingsPane = (
    <div className="dialog-body ba-options">
      <label className="field">
        <span>助手权限</span>
        <select
          disabled={busy || !!pending}
          value={mode}
          onChange={(e) => {
            setReminders([])
            update({ mode: e.target.value as Mode, draft: undefined })
          }}
        >
          {Object.entries(modes).map(([k, v]) => (
            <option key={k} value={k}>
              {v}
            </option>
          ))}
        </select>
      </label>
      <p>
        {mode === 'read-only'
          ? '只能查账与试算。'
          : mode === 'daily'
            ? '可以新增和更正饮食、食品、测量及日常记录。'
            : '可管理档案、计划、提醒、删除、撤销、导入和本机备份。高影响操作先展示预览。'}
      </p>
      <Field label="DeepSeek 模型名" value={modelName} onChange={(modelName) => update({ modelName })} />
      <p>
        固定发送至 api.deepseek.com。默认 deepseek-flash，可同时识别文字和图片。单次任务最多 6
        次请求，每次最多生成 2048 个 token，服务可能按量收费。
      </p>
      <label className="field">
        <span>API 密钥 · {configured ? '已保存' : '未设置'}</span>
        <input
          autoComplete="off"
          type="password"
          placeholder={configured ? '输入新密钥可替换' : '粘贴 DeepSeek 密钥'}
          value={key}
          onChange={(e) => setKey(e.target.value)}
        />
      </label>
      <div className="ba-actions">
        {configured && (
          <button className="text-btn" disabled={busy} onClick={() => changeKey(true)}>
            移除密钥
          </button>
        )}
        <button className="btn primary" disabled={!key.trim() || busy} onClick={() => changeKey()}>
          保存密钥
        </button>
      </div>
      <p>
        密钥由本机保护。最近 12
        条对话、草稿和必要回执保存在本机，不同步到其他设备。发送时模型会收到本次输入、最近 6
        条对话和相关查询结果。照片需单独授权，服务商可能留存已发送的内容。
      </p>
      <button
        className="text-btn"
        disabled={busy || !!pending}
        onClick={() => {
          if (!clearPrompt) {
            setClearPrompt(true)
            return
          }
          update({
            ...empty,
            modelName,
            mode,
            draft: undefined,
            pending: undefined,
            receipt: undefined,
            day: undefined,
          })
          setImages([])
          setReminders([])
          setCrop(undefined)
          setClearPrompt(false)
        }}
      >
        {clearPrompt ? '再次点击清除对话与草稿' : '清除本机对话与草稿'}
      </button>
    </div>
  )

  return (
    <Dialog
      title={settings ? '助手设置' : '记账助手'}
      sub={date + ' · ' + modes[mode] + ' · DeepSeek'}
      close={leave}
    >
      <div className="ba-shell">
        <div className="ba-top">
          <small>{configured ? modelName : '未设置 API 密钥，手动记账仍可用'}</small>
          {!settings && mode === 'full' && !pending && !draft && (
            <button className="text-btn" disabled={busy} onClick={() => perform(remindersDue)}>
              待办提醒
            </button>
          )}
          <button
            className="text-btn"
            disabled={busy || !ledgerId}
            onClick={() => {
              setSettings(!settings)
              setKey('')
              setError('')
            }}
          >
            <Settings2 size={16} />
            {settings ? '返回对话' : '设置'}
          </button>
        </div>
        {settings ? (
          settingsPane
        ) : (
          <>
            <div ref={feed} className="ba-feed" aria-live="polite">
              {!history.length && !images.length && (
                <div className="ba-intro">
                  <b>想记点什么？</b>
                  <p>说清吃过的食物和份量，匹配明确会直接记账。仅发图、需要估算或疑似重复时，先给你核对。</p>
                  {examples.map((s) => (
                    <button
                      className="btn"
                      key={s}
                      disabled={!ledgerId || busy}
                      onClick={() => update({ input: s })}
                    >
                      {s}
                    </button>
                  ))}
                </div>
              )}
              {history.map((m, i) => (
                <p key={i} className={'ba-msg ba-' + m.role}>
                  {m.content}
                </p>
              ))}
              {mode === 'full' &&
                reminders.map((item) => (
                  <section className="ba-card" key={item.key}>
                    <b>
                      {item.title} · {item.scheduledAt.slice(11)}
                    </b>
                    <p>{item.question}</p>
                    <div className="ba-actions">
                      <button
                        className="btn"
                        disabled={busy}
                        onClick={() => perform((client) => replyReminder(client, item, 'skip'))}
                      >
                        跳过这次
                      </button>
                      <button
                        className="btn primary"
                        disabled={busy}
                        onClick={() => perform((client) => replyReminder(client, item, 'snooze'))}
                      >
                        15 分钟后提醒
                      </button>
                    </div>
                  </section>
                ))}
              {receipt && (
                <section className="ba-card">
                  {receipt.items ? <Meal row={receipt} day={day} /> : <Details row={receipt} />}
                  {receipt.id && mode === 'full' && !pending && (
                    <button
                      className="text-btn"
                      disabled={busy}
                      onClick={() =>
                        perform(async (client) => ({
                          draft: await undoPreview(client, receipt),
                          message: '请核对撤销范围。',
                        }))
                      }
                    >
                      <Undo2 />
                      撤销本次记录
                    </button>
                  )}
                  {receipt.id && mode !== 'full' && <small>可在操作历史撤销，或切换到完整管理后撤销。</small>}
                </section>
              )}
              {draft && !pending && (
                <Review
                  key={draft.payload.requestId || 'backup'}
                  ticket={draft}
                  allow={mode !== 'read-only' && mode === draft.mode}
                  busy={busy}
                  submit={() => perform((client) => commit(client, draft))}
                  discard={() => update({ draft: undefined })}
                  replace={(value) =>
                    perform(async (client) => ({
                      draft: await revise(client, draft, value),
                      message: '已更新草稿。',
                    }))
                  }
                />
              )}
              {pending && !busy && (
                <section className="ba-card">
                  <b>待核对回执 · {pending.title}</b>
                  <p>提交结果还未确认，请先核对账本。重试会沿用原请求编号。</p>
                  <Details row={pending.payload} />
                  <div className="ba-actions">
                    <button className="text-btn" onClick={() => update({ pending: undefined, input: '' })}>
                      已核对，结束任务
                    </button>
                    {pending.payload.requestId && (
                      <button className="btn" onClick={() => perform((client) => commit(client, pending))}>
                        按原请求重试
                      </button>
                    )}
                  </div>
                </section>
              )}
              {!!images.length && (
                <section className="ba-card">
                  <b>仅本次分析 · {images.length} 张</b>
                  <div className="ba-photos">
                    {images.map((url, i) => (
                      <div key={i}>
                        <img src={url} alt={'第 ' + (i + 1) + ' 张'} />
                        <button
                          className="icon-btn"
                          aria-label={'裁剪第 ' + (i + 1) + ' 张'}
                          disabled={busy}
                          onClick={() => setCrop({ index: i, edges: fullFrame })}
                        >
                          <CropIcon size={17} />
                        </button>
                        <button
                          className="icon-btn"
                          aria-label={'移除第 ' + (i + 1) + ' 张'}
                          disabled={busy}
                          onClick={() => {
                            setCrop(undefined)
                            setImages(images.filter((_, n) => n !== i))
                          }}
                        >
                          <X size={17} />
                        </button>
                      </div>
                    ))}
                  </div>
                  {crop && (
                    <div className="ba-editor">
                      <img
                        src={images[crop.index]}
                        alt="裁剪预览"
                        style={{
                          clipPath:
                            'inset(' +
                            [crop.edges.top, crop.edges.right, crop.edges.bottom, crop.edges.left]
                              .map((v) => v + '%')
                              .join(' ') +
                            ')',
                        }}
                      />
                      {(Object.keys(edgeNames) as (keyof Crop)[]).map((k) => (
                        <label key={k}>
                          {edgeNames[k]}
                          <input
                            type="range"
                            min="0"
                            max="85"
                            value={crop.edges[k]}
                            onChange={(e) =>
                              setCrop({ ...crop, edges: { ...crop.edges, [k]: Number(e.target.value) } })
                            }
                          />
                          {crop.edges[k]}%
                        </label>
                      ))}
                      <div className="ba-actions">
                        <button className="text-btn" onClick={() => setCrop(undefined)}>
                          取消
                        </button>
                        <button className="btn" disabled={busy} onClick={applyCrop}>
                          应用裁剪
                        </button>
                      </div>
                    </div>
                  )}
                  <label>
                    识别用途{' '}
                    <select
                      disabled={busy}
                      value={purpose}
                      onChange={(e) => setPurpose(e.target.value as Purpose)}
                    >
                      <option>餐盘</option>
                      <option>食品标签</option>
                      <option>身体变化</option>
                    </select>
                  </label>
                  <small>
                    可先裁掉人脸。仅本次把上方去除元数据的副本发送至
                    DeepSeek，服务商可能保留内容。原图不参与同步。
                  </small>
                  <button
                    className="text-btn"
                    disabled={busy}
                    onClick={() => {
                      setImages([])
                      setCrop(undefined)
                    }}
                  >
                    不发图，移除全部
                  </button>
                </section>
              )}
              {stage && <p className="ba-stage">{stage}…</p>}
              {tokens != null && tokens > 0 && <small>本次用量约 {tokens} token</small>}
            </div>
            <div className="ba-compose">
              <textarea
                disabled={busy || !ledgerId || !!pending}
                value={input}
                maxLength={4000}
                rows={2}
                aria-label="发给助手"
                placeholder={images.length ? '可补充吃了多少、剩下多少…' : '说说吃了什么，也可以用语音输入'}
                onChange={(e) => update({ input: e.target.value })}
                onKeyDown={(e) => {
                  if (!images.length && e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
                    e.preventDefault()
                    send()
                  }
                }}
              />
              <div className="ba-actions">
                <button
                  className="icon-btn"
                  aria-label="拍照"
                  disabled={busy || images.length >= 4}
                  onClick={() => pick('camera')}
                >
                  <Camera />
                </button>
                <button
                  className="icon-btn"
                  aria-label="选择相册图片"
                  disabled={busy || images.length >= 4}
                  onClick={() => pick('album')}
                >
                  <ImagePlus />
                </button>
                {stage ? (
                  <button className="btn" disabled={!!pending} onClick={() => task.current?.abort()}>
                    <Square size={15} />
                    停止
                  </button>
                ) : !configured ? (
                  <button
                    className="btn primary"
                    disabled={busy || !ledgerId}
                    onClick={() => setSettings(true)}
                  >
                    设置密钥
                  </button>
                ) : (
                  <button
                    className="btn primary"
                    disabled={!ledgerId || busy || !!pending || !!crop || (!images.length && !input.trim())}
                    onClick={send}
                  >
                    <Send />
                    {images.length ? '发给 DeepSeek 识别 ' + images.length + ' 张' : '发送'}
                  </button>
                )}
              </div>
              {!images.length && <small>DeepSeek 会收到消息、最近对话及相关查询结果。</small>}
            </div>
          </>
        )}
        {error && (
          <p className="ba-error" role="alert">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  )
}
