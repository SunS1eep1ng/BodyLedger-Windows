import { lazy, Suspense, useCallback, useEffect, useEffectEvent, useRef, useState } from 'react'
import { confirm } from '@tauri-apps/plugin-dialog'
import {
  BookOpen,
  CalendarDays,
  Camera,
  ChartNoAxesCombined,
  ChevronLeft,
  ChevronRight,
  CircleCheck,
  House,
  MessageCircle,
  Plus,
  Salad,
  Scale,
  Settings2,
  ShieldCheck,
  X,
} from 'lucide-react'
import { api, diaryDay, shift, day, mealLabel, uid, type Row } from './api'
import Home from './components/Home'
import Foods from './components/Foods'
import MealEditor, { type MealDraft } from './components/MealEditor'
import { Questions } from './components/Reminders'
import { DeviceContext, useCompactLayout } from './components/Device'
import { useAutoSync } from './components/SyncSettings'
import type { AssistantEntry } from './components/Assistant'
import { onBack, onSharedImages } from './platform'
import logo from '../logo.svg'
import './mobile.css'

const Assistant = lazy(() => import('./components/Assistant'))
const Body = lazy(() => import('./components/Body'))
const Settings = lazy(() => import('./components/Settings'))
const Trends = lazy(() => import('./components/Trends'))
const menu = [
  ['今日概览', House],
  ['饮食记录', BookOpen],
  ['食物库', Salad],
  ['身体管理', Scale],
  ['趋势分析', ChartNoAxesCombined],
  ['设置', Settings2],
] as const
const foodie = (p: string) => ['今日概览', '饮食记录'].includes(p)
const tabs = [
  ['今日概览', '今天', House],
  ['食物库', '食物', Salad],
  ['身体管理', '身体', Scale],
  ['趋势分析', '趋势', ChartNoAxesCombined],
] as const
const empty = {
  rows: [] as Row[],
  path: '',
  version: '',
  batch: null as string | null,
  mcpPath: '',
  audit: 0,
  lastRestore: null as string | null,
  platform: 'windows' as 'windows' | 'android',
}

