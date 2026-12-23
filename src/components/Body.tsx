import { useEffect, useState } from 'react'
import type { FormEvent, ReactNode } from 'react'
import {
  Activity,
  Camera,
  Check,
  ChevronRight,
  Clock3,
  Footprints,
  ImagePlus,
  Moon,
  Pencil,
  Ruler,
  Scale,
  Trash2,
  X,
} from 'lucide-react'
import { api, type PageProps, type Row } from '../api'
import { LocalPhotoPicker, useDevice } from './Device'
import './body.css'

type Draft = Partial<Row>
const poses = ['正面', '侧面', '背面', '其他']
const fatMethods = ['照片 AI 估算', '体脂秤', 'InBody', 'DEXA', '围度估算', '其他']
const girths = [
  ['chest', '胸围'],
  ['arm', '臂围'],
  ['thigh', '大腿围'],
  ['hip', '臀围'],
]
const digits = (n: number) => Number(n.toFixed(2))
const byTime = (a: Row, b: Row) => (a.time || '').localeCompare(b.time || '')
const dateDesc = (a: Row, b: Row) => b.date.localeCompare(a.date)

function useDraft(initial: Draft) {
  const [data, setData] = useState(initial)
  const patch = (fields: Draft) => setData((current) => ({ ...current, ...fields }))
  const num = (
    key: string,
    label: string,
    unit: string,
    max: number,
    min = 0,
    step: number | 'any' = 'any',
  ) => (
    <label className="bl-field" key={key}>
      {label}
      <span className="bl-with-unit">
        <input
          name={key}
          type="number"
          inputMode={step === 1 ? 'numeric' : 'decimal'}
          min={min}
          max={max}
          step={step}
          placeholder="—"
          value={data[key] ?? ''}
          onChange={(e) => patch({ [key]: e.target.value === '' ? null : e.target.valueAsNumber })}
        />
        <span>{unit}</span>
      </span>
    </label>
  )
  const note = (hint: string) => (
    <label className="bl-field">
      备注
      <textarea
        rows={2}
        placeholder={hint}
        value={data.note ?? ''}
        onChange={(e) => patch({ note: e.target.value })}
      />
    </label>
  )
  return { data, setData, patch, num, note }
}

function Submit({ busy, children }: { busy: boolean; children: ReactNode }) {
  return (
    <button className="btn primary" disabled={busy} type="submit">
      <Check size={16} />
      {busy ? '保存中…' : children}
    </button>
  )
}

