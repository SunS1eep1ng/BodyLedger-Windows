import { useEffect, useId, useRef, type ReactNode } from 'react'
import { X, Search } from 'lucide-react'
import { bits, fmt, labels } from '../api'
export function Dialog({
  title,
  sub,
  children,
  close,
  wide = false,
}: {
  title: string
  sub?: string
  children: ReactNode
  close: () => void
  wide?: boolean
}) {
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const el = ref.current!
    el.showModal()
    return () => el.close()
  }, [])
  return (
    <dialog
      ref={ref}
      className={wide ? 'dialog wide' : 'dialog'}
      onCancel={(e) => {
        e.stopPropagation()
        e.preventDefault()
        close()
      }}
      aria-label={title}
    >
      <div className="dialog-title">
        <div>
          <h2>{title}</h2>
          {sub && <p>{sub}</p>}
        </div>
        <button type="button" className="icon-btn" aria-label="关闭" onClick={close}>
          <X />
        </button>
      </div>
      {children}
    </dialog>
  )
}
export function Field({
  label,
  value,
  onChange,
  unit,
  placeholder,
  type = 'text',
  required,
  min,
  max,
}: {
  label: string
  value: any
  onChange: (v: any) => void
  unit?: string
  placeholder?: string
  type?: string
  required?: boolean
  min?: number | string
  max?: number | string
}) {
  const id = useId()
  return (
    <label className="field" htmlFor={id}>
      <span>
        {label}
        {required && <b className="star"> *</b>}
      </span>
      <div className="input-wrap">
        <input
          id={id}
          value={value ?? ''}
          type={type}
          inputMode={type === 'number' ? 'decimal' : undefined}
          min={min ?? (type === 'number' ? 0 : undefined)}
          max={max}
          step={type === 'number' ? 'any' : undefined}
          required={required}
          placeholder={placeholder}
          onChange={(e) =>
            onChange(
              type === 'number' ? (e.target.value === '' ? null : e.target.valueAsNumber) : e.target.value,
            )
          }
        />
        {unit && <small>{unit}</small>}
      </div>
    </label>
  )
}
export function Filter({
  query,
  tab,
  change,
  setTab,
  tabs,
}: {
  query: string
  tab: string
  change: (s: string) => void
  setTab: (s: string) => void
  tabs: string[]
}) {
  return (
    <div className="food-filter">
      <label className="food-search">
        <Search size={17} />
        <input
          placeholder="搜索食物、品牌、别名或条码"
          aria-label="搜索食物"
          type="search"
          value={query}
          onChange={(e) => change(e.target.value)}
        />
      </label>
      <div className="filter-tabs">
        {tabs.map((t) => (
          <button type="button" key={t} onClick={() => setTab(t)} className={tab === t ? 'on' : ''}>
            {t}
          </button>
        ))}
      </div>
    </div>
  )
}
export function NumSummary({ v }: { v: any }) {
  return (
    <span className="macro-numbers">
      {bits.slice(1).map((k, i) => (
        <small key={k} className={'nutrient-' + i}>
          {labels[i + 1]} <strong>{v[k] == null ? '—' : fmt(v[k], 2) + ' g'}</strong>
        </small>
      ))}
    </span>
  )
}