export default function App() {
  const [page, setPage] = useState('今日概览'),
    [date, pick] = useState(diaryDay()),
    [data, replace] = useState(empty),
    [summary, setSummary] = useState<any>()
  const [draft, log] = useState<MealDraft | null>(null),
    [toast, show] = useState<{ text: string; undo?: Row }>(),
    [fatal, fail] = useState('')
  const [bodyTab, setBodyTab] = useState(0)
  const [assistant, setAssistant] = useState<{
    initial: AssistantEntry
    sharedImages?: string[]
    date: string
  }>()
  const android = data.platform === 'android'
  const compact = useCompactLayout(android)
  useAutoSync(data.version || undefined)
  const ask = (initial: AssistantEntry, sharedImages?: string[], selectedDate = date) =>
    setAssistant({ initial, sharedImages, date: selectedDate })
  const [tick, update] = useState(diaryDay())
  const state = useRef({ seq: 0, version: '', date, audit: 0, lastRestore: null as string | null })
  const rows = data.rows
  const profile = rows.find((r) => r.kind === 'profile')
  const notify = useCallback((text: string, undo?: Row) => show({ text, undo }), [])
  useEffect(() => {
    if (!android) return
    let live = true
    const stop = onSharedImages((images) => {
      if (live && images.length) setAssistant({ initial: 'photos', sharedImages: images, date: diaryDay() })
    })
    stop.catch((e) => {
      if (live) notify(String(e))
    })
    return () => {
      live = false
      void stop.then(
        (unsubscribe) => unsubscribe(),
        () => {},
      )
    }
  }, [android, notify])
  const refresh = useCallback(async () => {
    const live = state.current,
      seq = ++live.seq
    const next = await api('list', { date: live.date })
    if (live.seq !== seq) return
    if (live.version && live.lastRestore !== next.lastRestore) {
      log(null)
      show({ text: '账本已从备份恢复，已关闭旧编辑窗口，请重新核对记录。' })
    }
    live.lastRestore = next.lastRestore
    live.audit = next.audit
    replace(next)
    setSummary(next.summary)
    fail('')
    live.version = next.version
  }, [])
  useEffect(() => {
    state.current.date = date
    refresh().catch((e) => fail(String(e)))
  }, [refresh, date])
  useEffect(() => {
    const check = async () => {
      if (document.hidden) return
      try {
        update(diaryDay())
        const current = await api('activity')
        if (current.version !== state.current.version || current.audit !== state.current.audit)
          await refresh()
      } catch (e) {
        notify(String(e))
      }
    }
    const timer = setInterval(check, 1750)
    window.addEventListener('focus', check)
    document.addEventListener('visibilitychange', check)
    return () => {
      clearInterval(timer)
      window.removeEventListener('focus', check)
      document.removeEventListener('visibilitychange', check)
    }
  }, [refresh, notify])
  const previous = useRef(tick)
  useEffect(() => {
    if (previous.current !== tick) {
      if (date === previous.current && !draft && foodie(page)) pick(tick)
      previous.current = tick
    }
  }, [tick, page, draft, date])
  useEffect(() => {
    if (toast) {
      const timer = setTimeout(() => show(undefined), toast.undo ? 8000 : 5200)
      return () => clearTimeout(timer)
    }
  }, [toast])
  const pending = useRef(new Map<string, Promise<Row>>())
  const write = useCallback(
    async (action: string, body: any) => {
      const key = JSON.stringify([action, body, data.version])
      const prior = pending.current.get(key)
      if (prior) return prior
      const saved = api(action, { ...body, version: data.version, requestId: uid() })
        .then(async (r: Row) => {
          await refresh().catch((e) => fail('已保存，请重新读取。' + String(e)))
          if (action === 'undo') notify('已撤销')
          else
            notify(
              action === 'delete'
                ? '已删除记录'
                : r.kind === 'meal'
                  ? r.date + ' · ' + mealLabel(r) + ' 已保存'
                  : '已保存',
              r,
            )
          return r
        })
        .catch((e) => {
          notify(String(e))
          throw e
        })
        .finally(() => pending.current.delete(key))
      pending.current.set(key, saved)
      return saved
    },
    [refresh, notify, data.version],
  )
  const save = useCallback((kind: string, value: Partial<Row>) => write('save', { kind, value }), [write])
  const remove = useCallback(
    async (row: Row) => {
      if (
        !(await confirm('确认删除这条记录吗？可以通过下方提示撤销。', { title: '删除记录', kind: 'warning' }))
      )
        throw Error('cancel')
      await write('delete', { kind: row.kind, value: { id: row.id, rev: row.rev } })
    },
    [write],
  )
  function go(next: string) {
    setBodyTab(0)
    if ((foodie(page) || page === '食物库') && next === '身体管理' && date === diaryDay()) pick(day())
    if (foodie(next) && page === '身体管理' && date === day()) pick(diaryDay())
    if (next === '今日概览') pick(diaryDay())
    setPage(next)
    document.querySelector('.main-scroll')?.scrollTo(0, 0)
  }
  const setDate = (value: string) => {
    if (value >= '1900-01-01' && value <= '9998-12-31') pick(value)
  }
  const back = useEffectEvent(() => {
    const dialog =
      document.activeElement?.closest('dialog[open]') ||
      Array.from(document.querySelectorAll('dialog[open]')).at(-1)
    if (dialog) {
      dialog.dispatchEvent(new Event('cancel', { cancelable: true }))
      return true
    }
    if (assistant) setAssistant(undefined)
    else if (page !== '今日概览' || date !== diaryDay()) go('今日概览')
    else return false
    return true
  })
  useEffect(() => {
    if (!android) return
    const stop = onBack(() => back())
    stop.catch((e) => notify(String(e)))
    return () => {
      void stop.then(
        (unsubscribe) => unsubscribe(),
        () => {},
      )
    }
  }, [android, notify])
  const props = { rows, date, setDate, save, remove, notify }
  const today = foodie(page) ? diaryDay() : day()
  const title = page === '今日概览' && date !== today ? '当日概览' : page
  const hour = new Date().getHours()
  const fullDate = new Date(date + 'T12:00:00')
  const dateText = fullDate.toLocaleDateString('zh-CN', {
    month: 'long',
    day: 'numeric',
    weekday: 'short',
    year: fullDate.getFullYear() !== new Date().getFullYear() ? 'numeric' : undefined,
  })
  return (
    <DeviceContext.Provider value={{ android, compact, ask }}>
      <div className={compact ? 'shell mobile' : 'shell'}>
        {!compact && (
          <aside className="sidebar">
            <div className="brand">
              <img src={logo} alt="" />
              BodyLedger
            </div>
            <nav>
              {menu.map(([text, Icon]) => (
                <button key={text} className={page === text ? 'active' : ''} onClick={() => go(text)}>
                  <Icon size={19} />
                  {text}
                </button>
              ))}
            </nav>
            <button className="profile-link" onClick={() => go('设置')}>
              <div className="avatar">{(profile?.name || '我').slice(0, 1)}</div>
              <span>
                <b>{profile?.name || '我的档案'}</b>
                <small>
                  <ShieldCheck size={12} />
                  本地存储
                </small>
              </span>
            </button>
          </aside>
        )}
        <main className="main-scroll">
          <div className="page">
            <header className="page-head">
              <div className="page-heading">
                <h1>{title}</h1>
                {page === '今日概览' && (
                  <p>
                    {date === today
                      ? (hour < 4
                          ? '夜深了，夜宵计入前一天'
                          : hour < 11
                            ? '早上好'
                            : hour < 14
                              ? '中午好'
                              : hour < 18
                                ? '下午好'
                                : '晚上好') +
                        (profile?.name ? '，' + profile.name : '') +
                        ' · '
                      : ''}
                    {summary?.goal?.phase}
                  </p>
                )}
              </div>
              {compact && (
                <div className="head-links">
                  {page === '今日概览' && (
                    <>
                      <button className="text-btn" onClick={() => go('身体管理')}>
                        <Scale />
                        体重
                      </button>
                      <button className="text-btn" onClick={() => go('饮食记录')}>
                        <BookOpen />
                        历史
                      </button>
                    </>
                  )}
                  {android && !foodie(page) && (
                    <button className="icon-btn" aria-label="打开助手" onClick={() => ask('chat')}>
                      <MessageCircle />
                    </button>
                  )}
                  {page === '设置' ? (
                    <button className="text-btn" onClick={() => go('今日概览')}>
                      <House />
                      回到今天
                    </button>
                  ) : (
                    <button className="avatar" aria-label="个人档案与设置" onClick={() => go('设置')}>
                      {profile?.name ? [...profile.name][0] : <Settings2 size={19} />}
                    </button>
                  )}
                </div>
              )}
              <div className="page-actions">
                {page !== '食物库' && page !== '设置' && (
                  <>
                    {date !== today && (
                      <button className="text-btn" onClick={() => pick(today)}>
                        今天
                      </button>
                    )}
                    <div className="date-bar">
                      <button className="icon-btn" title="前一天" onClick={() => setDate(shift(date, -1))}>
                        <ChevronLeft />
                      </button>
                      <label className="date-picker">
                        <CalendarDays size={16} />
                        {dateText}
                        <input
                          aria-label="选择日期"
                          type="date"
                          min="1900-01-01"
                          max="9998-12-31"
                          value={date}
                          onChange={(e) => setDate(e.target.value)}
                          onClick={(e) => e.currentTarget.showPicker?.()}
                        />
                      </label>
                      <button className="icon-btn" title="后一天" onClick={() => setDate(shift(date, 1))}>
                        <ChevronRight />
                      </button>
                    </div>
                  </>
                )}
                {foodie(page) && !compact && (
                  <button className="btn primary add" onClick={() => log({})}>
                    <Plus size={17} />
                    记饮食
                  </button>
                )}
              </div>
            </header>
            <Questions
              refresh={refresh}
              active={rows.some((r) => r.kind === 'reminder' && r.enabled)}
              version={data.version}
              notify={notify}
              onStart={(r) => {
                if (r.topic === 'weight' || r.topic === 'steps') {
                  go('身体管理')
                  setBodyTab(r.topic === 'steps' ? 1 : 0)
                } else {
                  go('饮食记录')
                  if (r.topic !== 'review') log({ trial: r.topic === 'advice' })
                }
                pick(r.date)
              }}
            />
            {fatal ? (
              <section className="panel error fatal">
                {fatal}
                <button className="btn" onClick={() => refresh().catch((e) => fail(String(e)))}>
                  重新读取
                </button>
              </section>
            ) : !summary ? (
              <p>正在打开本地账本…</p>
            ) : (
              <Suspense key={data.lastRestore ?? 'initial'} fallback={<p>正在准备页面…</p>}>
                {foodie(page) && (
                  <Home {...props} summary={summary} full={page === '饮食记录'} log={log} go={go} />
                )}
                {page === '食物库' && <Foods rows={rows} save={save} add={(food) => log({ food })} />}
                {page === '身体管理' && (
                  <Body
                    {...props}
                    initialTab={bodyTab}
                    morningDays={summary.date === date ? summary.morningDays : undefined}
                  />
                )}
                {page === '趋势分析' && <Trends {...props} />}
                {page === '设置' && <Settings {...props} meta={data} refresh={refresh} />}
              </Suspense>
            )}
          </div>
        </main>
        {compact && (
          <footer className="phone-bar">
            {foodie(page) && (
              <div className="quick-log">
                {android && (
                  <>
                    <button className="btn" onClick={() => ask('camera')}>
                      <Camera />
                      拍照
                    </button>
                    <button className="btn speak" onClick={() => ask('chat')}>
                      <MessageCircle />
                      输入或语音
                    </button>
                  </>
                )}
                <button className="btn primary" onClick={() => log({})}>
                  <Plus />
                  手动记
                </button>
              </div>
            )}
            <nav aria-label="主导航">
              {tabs.map(([target, label, Icon]) => (
                <button
                  key={target}
                  aria-current={
                    page === target || (target === '今日概览' && foodie(page)) ? 'page' : undefined
                  }
                  onClick={() => go(target)}
                >
                  <Icon size={21} />
                  {label}
                </button>
              ))}
            </nav>
          </footer>
        )}
        {draft && <MealEditor {...props} draft={draft} close={() => log(null)} />}
        {assistant && (
          <Suspense fallback={<div className="toast">正在打开助手…</div>}>
            <Assistant
              {...assistant}
              close={() => setAssistant(undefined)}
              refresh={refresh}
              notify={notify}
            />
          </Suspense>
        )}
        {toast && (
          <div role="status" className="toast">
            <CircleCheck size={18} />
            {toast.text}
            {toast.undo && (
              <button
                onClick={() => write('undo', { id: toast.undo!.id, rev: toast.undo!.rev }).catch(() => {})}
              >
                撤销
              </button>
            )}
            <button aria-label="关闭提示" onClick={() => show(undefined)}>
              <X size={15} />
            </button>
          </div>
        )}
      </div>
    </DeviceContext.Provider>
  )
}