function MeasureForm({
  date,
  current,
  hasMorning,
  previousWeight,
  morningDays,
  save,
  notify,
  reset,
}: Pick<PageProps, 'date' | 'save' | 'notify'> & {
  current?: Row
  hasMorning: boolean
  previousWeight?: Row
  morningDays?: number
  reset: () => void
}) {
  const { data, patch, num, note } = useDraft(current ?? { date, morning: !hasMorning, include: !hasMorning })
  const { compact } = useDevice()
  const delta =
    previousWeight && data.weight != null ? digits(data.weight - previousWeight.weight) : undefined
  const [busy, setBusy] = useState(false)
  const [clothesMin, setMin] = useState<number | null>(
    data.weight != null && data.high != null ? digits(data.weight - data.high) : null,
  )
  const [clothesMax, setMax] = useState<number | null>(
    data.weight != null && data.low != null ? digits(data.weight - data.low) : null,
  )
  const hasCorrection = clothesMin != null || clothesMax != null
  const min = clothesMin ?? clothesMax ?? 0
  const max = clothesMax ?? clothesMin ?? 0
  const low = hasCorrection && data.weight != null ? digits(data.weight - max) : null
  const high = hasCorrection && data.weight != null ? digits(data.weight - min) : null
  const hasFat = data.bodyFat != null || data.fatLow != null || data.fatHigh != null
  const toggleMorning = (morning: boolean) =>
    patch({ morning, include: morning && !hasMorning && !hasCorrection })
  async function submit(event: FormEvent) {
    event.preventDefault()
    if (busy) return
    if (!hasFat && !['waist', 'weight', ...girths.map(([key]) => key)].some((key) => data[key] != null))
      return notify('至少填一项测量数据')
    if (hasCorrection && (low == null || low <= 0 || min > max))
      return notify('请核对原始体重和额外重量的上下限')
    if (
      (data.fatLow == null) !== (data.fatHigh == null) ||
      (data.fatLow != null && data.fatLow > data.fatHigh)
    )
      return notify('请填写完整且有效的体脂估算区间')
    if (
      data.bodyFat != null &&
      data.fatLow != null &&
      (data.bodyFat < data.fatLow || data.bodyFat > data.fatHigh)
    )
      return notify('体脂率应在估算区间内')
    setBusy(true)
    try {
      await save('measure', {
        ...data,
        date,
        low,
        high,
        method: hasFat ? data.method || fatMethods[0] : null,
        include: !!(data.morning && data.include && data.weight != null),
      })
      reset()
    } catch {
      /* The app displays the error and keeps this draft. */
    } finally {
      setBusy(false)
    }
  }
  const clothesInput = (name: string, value: number | null, setter: (n: number | null) => void) => (
    <label className="bl-field">
      {name}
      <span className="bl-with-unit">
        <input
          type="number"
          inputMode="decimal"
          min={0}
          step="any"
          placeholder="—"
          value={value ?? ''}
          onChange={(e) => {
            setter(e.target.value === '' ? null : e.target.valueAsNumber)
            if (e.target.value !== '') patch({ include: false })
          }}
        />
        <span>kg</span>
      </span>
    </label>
  )
  return (
    <form className="panel bl-sheet bl-stack" onSubmit={submit}>
      <div className="bl-head">
        <h3>
          <Scale />
          {current ? '编辑测量' : '新增测量'}
        </h3>
        <label className="bl-time">
          时间
          <input
            type="time"
            value={data.time || ''}
            onChange={(e) => patch({ time: e.target.value || null })}
          />
        </label>
      </div>
      <div className="bl-morning">
        <div className="bl-switch">
          <button type="button" aria-pressed={!!data.morning} onClick={() => toggleMorning(true)}>
            晨起
          </button>
          <button type="button" aria-pressed={!data.morning} onClick={() => toggleMorning(false)}>
            其他时段
          </button>
        </div>
        {data.morning && (
          <label className="bl-check">
            <input
              type="checkbox"
              checked={!!data.include}
              disabled={hasMorning && !data.include}
              onChange={(e) => patch({ include: e.target.checked })}
            />
            {hasMorning && !data.include ? '当日已有有效晨重' : '原重计入晨重均值'}
          </label>
        )}
      </div>
      {compact && hasMorning && !current && (
        <p className="bl-help">当天已有有效晨重。更正时请编辑下方记录，新增体重默认不计入晨重均值。</p>
      )}
      <div className="bl-fields bl-three">
        {num('weight', '原始体重', 'kg', 500, 0.01)}
        {compact && (
          <div className="weight-hint">
            {previousWeight && (
              <span>
                上次 {previousWeight.weight} kg
                {delta != null && (
                  <b>
                    {' '}
                    · {delta > 0 ? '+' : ''}
                    {delta} kg
                  </b>
                )}
              </span>
            )}
            {morningDays != null && <span>近 7 天有效晨重 {morningDays} 天</span>}
          </div>
        )}
        {num('waist', '腰围', 'cm', 350, 0.01)}
        {num('bodyFat', '体脂率', '%', 100)}
      </div>
      <details className="bl-fold" open={current?.low != null || undefined}>
        <summary>
          <ChevronRight />
          衣物与随身物品修正
        </summary>
        <div className="bl-fields">
          {clothesInput('额外重量下限', clothesMin, setMin)}
          {clothesInput('额外重量上限', clothesMax, setMax)}
        </div>
        <p>
          {low != null && high != null && min <= max && low > 0
            ? '修正后约 ' + low + (high === low ? '' : ' – ' + high) + ' kg，修正值仅作参考。'
            : '只填一项代表固定重量。填写后默认将本次原重排除出均值。'}
        </p>
      </details>
      <div className="bl-fields bl-fat">
        <label className="bl-field">
          体脂来源
          <select value={data.method || fatMethods[0]} onChange={(e) => patch({ method: e.target.value })}>
            {[...new Set([...fatMethods, data.method].filter(Boolean))].map((s) => (
              <option key={s}>{s}</option>
            ))}
          </select>
        </label>
        {num('fatLow', '估算下限', '%', 100)}
        {num('fatHigh', '估算上限', '%', 100)}
      </div>
      <p className="bl-help">照片估算可只填区间。手动录入外部分析结果，软件不会上传照片。</p>
      <details className="bl-fold" open={girths.some(([key]) => current?.[key] != null) || undefined}>
        <summary>
          <ChevronRight />
          更多身体围度
        </summary>
        <div className="bl-fields">{girths.map(([key, label]) => num(key, label, 'cm', 350, 0.01))}</div>
      </details>
      {note('称重条件、测量位置或其他情况')}
      <div className="bl-actions">
        {current && (
          <button className="btn" type="button" disabled={busy} onClick={reset}>
            取消编辑
          </button>
        )}
        <Submit busy={busy}>{current ? '保存修改' : '保存测量'}</Submit>
      </div>
    </form>
  )
}

