import { useEffect, useMemo, useState } from 'react'
import { Plus, X, Utensils, ArrowRight, Check, Info } from 'lucide-react'
import { Dialog, Field, Filter } from './Shared'
import { useDevice } from './Device'
import { FoodEditor } from './Foods'
import {
  api,
  fmt,
  foodName,
  bits,
  labels,
  localTime,
  mealTime,
  sourceName,
  day,
  diaryDay,
  useFoodSearch,
  type Row,
  type PageProps,
} from '../api'
export type MealDraft = {
  edit?: Row
  focusIndex?: number
  copy?: Row
  food?: Row
  trial?: boolean
  destination?: string
}
type Item = { food: Row; qty: number | null; unit: string; index?: number; note?: string }
function line(f: Row): Item {
  return { food: f, qty: f.basis, unit: f.unit }
}
function units(f: Row, u: string) {
  const result = new Set<string>([u, f.unit])
  if (f.density && ['g', 'mL'].includes(f.unit)) {
    result.add('g')
    result.add('mL')
  }
  if (f.grams && f.unit !== 'mL') result.add(f.unit === 'g' ? '份' : 'g')
  if (f.grams && f.unit === 'g' && f.source === 'usda' && f.code === '173424') result.add('个')
  return [...result]
}
function toItem(i: any, n: number, opts: MealDraft, rows: Row[]): Item {
  const food = opts.edit ? { ...i.food, id: i.foodId } : (rows.find((r) => r.id === i.foodId) ?? i.food)
  return { food, qty: i.qty, unit: i.unit, index: opts.edit ? n : undefined, note: i.note }
}
export default function MealEditor({
  draft,
  date,
  rows,
  save,
  setDate,
  close,
}: PageProps & { draft: MealDraft; close: () => void }) {
  const base = draft.edit ?? draft.copy
  const { compact } = useDevice()
  const [choosing, setChoosing] = useState(!base && !draft.food)
  const [when, pick] = useState(draft.destination ?? (draft.copy ? diaryDay() : date))
  const [accepted, accept] = useState<string>()
  const [time, setTime] = useState<string>()
  const [clock, setClock] = useState(() => localTime())
  const displayedTime = time ?? (draft.edit ? mealTime(draft.edit) : clock)
  useEffect(() => {
    if (draft.edit || time !== undefined) return
    const timer = setInterval(() => setClock(localTime()), 1000)
    return () => clearInterval(timer)
  }, [draft.edit, time])
  const [note, setNote] = useState(base?.note || '')
  const [tab, setTab] = useState('全部'),
    [q, search] = useState('')
  const [items, select] = useState<Item[]>(() =>
    base
      ? base.items.map((i: any, n: number) => toItem(i, n, draft, rows))
      : draft.food
        ? [line(draft.food)]
        : [],
  )
  const [calc, result] = useState<any>(),
    [problem, error] = useState(''),
    [create, setCreate] = useState(false),
    [busy, wait] = useState(false)
  const { foods, message } = useFoodSearch(rows, q, tab)
  useEffect(() => {
    if (draft.edit && draft.focusIndex != null) {
      document.querySelectorAll<HTMLInputElement>('.basket-qty')[draft.focusIndex]?.focus()
    }
    if (!compact && !base && !draft.food)
      document.querySelector<HTMLInputElement>('.chooser input[type=search]')?.focus()
  }, [base, draft, compact])
  function change(n: number, x: Partial<Item>) {
    select((old) => old.map((v, i) => (n === i ? { ...v, ...x } : v)))
  }
  function add(f: Row) {
    select((v) => [...v, line(f)])
    setCreate(false)
    setChoosing(false)
    requestAnimationFrame(() => {
      const fields = document.querySelectorAll<HTMLInputElement>('.basket-qty')
      const input = fields[fields.length - 1]
      input?.focus()
      input?.select()
    })
  }
  function chooseMore() {
    search('')
    setChoosing(true)
    requestAnimationFrame(() => {
      const input = document.querySelector<HTMLInputElement>('.chooser input[type=search]')
      input?.focus()
      document.querySelector('.food-list')?.scrollTo(0, 0)
    })
  }
  const value = useMemo(
    () => ({
      id: draft.edit?.id,
      rev: draft.edit?.rev,
      date: when,
      // Leave the automatic time unset so it is stamped at save, even after a long preview.
      time: time || undefined,
      note,
      items: items.map((i) => ({
        index: i.index,
        qty: i.qty,
        unit: i.unit,
        foodId: i.food.id,
        foodRev: i.food.rev,
        note: i.note,
        temporary: i.food.temporary ? i.food : undefined,
      })),
    }),
    [when, time, note, items, draft],
  )
  useEffect(() => {
    let live = true
    error('')
    accept(undefined)
    result(null)
    if (!items.length) return
    const timer = setTimeout(() => {
      api('preview', { value })
        .then((v) => {
          if (live) result({ value, ...v })
        })
        .catch((e) => {
          if (live) error(String(e))
        })
    }, 110)
    return () => {
      live = false
      clearTimeout(timer)
    }
  }, [value, rows])
  const latest = calc?.value === value ? calc : null
  const repeat = latest?.duplicateId
  const blocked = !!repeat && repeat !== accepted
  async function submit() {
    if (!latest || busy || blocked) return
    wait(true)
    try {
      await save('meal', { ...value, repeatOf: repeat ?? undefined })
      setDate(when)
      close()
    } catch (e) {
      error(String(e))
    } finally {
      wait(false)
    }
  }
  return (
    <Dialog
      wide
      close={compact && choosing && items.length ? () => setChoosing(false) : close}
      title={
        draft.edit ? '编辑饮食记录' : draft.trial ? '试算下一餐' : draft.copy ? '复制饮食记录' : '记饮食'
      }
      sub={
        draft.edit
          ? draft.edit.items.length > 1
            ? '已选中这项食物的份量。同次添加的食物共用日期、时间和备注。'
            : '未替换的食物沿用当时的营养数据。'
          : draft.copy
            ? '复用原份量，按当前食物库重新计算。'
            : compact
              ? undefined
              : '选择食物，输入实际份量。试算不会改变已记账的内容。'
      }
    >
      {compact && (
        <div className="meal-steps">
          <button aria-pressed={choosing} onClick={chooseMore}>
            选择食物
          </button>
          <button aria-pressed={!choosing} disabled={!items.length} onClick={() => setChoosing(false)}>
            份量与试算{items.length ? ' · ' + items.length : ''}
          </button>
        </div>
      )}
      <div
        className={'meal-layout ' + (choosing ? 'selecting' : 'weighing')}
        onKeyDown={(e) => {
          if (e.key !== 'Enter' || e.nativeEvent.isComposing || create) return
          if (e.ctrlKey) {
            e.preventDefault()
            if (when <= day()) void submit()
            return
          }
          if (
            (e.target as HTMLElement).matches('.chooser input[type=search]') &&
            foods.length === 1 &&
            bits.every((k) => foods[0][k] != null)
          ) {
            e.preventDefault()
            add(foods[0])
          } else if ((e.target as HTMLElement).matches('.basket-qty')) {
            e.preventDefault()
            if (compact) (e.target as HTMLElement).blur()
            else chooseMore()
          }
        }}
      >
        <section className="chooser">
          <Filter
            query={q}
            tab={tab}
            change={search}
            setTab={setTab}
            tabs={['全部', '最近', '收藏', '自建']}
          />
          <div className="food-list" key={q + ':' + tab}>
            {foods.map((f) => {
              const missing = bits.some((k) => f[k] == null)
              return (
                <button
                  type="button"
                  className="pick-food"
                  key={f.id}
                  onClick={() => add(f)}
                  disabled={missing}
                >
                  <span>
                    <b>{foodName(f)}</b>
                    <small>
                      {missing ? '营养数据待补齐' : fmt(f.kcal, 2) + ' kcal / ' + f.basis + ' ' + f.unit} ·{' '}
                      {sourceName[f.source]} {f.state}
                      {f.grams && f.unit === 'g' ? ' · 每份 ' + f.grams + ' g' : ''}
                    </small>
                  </span>
                  <Plus size={18} />
                </button>
              )
            })}
            {!foods.length && <div className="nothing">{message ?? '没有找到食物'}</div>}
          </div>
          <button className="btn dashed" onClick={() => setCreate(true)}>
            <Plus size={16} />
            自定义或临时食物
          </button>
        </section>
        <section className="basket">
          <div className="basket-top">
            <Field label="记账日期" type="date" value={when} onChange={pick} />
            <Field
              label={displayedTime && displayedTime < '04:00' ? '记录时间（次日）' : '记录时间'}
              type="time"
              value={displayedTime}
              onChange={(v) => setTime(v || undefined)}
            />
          </div>
          <div className="basket-content">
            {!items.length && (
              <div className="trial-start">
                <Utensils size={30} />
                <h3>这餐吃点什么？</h3>
                <p>{compact ? '先选择食物，再核对份量。' : '从左侧选择食物，试算会显示在这里。'}</p>
              </div>
            )}
            {items.map(({ food: f, qty, unit }, i) => {
              const row = latest?.meal.items[i]
              return (
                <div className="basket-line" key={f.id + '-' + i}>
                  <div className="basket-item">
                    <div>
                      <b>{foodName(f)}</b>
                      <small>
                        {row ? fmt(row.kcal, 2) + ' kcal' : sourceName[f.source]}
                        {f.temporary ? ' · 临时' : ''}
                        {f.source === 'estimate' ? ' · 估算' : ''}
                      </small>
                    </div>
                    <input
                      type="number"
                      inputMode={unit === '粒' ? 'numeric' : 'decimal'}
                      enterKeyHint="done"
                      className="basket-qty"
                      aria-label={f.name + '份量'}
                      value={qty ?? ''}
                      onFocus={(e) => e.target.select()}
                      step={unit === '粒' ? 1 : 0.01}
                      min={0.01}
                      onChange={(e) =>
                        change(i, { qty: e.target.value === '' ? null : e.target.valueAsNumber })
                      }
                    />
                    <select
                      value={unit}
                      aria-label={f.name + '单位'}
                      onChange={(e) => {
                        const next = e.target.value
                        // Switching between weight and portions keeps the same amount when representable.
                        const factor = (u: string) => (u === 'g' ? 1 : u === 'mL' ? f.density : f.grams)
                        const converted =
                          qty && factor(next) && factor(unit) ? (qty * factor(unit)) / factor(next) : null
                        const rounded = converted == null ? null : Math.round(converted * 100) / 100
                        change(i, {
                          unit: next,
                          qty:
                            rounded &&
                            Math.abs(rounded - converted!) < 1e-7 &&
                            (next !== '粒' || Number.isInteger(rounded))
                              ? rounded
                              : null,
                        })
                      }}
                    >
                      {units(f, unit).map((u) => (
                        <option key={u}>{u}</option>
                      ))}
                    </select>
                    <button
                      title="移除"
                      className="icon-btn"
                      onClick={() => {
                        if (items.length === 1) setChoosing(true)
                        select((v) => v.filter((_, j) => j !== i))
                      }}
                    >
                      <X size={14} />
                    </button>
                  </div>
                  {row && (
                    <small className="item-info">
                      {unit !== f.unit && row.convertedQty != null
                        ? '约 ' + fmt(row.convertedQty, 2) + ' ' + f.unit + ' · '
                        : ''}
                      蛋白质 {fmt(row.protein, 2)} g · 脂肪 {fmt(row.fat, 2)} g · 碳水 {fmt(row.carbs, 2)} g
                      {row.minKcal != null ? ' · ' + fmt(row.minKcal) + '–' + fmt(row.maxKcal) + ' kcal' : ''}
                      {row.creatine ? ' · 肌酸 ' + fmt(row.creatine) + ' g' : ''}
                    </small>
                  )}
                </div>
              )
            })}
            {items.length > 0 && (
              <>
                {compact && (
                  <button className="text-btn" onClick={chooseMore}>
                    <Plus />
                    再选食物
                  </button>
                )}
                <input
                  className="basket-note"
                  placeholder="添加备注（可选）"
                  value={note}
                  onChange={(e) => setNote(e.target.value)}
                />
              </>
            )}
          </div>
          {latest && (
            <div className="trial-table">
              <div>
                <span></span>
                {labels.map((l, i) => (
                  <span key={l}>
                    {l} <small>{i ? 'g' : 'kcal'}</small>
                  </span>
                ))}
              </div>
              {[
                ['本餐', latest.meal],
                ['吃后累计', latest.after.total],
                ['餐后余量', latest.after.left],
              ].map(([text, data]) => (
                <div key={text}>
                  <b>{text}</b>
                  {bits.map((k) => (
                    <span className={data[k] < 0 ? 'over' : ''} key={k}>
                      {fmt(data[k], 2)}
                    </span>
                  ))}
                </div>
              ))}
              <p>
                <Info size={14} />
                {latest.after.advice}
              </p>
            </div>
          )}
          {problem && (
            <p className="error" role="alert">
              {problem}
            </p>
          )}
        </section>
      </div>
      {compact && choosing ? (
        items.length > 0 && (
          <div className="dialog-actions">
            <button className="btn primary" onClick={() => setChoosing(false)}>
              核对 {items.length} 项食物 <ArrowRight />
            </button>
          </div>
        )
      ) : (
        <div className="dialog-actions">
          {repeat ? (
            <label className="checkline duplicate-meal">
              <input
                type="checkbox"
                checked={!blocked}
                onChange={(e) => accept(e.target.checked ? repeat : undefined)}
              />
              已记过相同餐食，确认又吃了一份
            </label>
          ) : (
            (!compact || when > day()) && (
              <span className="footnote">
                {when > day()
                  ? '未来日期仅可试算'
                  : '已选择 ' + items.length + ' 项食物　·　Ctrl + Enter 保存'}
              </span>
            )
          )}
          <button className="btn" onClick={close}>
            {draft.trial ? '结束试算' : '取消'}
          </button>
          <button
            className="btn primary"
            disabled={!latest || busy || blocked || when > day()}
            onClick={submit}
          >
            {draft.edit ? (
              <>
                <Check />
                保存更正
              </>
            ) : (
              <>
                确认记账
                <ArrowRight />
              </>
            )}
          </button>
        </div>
      )}
      {create && <FoodEditor allowTemp close={() => setCreate(false)} done={add} save={save} />}
    </Dialog>
  )
}
