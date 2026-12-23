import {
  ArrowUpRight,
  Calculator,
  Check,
  ChevronDown,
  Copy,
  Dumbbell,
  Footprints,
  Leaf,
  Moon,
  Pencil,
  Plus,
  Scale,
  Trash2,
  Utensils,
} from 'lucide-react'
import { useState } from 'react'
import {
  bits,
  diaryDay,
  fmt,
  foodName,
  labels,
  mealLabel,
  mealTime,
  shift,
  sourceName,
  type Row,
  type PageProps,
} from '../api'
import type { MealDraft } from './MealEditor'
import { Dialog, NumSummary } from './Shared'
import { useDevice } from './Device'

type Props = PageProps & { summary: any; log: (d: MealDraft) => void; go: (s: string) => void; full: boolean }
const weekdays = '日一二三四五六'
function Progress({ v, max }: { v: number; max: number }) {
  return (
    <div className="progress">
      <div style={{ width: Math.min(100, Math.max(0, (v / max) * 100)) + '%' }} />
    </div>
  )
}
function Nutrition({ summary: s }: { summary: any }) {
  const { total, goal, left, logged } = s
  const range = ['', goal.pMin + '–' + goal.pMax + ' g', goal.fMin + '–' + goal.fMax + ' g', '灵活调整']
  const pct = Math.min(100, ((total.kcal ?? 0) / goal.kcal) * 100)
  return (
    <section className="panel nutrition">
      <div className="energy">
        <div className="energy-ring">
          <svg viewBox="0 0 176 176" aria-hidden="true">
            <circle cx="88" cy="88" r="77" fill="none" stroke="#e8efe4" strokeWidth="12" />
            {pct > 0 && (
              <circle
                cx="88"
                cy="88"
                r="77"
                pathLength="100"
                transform="rotate(-90 88 88)"
                strokeLinecap="round"
                fill="none"
                stroke={left.kcal < 0 ? '#e38b4d' : '#478d67'}
                strokeWidth="12"
                strokeDasharray={pct + ' 100'}
              />
            )}
          </svg>
          <div>
            <span>{left.kcal < 0 ? '超出热量' : '剩余热量'}</span>
            <strong>{left.kcal == null ? '—' : fmt(Math.abs(left.kcal), 0)}</strong>
            <small>kcal</small>
          </div>
        </div>
        <div className="energy-text">
          <span>{logged ? '已吃 ' + fmt(total.kcal, 0) : '未记餐'}</span> / {fmt(goal.kcal, 0)} kcal
        </div>
      </div>
      <div className="macros">
        {bits.slice(1).map((k, i) => (
          <div className={'macro nutrient-' + i} key={k}>
            <div>
              <b>{labels[i + 1]}</b>
              <span>
                <strong>{logged ? fmt(total[k]) : '—'}</strong> / {goal[k]} g
              </span>
            </div>
            <Progress v={total[k]} max={goal[k]} />
            <div>
              <small>{range[i + 1]}</small>
              <small>
                {left[k] == null
                  ? '待补齐'
                  : (left[k] < 0 ? '高于参考 ' : '距参考 ') + fmt(Math.abs(left[k])) + ' g'}
              </small>
            </div>
          </div>
        ))}
      </div>
    </section>
  )
}
function Week({ rows, summary: s, setDate }: Props) {
  const { week: w } = s
  const ratio = w.used / w.budget
  const { compact } = useDevice()
  const [expanded, toggle] = useState(false)
  return (
    <section className="week-panel">
      {compact && (
        <button className="week-toggle" onClick={() => toggle(!expanded)} aria-expanded={expanded}>
          <strong>本周预算</strong>
          <span>
            {w.left < 0 ? '超出' : '剩余'} {fmt(Math.abs(w.left), 0)} kcal
          </span>
          <ChevronDown size={17} />
        </button>
      )}
      {(!compact || expanded) && (
        <>
          <div className="between">
            <h2>本周预算</h2>
            <span>
              {w.start.slice(5).replace('-', '/')} – {w.end.slice(5).replace('-', '/')}
            </span>
          </div>
          <div className="week-lead">
            {w.left < 0 ? '超出' : '剩余'} <strong>{fmt(Math.abs(w.left), 0)}</strong> kcal
          </div>
          <Progress v={w.used} max={w.budget} />
          <div className="between week-total">
            <span>
              已记 {fmt(w.used, 0)} / {fmt(w.budget, 0)}
            </span>
            <span>{fmt(ratio * 100, 0)}%</span>
          </div>
          <div className="week-grid">
            {Array.from(weekdays).map((l, i) => {
              const date = shift(w.start, i),
                full = rows.some((r) => r.kind === 'daily' && r.date === date && r.complete),
                logged = rows.some((r) => r.kind === 'meal' && r.date === date)
              return (
                <button
                  key={l}
                  className={date === s.date ? 'today' : ''}
                  onClick={() => setDate(date)}
                  title={date + ' · ' + (logged ? (full ? '已记全' : '部分记账') : '未记账')}
                >
                  {l}
                  <span className={logged ? (full ? 'filled' : 'half') : ''}>
                    {full && logged ? <Check size={13} /> : Number(date.slice(-2))}
                  </span>
                </button>
              )
            })}
          </div>
          {w.unknown > 0 && <small>另有 {w.unknown} 餐能量待核对</small>}
        </>
      )}
    </section>
  )
}
function State({ rows, date, go, summary }: Props) {
  const d = rows.find((r) => r.kind === 'daily' && r.date === date)
  const measures = rows
    .filter((r) => r.kind === 'measure' && r.date <= date)
    .sort((a, b) => (b.date + (b.time || '')).localeCompare(a.date + (a.time || '')))
  const last = measures.find((r) => r.weight != null)
  const fat = measures.find((r) => r.bodyFat != null || r.fatLow != null)
  const sleep = d?.sleep != null || d?.nap != null ? fmt((d?.sleep || 0) + (d?.nap || 0)) + ' h' : '—'
  return (
    <section className="panel state">
      <div className="between">
        <h2>身体与日常</h2>
        <button className="text-btn" onClick={() => go('身体管理')}>
          记录 <ArrowUpRight />
        </button>
      </div>
      <div className="body-mini">
        <div>
          <Scale />
          <span>最近体重</span>
          <b>{last ? fmt(last.weight, 2) + ' kg' : '—'}</b>
        </div>
        {last && (
          <div title="仅使用连续七天符合条件的晨重">
            <Scale />
            <span>7 日晨重均值</span>
            <b>
              {summary.morningAverage != null
                ? fmt(summary.morningAverage, 2) + ' kg'
                : summary.morningDays + ' / 7 天'}
            </b>
          </div>
        )}
        <div>
          <Leaf />
          <span>最近体脂</span>
          <b>
            {fat
              ? fat.bodyFat != null
                ? fmt(fat.bodyFat) + '%'
                : fmt(fat.fatLow) + '–' + fmt(fat.fatHigh) + '%'
              : '—'}
          </b>
        </div>
        <div>
          <Footprints />
          <span>步数</span>
          <b>{d?.steps == null ? '—' : fmt(d.steps, 0)}</b>
        </div>
        <div>
          <Moon />
          <span>睡眠</span>
          <b>{sleep}</b>
        </div>
        <div>
          <Dumbbell />
          <span>力量训练</span>
          <b>{d?.training == null ? '未记录' : d.training ? '已完成' : '未进行'}</b>
        </div>
      </div>
    </section>
  )
}
type MealItem = {
  food: Row
  foodId: string
  qty: number
  unit: string
  convertedQty?: number
  kcal?: number
  minKcal?: number
  maxKcal?: number
  creatine?: number
  note?: string
}
// Use the saved serving, never today's food label, for historical weights.
function grams({ food, qty, unit, convertedQty }: MealItem) {
  if (unit === 'g') return qty
  if (food.unit === 'g' && convertedQty != null) return convertedQty
  const factor = unit === 'mL' ? food.density : food.grams
  return factor > 0 ? qty * factor : null
}
function FoodEntry({
  r,
  index,
  log,
  remove,
  save,
}: Pick<Props, 'log' | 'remove' | 'save'> & { r: Row; index: number }) {
  const items: MealItem[] = r.items
  const item = items[index]
  const weight = grams(item)
  const time = mealTime(r)
  const [confirming, setConfirming] = useState(false)
  function removeItem() {
    setConfirming(false)
    // The original indices identify the snapshots even when the same food occurs twice.
    const remaining = items
      .map(({ foodId, qty, unit }, index) => ({ foodId, qty, unit, index }))
      .filter((line) => line.index !== index)
    void save('meal', { id: r.id, rev: r.rev, date: r.date, note: r.note, items: remaining }).catch(() => {})
  }
  return (
    <details className="meal-detail">
      <summary>
        <span className="meal-time">
          {time ? <time dateTime={time}>{time}</time> : <small>时间未记</small>}
          {time && time < '04:00' && <small>次日</small>}
          {['agent', 'manager'].includes(r.origin) && <span className="agent-tag">Agent 代记</span>}
        </span>
        <span className="meal-brief">
          <span className="meal-food">
            <span>{foodName(item.food)}</span>
            <span className="meal-portion">
              {fmt(item.qty, 2)} {item.unit}
              {item.unit !== 'g' && weight != null && `（${fmt(weight, 2)} g）`}
            </span>
            <strong className="meal-energy">
              {fmt(item.kcal, 2)} <small>kcal</small>
            </strong>
          </span>
          <NumSummary v={item} />
        </span>
        <ChevronDown size={16} />
      </summary>
      <div className="meal-more">
        {r.name && <p>{r.name}</p>}
        <div className="meal-show">
          <small>
            {sourceName[item.food.source]}
            {item.minKcal != null ? ' · ' + item.minKcal + '–' + item.maxKcal + ' kcal' : ''}
            {item.creatine ? ' · 肌酸 ' + item.creatine + ' g' : ''}
          </small>
          {item.food.source === 'estimate' && item.food.note && <p>估算依据 · {item.food.note}</p>}
          {item.note && <p>{item.note}</p>}
        </div>
        {r.note && <p>{r.note}</p>}
        <div className="row-actions">
          <button className="text-btn" onClick={() => log({ copy: { ...r, items: [item] } })}>
            <Copy />
            复制
          </button>
          <button className="text-btn" onClick={() => log({ edit: r, focusIndex: index })}>
            <Pencil />
            编辑
          </button>
          <button
            className="text-btn danger"
            onClick={() => (items.length > 1 ? setConfirming(true) : remove(r).catch(() => {}))}
          >
            <Trash2 />
            删除
          </button>
        </div>
        {confirming && (
          <Dialog
            title="删除这条食物记录？"
            sub="只删除选中的食物，其他记录会保留。"
            close={() => setConfirming(false)}
          >
            <div className="dialog-body">
              {foodName(item.food)}　{fmt(item.qty, 2)} {item.unit}
            </div>
            <div className="dialog-actions">
              <button className="btn" onClick={() => setConfirming(false)}>
                取消
              </button>
              <button className="text-btn danger" onClick={removeItem}>
                确认删除
              </button>
            </div>
          </Dialog>
        )}
      </div>
    </details>
  )
}
// Put the hours after midnight at the end of their diary day, then undated entries.
function mealOrder(r: Row) {
  const time = mealTime(r)
  return !time ? '2' : (time < '04:00' ? '1' : '0') + time
}
function Journal(p: Props) {
  const { rows, date, save, summary: s, log } = p
  const daily = rows.find((r) => r.kind === 'daily' && r.date === date)
  const meals = rows
    .filter((r) => r.kind === 'meal' && r.date === date)
    .sort((a, b) => mealOrder(a).localeCompare(mealOrder(b)))
  const count = meals.reduce((sum, r) => sum + r.items.length, 0)
  const times = [...new Set(rows.filter((r) => r.kind === 'meal').map((r) => r.date as string))]
    .sort()
    .reverse()
  const [all, see] = useState(false)
  const { compact } = useDevice()
  const [limit, show] = useState(30)
  const entries = meals.flatMap((r) => r.items.map((_: MealItem, index: number) => ({ r, index })))
  const visible = compact ? entries.slice(0, limit) : entries
  return (
    <section className="panel journal">
      <div className="between">
        <h2>
          饮食明细 <small>{count ? count + ' 条' : ''}</small>
        </h2>
        <button className="text-btn" onClick={() => log({ trial: true })}>
          <Calculator />
          试算下一餐
        </button>
      </div>
      {p.full && (
        <div className="history-jump">
          <span>历史记录</span>
          <select
            value={times.includes(date) ? date : ''}
            onChange={(e) => {
              if (e.target.value) p.setDate(e.target.value)
            }}
          >
            <option value="">跳转到有记录的日期</option>
            {times.map((d) => (
              <option key={d}>{d}</option>
            ))}
          </select>
        </div>
      )}
      {!meals.length ? (
        <div className="first-meal">
          <img src="/breakfast.svg" alt="" />
          <div>
            <h3>{date === diaryDay() ? '今天吃了什么？' : '这天还没有记餐'}</h3>
            <p>从一顿饭开始，记下每一口。</p>
            <button className="btn primary compact" onClick={() => log({})}>
              <Plus />
              添加食物
            </button>
          </div>
        </div>
      ) : (
        <>
          {visible.map(({ r, index }: { r: Row; index: number }) => (
            <FoodEntry
              r={r}
              index={index}
              key={r.id + ':' + r.rev + ':' + index}
              log={log}
              remove={p.remove}
              save={save}
            />
          ))}
          {visible.length < count && (
            <button className="text-btn" onClick={() => show(limit + 30)}>
              继续查看 · 还有 {count - visible.length} 条
            </button>
          )}
          <div className="between meal-complete">
            <button className="text-btn" onClick={() => log({})}>
              <Plus />
              再记一条
            </button>
            <label className="checkline">
              <input
                type="checkbox"
                checked={!!daily?.complete}
                onChange={(e) =>
                  save('daily', { ...daily, date, complete: e.target.checked }).catch(() => {})
                }
              />
              全天已记全
            </label>
          </div>
        </>
      )}
      {p.full && meals.length > 0 && (
        <div className="journal-tip">
          <Utensils size={16} />
          {s.advice}
        </div>
      )}
      {times.length > 0 && (
        <>
          <button className="text-btn history-copy" aria-expanded={all} onClick={() => see(!all)}>
            <Copy />
            沿用之前的一餐
            <ChevronDown />
          </button>
          {all && (
            <div>
              {rows
                .filter((r) => r.kind === 'meal')
                .reverse()
                .sort((a, b) => b.date.localeCompare(a.date))
                .slice(0, 30)
                .map((r) => (
                  <button
                    key={r.id}
                    className="copy-recent"
                    onClick={() => log({ copy: r, destination: date })}
                  >
                    <span>
                      {r.date} · {mealLabel(r)}
                    </span>
                    <small>
                      {r.items.map((x: any) => foodName(x.food) + ' ' + x.qty + x.unit).join('、')}
                    </small>
                    <Plus size={16} />
                  </button>
                ))}
            </div>
          )}
        </>
      )}
    </section>
  )
}
export default function Home(p: Props) {
  return (
    <div className="home">
      <Nutrition summary={p.summary} />
      <Week {...p} />
      <Journal key={p.date} {...p} />
      <div className="home-aside">
        <State {...p} />
        {p.summary.logged && !p.summary.complete && !p.full && (
          <div className="home-tip">
            <Leaf size={18} />
            {p.summary.advice}
          </div>
        )}
      </div>
    </div>
  )
}