function Measurements({
  date,
  rows,
  save,
  remove,
  setDate,
  notify,
  morningDays,
}: PageProps & { morningDays?: number }) {
  const { compact } = useDevice()
  const [current, edit] = useState<Row>()
  const [version, setVersion] = useState(0)
  const reset = () => {
    edit(undefined)
    setVersion((v) => v + 1)
  }
  const measures = rows.filter((r) => r.kind === 'measure')
  const today = measures.filter((r) => r.date === date).sort(byTime)
  const past = [
    ...new Set(
      measures
        .filter((r) => r.date < date)
        .sort(dateDesc)
        .map((r) => r.date),
    ),
  ].slice(0, 3)
  const hasMorning = today.some((r) => r.id !== current?.id && r.morning && r.include && r.weight != null)
  const previousWeight = compact
    ? measures
        .filter(
          (r) =>
            r.weight != null && (r.date < date || (r.date === date && (!current || byTime(r, current) < 0))),
        )
        .sort((a, b) => dateDesc(a, b) || byTime(b, a))[0]
    : undefined
  async function destroy(row: Row) {
    try {
      await remove(row)
      if (row.id === current?.id) reset()
    } catch {
      /* Cancelled or reported by parent. */
    }
  }
  return (
    <div className="bl-split">
      <MeasureForm
        key={(current?.id ?? 'new') + version}
        {...{ date, current, hasMorning, previousWeight, morningDays, save, notify, reset }}
      />
      <aside className="panel bl-sheet bl-journal">
        <div className="bl-head">
          <h3>
            <Clock3 />
            当天测量
          </h3>
          <span>{today.length} 次</span>
        </div>
        {!today.length && (
          <div className="bl-empty">
            <Ruler />
            <strong>这天还没有测量</strong>
            <span>每次测量会单独保留</span>
          </div>
        )}
        {today.map((r) => (
          <article key={r.id} className={current?.id === r.id ? 'bl-editing' : ''}>
            <div className="bl-head">
              <span>{[r.time, r.morning && '晨起'].filter(Boolean).join(' · ') || '其他时段'}</span>
              <div>
                <button
                  className="bl-icon"
                  title="编辑测量"
                  aria-label="编辑测量"
                  onClick={() => {
                    edit(r)
                    if (compact) document.querySelector('.bl-split')?.scrollIntoView()
                  }}
                >
                  <Pencil />
                </button>
                <button
                  className="bl-icon bl-delete"
                  title="删除测量"
                  aria-label="删除测量"
                  onClick={() => destroy(r)}
                >
                  <Trash2 />
                </button>
              </div>
            </div>
            {r.weight != null && (
              <div className="bl-reading">
                <b>{r.weight}</b> kg <small>{r.morning && r.include ? '计入均值' : '不计均值'}</small>
              </div>
            )}
            {r.low != null && r.high != null && (
              <p>
                修正约 {r.low}
                {r.high !== r.low ? ' – ' + r.high : ''} kg
              </p>
            )}
            {(r.bodyFat != null || r.fatLow != null) && (
              <p>
                体脂 {r.bodyFat != null && r.bodyFat + '% '}
                {r.fatLow != null && r.fatLow + '–' + r.fatHigh + '%'}
                {r.method && ' · ' + r.method}
              </p>
            )}
            <p>
              {[['waist', '腰围'], ...girths]
                .filter(([key]) => r[key] != null)
                .map(([key, label]) => label + ' ' + r[key] + ' cm')
                .join(' · ')}
            </p>
            {r.note && <p className="bl-note">{r.note}</p>}
          </article>
        ))}
        {!!past.length && (
          <div className="bl-past">
            <p>上次测量</p>
            {past.map((day) => (
              <button key={day} onClick={() => setDate(day)}>
                {day}
                <ChevronRight size={14} />
              </button>
            ))}
          </div>
        )}
      </aside>
    </div>
  )
}

