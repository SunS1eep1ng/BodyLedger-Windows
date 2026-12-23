import { useEffect, useMemo, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
export type Row = { id: string; rev: number; kind: string; [key: string]: any }
export type PageProps = {
  rows: Row[]
  date: string
  setDate: (date: string) => void
  save: (kind: string, value: Partial<Row>) => Promise<Row>
  remove: (row: Row) => Promise<void>
  notify: (text: string) => void
}
export const api = (action: string, payload: any = {}): Promise<any> => invoke('ledger', { action, payload })
export const uid = () => crypto.randomUUID()
export function day(d = new Date()) {
  return [
    d.getFullYear(),
    String(d.getMonth() + 1).padStart(2, '0'),
    String(d.getDate()).padStart(2, '0'),
  ].join('-')
}
export function shift(date: string, n: number) {
  const d = new Date(date + 'T12:00:00')
  d.setDate(d.getDate() + n)
  return day(d)
}
export const diaryDay = () => shift(day(), new Date().getHours() < 4 ? -1 : 0)
export const localTime = (d = new Date()) => d.toTimeString().slice(0, 5)
export function mealTime(r: Row): string {
  if (r.time) return r.time
  // For pre-upgrade entries, only show the original local entry time on its own diary day.
  if (!r.name || !r.createdAt || r.origin === 'legacy' || /^(legacy|import)-/.test(r.id)) return ''
  const added = new Date(r.createdAt)
  if (!Number.isFinite(added.getTime())) return ''
  const date = added.getHours() < 4 ? shift(day(added), -1) : day(added)
  return date === r.date ? localTime(added) : ''
}
export function mealLabel(r: Row) {
  const time = mealTime(r)
  return !time ? '时间未记' : time < '04:00' ? '次日 ' + time : time
}
export const fmt = (n: any, p = 1) =>
  n == null || n === '' ? '—' : Number(n).toLocaleString('zh-CN', { maximumFractionDigits: p })
export const bits = ['kcal', 'protein', 'fat', 'carbs']
export const labels = ['热量', '蛋白质', '脂肪', '碳水']
export const sourceName: Record<string, string> = {
  usda: 'USDA 参考',
  label: '包装标签',
  measured: '个人实测',
  estimate: '估算值',
}
export const foodName = (f: any) =>
  [f?.brand && !f.name?.includes(f.brand) ? f.brand : '', f?.name || '未命名', f?.flavor]
    .filter(Boolean)
    .join(' ')
// Never reuse a previous search while a different query is in flight.
export function useFoodSearch(rows: Row[], query: string, tab: string) {
  const [result, setResult] = useState<{
    rows: Row[]
    query: string
    tab: string
    ids: string[]
    error?: string
  }>()
  useEffect(() => {
    let active = true
    api('food.ids', { query, tab })
      .then((ids: string[]) => {
        if (active) setResult({ rows, query, tab, ids })
      })
      .catch((e) => {
        if (active) setResult({ rows, query, tab, ids: [], error: String(e) })
      })
    return () => {
      active = false
    }
  }, [rows, query, tab])
  return useMemo(() => {
    if (!result || result.rows !== rows || result.query !== query || result.tab !== tab)
      return { foods: [] as Row[], message: '正在查找…' }
    const byId = new Map(rows.map((r) => [r.id, r]))
    const foods = result.ids.map((id) => byId.get(id)).filter((r): r is Row => !!r)
    return { foods, message: result.error }
  }, [result, query, rows, tab])
}