function ActivityForm({ rows, date, save, notify }: PageProps) {
  const today = rows.find((r) => r.kind === 'daily' && r.date === date)
  const { data, setData, patch, num, note } = useDraft(today ?? { date })
  const [busy, setBusy] = useState(false)
  const stale = today?.rev !== data.rev
  const choose = (key: string, label: string) => (
    <div className="bl-status">
      <strong>{label}</strong>
      <div className="bl-switch" role="group" aria-label={label}>
        {([null, true, false] as const).map((value) => (
          <button
            type="button"
            key={String(value)}
            aria-pressed={(data[key] ?? null) === value}
            onClick={() => patch({ [key]: value })}
          >
            {value == null ? '未记录' : value ? '已完成' : '未进行'}
          </button>
        ))}
      </div>
    </div>
  )
  async function submit(event: FormEvent) {
    event.preventDefault()
    if (busy) return
    if (stale) return notify('当天记录已在其他位置修改，请重新打开页面后核对')
    const next: Draft = { ...data, date }
    if (data.training !== true) next.trainingMinutes = null
    if (data.cardio !== true)
      Object.assign(next, { cardioName: null, cardioMinutes: null, resistance: null, cardioHr: null })
    if ((data.nap ?? 0) + (data.sleep ?? 0) > 24) return notify('请核对夜间睡眠与午睡的总时长')
    setBusy(true)
    try {
      setData(await save('daily', next))
    } catch {
      /* Draft kept on error. */
    } finally {
      setBusy(false)
    }
  }
  return (
    <form className="panel bl-sheet bl-stack" onSubmit={submit}>
      <div className="bl-activity">
        <div className="bl-stack">
          <h3>
            <Moon />
            睡眠与恢复
          </h3>
          <div className="bl-fields">
            {num('sleep', '夜间睡眠', '小时', 24)}
            {num('nap', '午睡', '小时', 24)}
          </div>
          <p className="bl-help">夜间睡眠归在醒来的日期，午睡单独记录。</p>
          <div className="bl-ratings">
            {[
              ['fatigue', '疲劳感'],
              ['hunger', '饥饿感'],
              ['recovery', '恢复程度'],
            ].map(([key, label]) => (
              <div className="bl-rating" role="group" aria-label={label} key={key}>
                <span>{label}</span>
                {[1, 2, 3, 4, 5].map((n) => (
                  <button
                    key={n}
                    type="button"
                    aria-pressed={data[key] === n}
                    aria-label={label + ' ' + n + ' 分'}
                    onClick={() => patch({ [key]: data[key] === n ? null : n })}
                  >
                    {n}
                  </button>
                ))}
              </div>
            ))}
            <p className="bl-help">1 代表程度低，5 代表程度高。再次点击可取消。</p>
          </div>
        </div>
        <div className="bl-stack">
          <h3>
            <Footprints />
            活动与训练
          </h3>
          <div className="bl-fields">
            {num('steps', '手机步数', '步', 500000, 0, 1)}
            {num('restHr', '静息心率', '次/分', 300, 1, 1)}
          </div>
          {choose('training', '力量训练')}
          {data.training === true && num('trainingMinutes', '训练时长', '分钟', 1440)}
          {choose('cardio', '有氧训练')}
          {data.cardio === true && (
            <div className="bl-fields">
              <label className="bl-field">
                运动项目
                <input
                  placeholder="如椭圆机"
                  value={data.cardioName ?? ''}
                  onChange={(e) => patch({ cardioName: e.target.value })}
                />
              </label>
              {num('cardioMinutes', '有氧时长', '分钟', 1440)}
              {num('resistance', '阻力', '档', 1000)}
              {num('cardioHr', '运动心率', '次/分', 300, 1, 1)}
            </div>
          )}
          <p className="bl-help">运动消耗已包含在目标内，不额外增加饮食额度。</p>
        </div>
      </div>
      {note('身体感受、当天异常或其他想记下来的事')}
      <div className="bl-actions">
        {stale && !busy ? (
          <>
            <span role="alert">其他位置刚更新了当天记录，请重新载入后再填写。</span>
            <button type="button" className="btn" onClick={() => setData(today ?? { date })}>
              舍弃草稿并载入
            </button>
          </>
        ) : (
          <Submit busy={busy}>保存日常</Submit>
        )}
      </div>
    </form>
  )
}

// Re-encoding locally removes EXIF (including coordinates) before persistence.
async function localPhoto(file: File): Promise<string> {
  if (!/^image\/(jpeg|png|webp)$/.test(file.type)) throw new Error('请选择 JPEG、PNG 或 WebP 照片')
  if (file.size > 30 * 1024 * 1024) throw new Error('请先将照片缩小到 30 MB 以内')
  const source = await createImageBitmap(file).catch(() => {
    throw new Error('无法读取照片，请更换文件')
  })
  try {
    const canvas = document.createElement('canvas')
    const ctx = canvas.getContext('2d')
    if (!ctx) throw new Error('无法处理照片')
    for (const limit of [1920, 1440, 1080, 800]) {
      const ratio = Math.min(1, limit / Math.max(source.width, source.height))
      canvas.width = Math.round(source.width * ratio)
      canvas.height = Math.round(source.height * ratio)
      ctx.fillStyle = '#fff'
      ctx.fillRect(0, 0, canvas.width, canvas.height)
      ctx.drawImage(source, 0, 0, canvas.width, canvas.height)
      const image = canvas.toDataURL('image/jpeg', 0.88)
      if (image.length < 2_000_000 && image.startsWith('data:image/jpeg;base64,')) return image
    }
    throw new Error('照片过大，请更换文件')
  } finally {
    source.close()
  }
}

function PhotoSlot({
  record,
  options,
  choose,
  remove,
}: {
  record: Row
  options: Row[]
  choose: (id: string) => void
  remove: PageProps['remove']
}) {
  const [image, setImage] = useState('')
  const { android, ask } = useDevice()
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    let cancelled = false
    api('photo.get', { id: record.id })
      .then((data: string) => {
        if (!cancelled) setImage(data)
      })
      .catch(() => {
        if (!cancelled) setFailed(true)
      })
    return () => {
      cancelled = true
    }
  }, [record.id])
  return (
    <div className="bl-stack">
      <div className="bl-head">
        <select value={record.id} onChange={(e) => choose(e.target.value)} aria-label="选择对比照片">
          {options.map((o, i) => (
            <option key={o.id} value={o.id}>
              {o.date} · {o.pose}
              {o.note ? ' · ' + o.note : ' · #' + (options.length - i)}
            </option>
          ))}
        </select>
        <button
          className="bl-icon bl-delete"
          title="删除照片"
          aria-label="删除照片"
          onClick={() => remove(record).catch(() => {})}
        >
          <Trash2 />
        </button>
      </div>
      <div className="bl-frame">
        {image ? (
          <img src={image} alt={record.date + ' ' + record.pose} />
        ) : (
          <span>{failed ? '照片读取失败' : '读取中…'}</span>
        )}
      </div>
      {record.note && <p className="bl-note">{record.note}</p>}
      {android && image && (
        <button className="btn" onClick={() => ask('body', [image], record.date)}>
          用助手分析这张照片
        </button>
      )}
    </div>
  )
}

function Photos({ date, rows, save, remove, notify }: PageProps) {
  const { android, ask } = useDevice()
  const [upload, setUpload] = useState('')
  const [pose, setPose] = useState(poses[0])
  const [note, setNote] = useState('')
  const [busy, setBusy] = useState(false)
  const [left, setLeft] = useState('')
  const [right, setRight] = useState('')
  const [filter, setFilter] = useState('')
  const photos = rows.filter((r) => r.kind === 'photo' && (!filter || r.pose === filter)).sort(dateDesc)
  const before = photos.find((r) => r.id === left) ?? photos.at(-1)
  const after =
    photos.find((r) => r.id === right && r.id !== before?.id) ?? photos.find((r) => r.id !== before?.id)
  async function read(file: File) {
    setBusy(true)
    try {
      setUpload(await localPhoto(file))
    } catch (e) {
      notify(String(e instanceof Error ? e.message : e))
    } finally {
      setBusy(false)
    }
  }
  async function persist(event: FormEvent) {
    event.preventDefault()
    if (!upload || busy) return
    setBusy(true)
    try {
      const row = await save('photo', { date, pose, note, image: upload })
      setRight(row.id)
      setLeft(photos.find((p) => p.pose === pose)?.id ?? '')
      setFilter(pose)
      setUpload('')
      setNote('')
    } catch {
      /* Keep photo for retry. */
    } finally {
      setBusy(false)
    }
  }
  return (
    <section className="panel bl-sheet bl-stack">
      <div className="bl-head">
        <h3>
          <Camera />
          身体照片
        </h3>
        {!upload &&
          (android ? (
            <LocalPhotoPicker select={setUpload} error={notify} />
          ) : (
            <label className="btn primary bl-picker">
              <ImagePlus size={17} />
              {busy ? '处理中…' : '添加照片'}
              <input
                type="file"
                disabled={busy}
                accept="image/jpeg,image/png,image/webp"
                onChange={(e) => {
                  const file = e.target.files?.[0]
                  e.target.value = ''
                  if (file) void read(file)
                }}
              />
            </label>
          ))}
      </div>
      <p className="bl-help">照片在本机压缩保存。可选两个日期对照，尽量保持相同光线、距离和姿势。</p>
      {upload ? (
        <form className="bl-upload" onSubmit={persist}>
          <div className="bl-frame">
            <img src={upload} alt="待保存照片" />
          </div>
          <div className="bl-stack">
            <strong>{date}</strong>
            <label className="bl-field">
              角度
              <select value={pose} onChange={(e) => setPose(e.target.value)}>
                {poses.map((p) => (
                  <option key={p}>{p}</option>
                ))}
              </select>
            </label>
            <label className="bl-field">
              备注
              <textarea
                rows={3}
                value={note}
                placeholder="如早起自然站立"
                onChange={(e) => setNote(e.target.value)}
              />
            </label>
            <div className="bl-actions">
              {android && (
                <button
                  className="btn"
                  type="button"
                  onClick={() => ask('body', [upload], date)}
                  disabled={busy}
                >
                  用助手分析
                </button>
              )}
              <button
                className="btn"
                type="button"
                onClick={() => {
                  setUpload('')
                  setNote('')
                }}
                disabled={busy}
              >
                <X size={15} />
                取消
              </button>
              <Submit busy={busy}>保存照片</Submit>
            </div>
          </div>
        </form>
      ) : (
        <>
          <div className="bl-switch bl-poses">
            {['', ...poses].map((p) => (
              <button
                key={p}
                aria-pressed={filter === p}
                onClick={() => {
                  setLeft('')
                  setRight('')
                  setFilter(p)
                }}
              >
                {p || '全部'}
              </button>
            ))}
          </div>
          {before ? (
            <div className="bl-compare">
              <PhotoSlot
                key={'a-' + before.id}
                record={before}
                options={photos}
                choose={(id) => {
                  if (id === after?.id) setRight(before.id)
                  setLeft(id)
                }}
                remove={remove}
              />
              {after ? (
                <PhotoSlot
                  key={'b-' + after.id}
                  record={after}
                  options={photos}
                  choose={(id) => {
                    if (id === before.id) setLeft(after.id)
                    setRight(id)
                  }}
                  remove={remove}
                />
              ) : (
                <div className="bl-empty">
                  <ImagePlus />
                  <span>再添加一张照片，即可前后对照</span>
                </div>
              )}
            </div>
          ) : (
            <div className="bl-empty">
              <Camera />
              <strong>还没有{filter}照片</strong>
              <span>选择顶部日期，添加当天的照片</span>
            </div>
          )}
        </>
      )}
    </section>
  )
}

export default function Body(props: PageProps & { initialTab?: number; morningDays?: number }) {
  const [tab, select] = useState(props.initialTab ?? 0)
  useEffect(() => select(props.initialTab ?? 0), [props.initialTab])
  return (
    <section className="bl-body">
      <nav className="bl-nav" aria-label="身体管理">
        {(
          [
            [Scale, '身体测量'],
            [Activity, '活动与恢复'],
            [Camera, '照片对比'],
          ] as const
        ).map(([Icon, text], index) => (
          <button key={index} aria-pressed={tab === index} onClick={() => select(index)}>
            <Icon size={17} />
            {String(text)}
          </button>
        ))}
      </nav>
      {tab === 0 && <Measurements key={props.date} {...props} />}
      {tab === 1 && <ActivityForm key={props.date} {...props} />}
      {tab === 2 && <Photos key={props.date} {...props} />}
    </section>
  )
}
