import { useEffect, useState, type FormEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { confirm, open, save as saveFile } from '@tauri-apps/plugin-dialog'
import {
  Check,
  Copy,
  Database,
  Download,
  History,
  MessageCircle,
  Pencil,
  Plus,
  RotateCcw,
  ShieldCheck,
  RefreshCw,
  Target,
  Unplug,
  UserRound,
} from 'lucide-react'
import { api, day, diaryDay, fmt, mealLabel, shift, uid, type PageProps, type Row } from '../api'
import { Dialog, Field } from './Shared'
import { Management } from './Management'
import './settings.css'
import { Bell } from 'lucide-react'
import { Reminders } from './Reminders'
import { useDevice } from './Device'
import { SyncSettings } from './SyncSettings'
import { pickDocument, saveDocument, finishDocument } from '../platform'

type Props = PageProps & {
  meta: { path: string; batch: string | null; version: string; mcpPath?: string; audit: number }
  refresh: () => Promise<void>
}
type Event = { id: string; rev: number; at: string; actor: string; action: string; kind?: string }
const caution = (title: string, message: string, okLabel: string) =>
  confirm(message, { title, kind: 'warning', cancelLabel: '取消', okLabel })
const describe = (e: unknown) => (e instanceof Error ? e.message : String(e))
const shortId = (s: string) => (s.length > 14 ? s.slice(0, 11) + '…' : s)
const numberFields = [
  ['kcal', '每日热量', 'kcal'],
  ['weekly', '每周总预算', 'kcal'],
  ['carbs', '碳水参考', 'g'],
  ['protein', '蛋白质目标', 'g'],
  ['pMin', '蛋白质下限', 'g'],
  ['pMax', '蛋白质上限', 'g'],
  ['fat', '脂肪目标', 'g'],
  ['fMin', '脂肪下限', 'g'],
  ['fMax', '脂肪上限', 'g'],
]
function Profile({ profile, save, notify }: Pick<Props, 'save' | 'notify'> & { profile?: Row }) {
  const [form, setForm] = useState<Partial<Row>>(profile ?? {})
  const [busy, setBusy] = useState(false)
  const bind = (key: string) => ({
    value: form[key],
    onChange: (value: unknown) => setForm({ ...form, [key]: value }),
  })
  async function submit(e: FormEvent) {
    e.preventDefault()
    if (busy) return
    if (form.birthYear != null && !Number.isInteger(form.birthYear)) return notify('请填写完整出生年份')
    setBusy(true)
    try {
      await save('profile', form)
    } catch {
      /* Leave fields in place for correction. */
    } finally {
      setBusy(false)
    }
  }
  return (
    <form className="panel set-sheet" onSubmit={submit}>
      <h3>
        <UserRound />
        我的档案
      </h3>
      <div className="set-fields set-basic">
        <Field label="昵称" required placeholder="怎么称呼你" {...bind('name')} />
        <label className="field">
          <span>性别</span>
          <select value={form.sex ?? ''} onChange={(e) => bind('sex').onChange(e.target.value)}>
            <option value="">暂不填写</option>
            <option>女</option>
            <option>男</option>
            <option>其他</option>
          </select>
        </label>
        <Field
          label="出生年份"
          type="number"
          min={1900}
          max={new Date().getFullYear()}
          {...bind('birthYear')}
        />
        <Field label="身高" unit="cm" type="number" min={30} max={300} {...bind('height')} />
      </div>
      <div className="set-fields">
        {[
          ['background', '个人背景', '工作、生活和作息'],
          ['baseline', '起点与参考值', '开始日期、基础体重与状态'],
          ['preferences', '长期偏好', '希望保持的生活习惯'],
          ['rules', '长期执行规则', '记录口径、调整节奏和特殊情况'],
          ['diet', '饮食习惯与忌口', '常吃食物、过敏原、进餐习惯'],
          ['limits', '身体情况与限制', '身体不适、需要避免的活动'],
          ['training', '训练经历与近况', '近期训练频率、偏好与力量水平'],
          ['note', '个人备注', '这阶段希望达成的目标'],
        ].map(([key, title, hint]) => (
          <label className="field" key={key}>
            <span>{title}</span>
            <textarea
              maxLength={32000}
              rows={2}
              placeholder={hint}
              value={form[key] ?? ''}
              onChange={(e) => bind(key).onChange(e.target.value)}
            />
          </label>
        ))}
      </div>
      <div className="set-actions">
        <button className="btn primary" disabled={busy}>
          <Check size={16} />
          保存档案
        </button>
      </div>
    </form>
  )
}

function TargetDialog({
  initial,
  goals,
  close,
  save,
}: Pick<Props, 'save'> & {
  initial: Partial<Row>
  goals: Row[]
  close: () => void
}) {
  const [record, setRecord] = useState(initial)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const field = (key: string) => ({
    value: record[key],
    onChange: (v: unknown) => setRecord({ ...record, [key]: v }),
  })
  async function submit(e: FormEvent) {
    e.preventDefault()
    if (busy) return
    if (goals.some((g) => g.id !== record.id && g.date === record.date))
      return setError('当天已有目标，请更正该版本或换一天生效')
    if (!(record.pMin <= record.protein && record.protein <= record.pMax))
      return setError('蛋白质目标需在上下限之间')
    if (!(record.fMin <= record.fat && record.fat <= record.fMax)) return setError('脂肪目标需在上下限之间')
    setError('')
    setBusy(true)
    try {
      if (
        record.id &&
        !(await caution(
          '更正目标版本',
          '更正会改变这个阶段的历史预算显示。原餐食摄入量保持不变。需要另起阶段时请新增目标。',
          '确认更正',
        ))
      )
        return
      await save('target', record)
      close()
    } catch (e) {
      setError(describe(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <Dialog
      title={record.id ? '更正目标版本' : '新增阶段目标'}
      sub="周预算从周日开始计算，周中调整日目标时，本周总预算保留不变。"
      close={() => {
        if (!busy) close()
      }}
    >
      <form onSubmit={submit} className="set-dialog">
        <div className="set-fields">
          <Field label="阶段名称" placeholder="如维持期、均衡减脂" required {...field('phase')} />
          <Field label="生效日期" type="date" min="1900-01-02" max="9998-12-31" required {...field('date')} />
        </div>
        <div className="set-fields set-three">
          {numberFields.map(([key, label, unit]) => (
            <Field
              key={key}
              type="number"
              label={label}
              required
              min={unit === 'kcal' ? 1 : 0}
              unit={unit}
              {...field(key)}
            />
          ))}
        </div>
        <div className="set-fields">
          <Field label="每周弹性聚餐" unit="次" min={0} max={7} type="number" {...field('flexMeals')} />
          <label className="field">
            <span>阶段执行规则</span>
            <textarea
              maxLength={16000}
              rows={3}
              value={record.rules ?? ''}
              onChange={(e) => field('rules').onChange(e.target.value)}
            />
          </label>
        </div>
        {error && (
          <p role="alert" className="set-notice set-danger">
            {error}
          </p>
        )}
        <div className="set-between">
          <button
            className="set-link"
            type="button"
            disabled={!record.kcal}
            onClick={() => field('weekly').onChange(Number((record.kcal * 7).toFixed(2)))}
          >
            按日目标 × 7 填入周预算
          </button>
          <button type="submit" disabled={busy} className="btn primary">
            {record.id ? '保存更正' : '保存目标'}
          </button>
        </div>
      </form>
    </Dialog>
  )
}

function Personal({ rows, save, notify }: Props) {
  const date = diaryDay()
  const goals = rows.filter((r) => r.kind === 'target').sort((a, b) => b.date.localeCompare(a.date))
  const active = goals.find((r) => r.date <= date) ?? goals.at(-1)
  const profile = rows.find((r) => r.kind === 'profile')
  const [editing, edit] = useState<Partial<Row> | null>(null)
  function create() {
    if (!active) return
    let newDate = date
    const used = new Set(goals.map((r) => r.date))
    while (used.has(newDate) && newDate < '9998-12-31') newDate = shift(newDate, 1)
    if (used.has(newDate)) return notify('请选择其他生效日期')
    const draft: Partial<Row> = {
      date: newDate,
      phase: active.phase,
      flexMeals: active.flexMeals,
      rules: active.rules,
    }
    for (const [key] of numberFields) draft[key] = active[key]
    edit(draft)
  }
  return (
    <>
      {active && (
        <article className="panel set-sheet">
          <div className="set-between">
            <h3>
              <Target />
              阶段目标
            </h3>
            <button className="btn primary" onClick={create}>
              <Plus size={16} />
              新增目标
            </button>
          </div>
          <div className="set-plan">
            <div className="set-plan-title">
              <strong>{active.phase}</strong>
              <span>
                {active.id === 'default' ? '初始配置' : active.date + ' 起'} · {date} 适用
              </span>
            </div>
            <div className="set-budget">
              {[
                ['每日热量', active.kcal, 'kcal', '每周 ' + fmt(active.weekly) + ' kcal'],
                ['蛋白质', active.protein, 'g', active.pMin + ' – ' + active.pMax + ' g'],
                ['脂肪', active.fat, 'g', active.fMin + ' – ' + active.fMax + ' g'],
                ['碳水', active.carbs, 'g', '按需调整'],
              ].map(([name, value, unit, extra]) => (
                <div key={name}>
                  <span>{name}</span>
                  <strong>
                    {fmt(value)} <small>{unit}</small>
                  </strong>
                  <span>{extra}</span>
                </div>
              ))}
            </div>
          </div>
          <p>
            每周从周日开始，弹性聚餐{active.flexMeals != null ? '每周 ' + active.flexMeals + ' 次，' : ''}
            计入同一周预算。
          </p>
          {active.rules && (
            <details className="set-fold">
              <summary>阶段执行规则</summary>
              <p style={{ whiteSpace: 'pre-wrap' }}>{active.rules}</p>
            </details>
          )}
          <details className="set-fold">
            <summary>目标版本 · {goals.length}</summary>
            {goals.map((g) => (
              <div className="set-version" key={g.id}>
                <span>{g.id === 'default' ? '默认' : g.date}</span>
                <strong>{g.phase}</strong>
                <span>
                  {fmt(g.kcal)} kcal / 天 · {fmt(g.weekly)} kcal / 周
                </span>
                <span>
                  蛋白 {fmt(g.protein)} · 脂肪 {fmt(g.fat)} · 碳水 {fmt(g.carbs)} g
                </span>
                {g.id !== 'default' && (
                  <button className="set-link" onClick={() => edit(g)}>
                    <Pencil size={13} />
                    更正
                  </button>
                )}
              </div>
            ))}
          </details>
        </article>
      )}
      <Profile key={profile?.rev ?? 0} {...{ profile, save, notify }} />
      {editing && <TargetDialog {...{ initial: editing, goals, save }} close={() => edit(null)} />}
    </>
  )
}

function DataFiles({ meta, refresh, notify }: Props) {
  const { android } = useDevice()
  const [busy, setBusy] = useState(false)
  const [message, setMessage] = useState('')
  const [failure, setFailure] = useState('')
  const run = (task: () => Promise<void>) => async () => {
    if (busy) return
    setBusy(true)
    setFailure('')
    setMessage('')
    try {
      await task()
    } catch (e) {
      setFailure(describe(e))
      notify(describe(e))
    } finally {
      setBusy(false)
    }
  }
  const download = (ext: 'csv' | 'json' | 'sqlite3') =>
    run(async () => {
      const backup = ext === 'sqlite3'
      const title = backup ? '创建完整备份' : '导出 ' + ext.toUpperCase()
      const now = new Date()
      const name =
        'BodyLedger-' + day(now) + '-' + now.toTimeString().slice(0, 8).replaceAll(':', '') + '.' + ext
      const path = android
        ? await saveDocument(name)
        : await saveFile({
            title,
            defaultPath: name,
            filters: [{ name: title, extensions: [ext] }],
          })
      if (!path) return
      const result = await api(backup ? 'backup' : 'export', { path })
      if (android && !(await finishDocument(path))) return
      const success =
        (backup ? '完整备份已创建' : '已导出 ' + result.count + ' 条当前记录') +
        ' · ' +
        (android ? name : path)
      setMessage(success)
      if (android) notify(success)
    })
  const restore = (localCopy?: string) =>
    run(async () => {
      const path =
        localCopy ??
        (android
          ? await pickDocument('sqlite3')
          : await open({
              title: '选择 BodyLedger 备份',
              filters: [{ name: '本地备份', extensions: ['sqlite3', 'backup'] }],
              multiple: false,
              directory: false,
            }))
      if (
        !path ||
        !(await caution(
          '恢复完整备份',
          '将以此备份替换当前所有记录和照片。恢复前自动在本机保留当前副本。仅选择自己信任的备份。\n\n' +
            (android ? path.split('/').at(-1) : path),
          '确认恢复',
        ))
      )
        return
      const result = await api('restore', { path, version: meta.version, confirmed: true, requestId: uid() })
      setMessage(
        android
          ? '恢复完成。可在「批次与安全副本」找到恢复前的备份。'
          : '恢复完成。恢复前的本地副本保存在 ' + result.safety,
      )
      await refresh()
    })

  return (
    <>
      {message && (
        <p className="set-notice" role="status">
          {message}
        </p>
      )}
      {failure && (
        <p className="set-notice set-danger" role="alert">
          {failure}
        </p>
      )}
      <section className="panel set-sheet" aria-busy={busy}>
        <h3>
          <Database />
          本地数据
        </h3>
        {android ? (
          <p>账本保存在应用私有空间。卸载前请先将备份另存到安全位置。</p>
        ) : (
          <p className="set-path">{meta.path}</p>
        )}
        <div className="set-between">
          <div>
            <strong>完整备份与恢复</strong>
            <p>包含个人记录、照片与操作历史。请妥善保管本地文件。</p>
          </div>
          <div className="set-actions">
            <button className="btn" disabled={busy} onClick={restore()}>
              <RotateCcw size={16} />
              从备份恢复
            </button>
            <button className="btn primary" disabled={busy} onClick={download('sqlite3')}>
              <ShieldCheck size={16} />
              创建备份
            </button>
          </div>
        </div>
        <div className="set-between set-border">
          <div>
            <strong>导出数据</strong>
            <p>导出当前记录，不含照片和操作历史。恢复数据请使用完整备份。</p>
          </div>
          <div className="set-actions">
            <button className="btn" disabled={busy} onClick={download('csv')}>
              <Download size={16} />
              CSV
            </button>
            <button className="btn" disabled={busy} onClick={download('json')}>
              <Download size={16} />
              JSON
            </button>
          </div>
        </div>
      </section>
      <Management
        version={meta.version}
        audit={meta.audit}
        refresh={refresh}
        notify={notify}
        restoreBackup={android ? restore : undefined}
      />
    </>
  )
}

const kindNames: Record<string, string> = {
  reminder: '定时提醒',
  promptState: '提醒响应',
  profile: '个人档案',
  food: '食物',
  target: '阶段目标',
  meal: '饮食记录',
  daily: '日常记录',
  measure: '身体测量',
  photo: '照片',
}
const actionNames: Record<string, string> = {
  'desktop.update': '更新桌面偏好或测试通知',
  import: '导入',
  restore: '恢复备份',
  backup: '备份',
  export: '导出',
  save: '保存',
  delete: '删除',
  undo: '撤销',
  skip: '跳过',
  snooze: '稍后提醒',
  publish: '发布建议',
  delivered: '已外部提醒',
}

function HistoryList({ meta, rows, refresh, notify }: Props) {
  const { android } = useDevice()
  const [pending, select] = useState<Event>()
  const [busy, wait] = useState(false)
  async function revert(event: Event) {
    if (busy) return
    wait(true)
    try {
      await api('undo', { id: event.id, rev: event.rev, version: meta.version, requestId: uid() })
      select(undefined)
      notify('已撤销这次 Agent 操作')
      await refresh()
    } catch (e) {
      notify(describe(e))
    } finally {
      wait(false)
    }
  }
  const [events, setEvents] = useState<Event[]>()
  const [error, setError] = useState('')
  useEffect(() => {
    let active = true
    setError('')
    api('history')
      .then((results) => {
        if (active) setEvents(results)
      })
      .catch((e) => {
        if (active) setError(describe(e))
      })
    return () => {
      active = false
    }
  }, [meta.version, meta.audit])
  const index = new Map(rows.map((r) => [r.id, r]))
  const item = pending && index.get(pending.id)
  return (
    <article className="panel set-sheet">
      <div className="set-between">
        <h3>
          <History />
          操作记录
        </h3>
        <p>最近 40 次记录变更</p>
      </div>
      {error ? (
        <p role="alert">{error}</p>
      ) : !events?.length ? (
        <p>{events ? '还没有操作记录' : '正在读取…'}</p>
      ) : (
        <div className="set-history">
          <table>
            <thead>
              <tr>
                <th>本地时间</th>
                <th>来源</th>
                <th>操作</th>
                <th>类型</th>
                <th>记录</th>
                <th>版本</th>
                <th>核对</th>
              </tr>
            </thead>
            <tbody>
              {events.map((event) => {
                const row = index.get(event.id)
                const active = row?.rev === event.rev
                const canRevert =
                  active && ['agent', 'manager'].includes(event.actor) && event.action === 'save'
                return (
                  <tr key={event.id + '-' + event.rev + '-' + event.at}>
                    <td>{new Date(event.at).toLocaleString('zh-CN', { hour12: false })}</td>
                    <td>
                      {['agent', 'manager'].includes(event.actor)
                        ? android
                          ? '助手'
                          : '外部 Agent'
                        : event.actor === 'sync'
                          ? '同步'
                          : android
                            ? '本机'
                            : '桌面端'}
                    </td>
                    <td>{actionNames[event.action] ?? event.action}</td>
                    <td>{kindNames[event.kind || row?.kind || ''] ?? '—'}</td>
                    <td title={event.id}>
                      {active
                        ? [row?.date, row?.kind === 'meal' ? mealLabel(row) : row?.name]
                            .filter(Boolean)
                            .join(' ') || shortId(event.id)
                        : shortId(event.id)}
                    </td>
                    <td>{event.rev}</td>
                    <td>
                      {canRevert && (
                        <button className="text-btn" onClick={() => select(event)}>
                          撤销
                        </button>
                      )}
                    </td>
                  </tr>
                )
              })}
            </tbody>
          </table>
        </div>
      )}
      {pending && (
        <Dialog title="撤销 Agent 的操作" close={() => select(undefined)}>
          <div className="set-dialog">
            <strong>
              {item?.date} {kindNames[pending.kind || '']}{' '}
              {item?.kind === 'meal' ? mealLabel(item) : item?.name}
            </strong>
            {item?.items?.map((x: any, i: number) => (
              <p key={i}>
                {x.food.name}　{x.qty} {x.unit}
              </p>
            ))}
            <p>
              {item?.rev !== pending.rev
                ? '此记录已变更，请关闭后重新核对。'
                : pending.rev === 1
                  ? '撤销后将移除这条新增记录。'
                  : '撤销后将恢复上一个版本。'}
            </p>
          </div>
          <div className="dialog-actions">
            <button className="btn" onClick={() => select(undefined)}>
              取消
            </button>
            <button
              className="btn primary"
              disabled={busy || item?.rev !== pending.rev}
              onClick={() => revert(pending)}
            >
              确认撤销
            </button>
          </div>
        </Dialog>
      )}
    </article>
  )
}

type Connection = {
  ledgerId: string
  version: string
  command: string
  dir?: string
  skill: 'installed' | 'absent' | 'upgrade' | 'custom' | 'isolated'
}
function Agent({ notify }: Props) {
  const [link, setLink] = useState<Connection>()
  const [error, fail] = useState('')
  const [mode, choose] = useState<'read' | 'daily' | 'full'>('read')
  const writing = mode !== 'read'
  const [loading, wait] = useState(false)
  async function connect(install?: boolean) {
    wait(true)
    fail('')
    try {
      setLink(await invoke<Connection>('agent_connection', { install }))
      if (install != null) notify(install ? '技能已安装，请在客户端新开会话' : '已移除本软件安装的技能')
    } catch (e) {
      fail(describe(e))
    } finally {
      wait(false)
    }
  }
  useEffect(() => {
    void connect()
  }, [])
  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text)
      notify('已复制到剪贴板')
    } catch {
      notify('请选中文字后按 Ctrl + C 复制')
    }
  }
  const args = [
    ...(mode === 'full' ? ['--full'] : writing ? [] : ['--read-only']),
    '--expect',
    link?.ledgerId ?? '',
  ]
  const config = JSON.stringify(
    {
      mcpServers: {
        bodyledger: {
          command: link?.command,
          args,
          ...(link?.dir ? { env: { BODYLEDGER_DATA_DIR: link.dir } } : {}),
        },
      },
    },
    null,
    2,
  )
  const ps = (s: string) => "'" + s.replaceAll("'", "''") + "'"
  const flags = link?.dir ? '--env ' + ps('BODYLEDGER_DATA_DIR=' + link.dir) + ' ' : ''
  const codex = 'codex mcp add bodyledger ' + flags + '-- ' + ps(link?.command || '') + ' ' + args.join(' ')
  const message =
    '请接入我这台电脑的 BodyLedger，' +
    (mode === 'full'
      ? '我授权以完整管理模式处理我指定的账本任务。批量变更先预检、备份并核对结果。'
      : writing
        ? '帮我管理饮食与身体记录。'
        : '这次只允许查询与试算，不要写入。') +
    '优先使用已配置的 MCP，核对 ledger_status 的账本标识为 ' +
    link?.ledgerId +
    '。若没有配置，可用本机程序 ' +
    link?.command +
    ' ' +
    args.join(' ') +
    (link?.dir ? '（仅此进程设置 BODYLEDGER_DATA_DIR 为 ' + link.dir + '）' : '') +
    '，先加 --status 验证，再用 --tools、--schema 工具名和 --call 工具名（标准输入为 UTF-8 JSON）。不要访问数据库或修改客户端配置。' +
    (writing ? '已明确吃过且份量清楚的先试算再记账。计划或标签不记摄入，估算和重复项先向我核实。' : '') +
    '先只告诉我连接状态和饮食日。'
  return (
    <section className="panel set-sheet agent-panel">
      <div className="set-between">
        <h3>
          <Unplug />让 Agent 帮我记
        </h3>
        {link && (
          <small>
            本机接口 v{link.version} · 账本 {link.ledgerId}
          </small>
        )}
      </div>
      {error && (
        <div className="set-between">
          <p role="alert">{error}</p>
          <button className="btn" onClick={() => connect()}>
            重新检测
          </button>
        </div>
      )}
      {!link && !error && <p>正在检查本机程序…</p>}
      {link && (
        <>
          <div className="agent-guide">
            <div>
              <strong>在 Codex 里直接说</strong>
              <p>
                {link.skill === 'custom'
                  ? '发现同名技能，为保留你的修改，未覆盖。'
                  : link.skill === 'isolated'
                    ? '当前为隔离账本，请用下方专用配置。'
                    : '安装后新开对话，说“接入我的 BodyLedger，帮我记饮食”。支持本地技能和命令执行的客户端可直接使用。'}
              </p>
              {['installed', 'absent', 'upgrade'].includes(link.skill) && (
                <small>
                  只在 ~/.agents/skills/bodyledger 添加说明。技能可调用记账工具，请仅在可信客户端使用。
                </small>
              )}
            </div>
            {['installed', 'absent', 'upgrade'].includes(link.skill) && (
              <button className="btn" disabled={loading} onClick={() => connect(link.skill !== 'installed')}>
                {link.skill === 'installed'
                  ? '移除技能'
                  : link.skill === 'upgrade'
                    ? '升级本地技能'
                    : '安装本地技能'}
              </button>
            )}
          </div>
          <div className="set-between">
            <strong>发给其他 Agent</strong>
            <div className="agent-options">
              <button aria-pressed={!writing} onClick={() => choose('read')}>
                只读试用
              </button>
              <button aria-pressed={mode === 'daily'} onClick={() => choose('daily')}>
                允许记账
              </button>
              <button aria-pressed={mode === 'full'} onClick={() => choose('full')}>
                完整管理
              </button>
            </div>
          </div>
          <div className="agent-request">
            <div>
              <p>
                {mode === 'full'
                  ? '允许管理档案、方案、照片、导入和备份，包含删除与恢复。只将此配置交给可信的本地 Agent。'
                  : writing
                    ? '发给能运行本机工具的 Agent。连接后可以说“刚吃了 150 克中粒白米饭和两个大号水煮蛋，帮我记上”。'
                    : '先检查连接和记账日期。可以查余额、做试算，写入操作保持关闭。'}
              </p>
              <details>
                <summary>查看将复制的内容</summary>
                <p>{message}</p>
              </details>
            </div>
            <button className="btn primary" onClick={() => copy(message)}>
              <Copy size={15} />
              复制接入指令
            </button>
          </div>
          <details className="set-fold">
            <summary>手动配置 MCP · Codex 命令和通用 JSON</summary>
            {[
              [codex, '复制 PowerShell 命令'],
              [config, '复制 MCP 配置'],
            ].map(([value, label]) => (
              <div key={label} className="agent-config">
                <code className="set-path">{value}</code>
                <button className="btn" onClick={() => copy(value)}>
                  {label}
                </button>
              </div>
            ))}
            <p>
              命令会注册本地服务。已有同名配置时请在客户端核对更新，换路径后需重新配置。JSON 请合并到原设置。
            </p>
          </details>
          <div className="set-privacy">
            <strong>接入前请检查客户端隐私设置</strong>
            <p>
              选项只改变生成的指令和配置，不修改已连接的工具或本地技能。客户端及所选模型可能收到查询到的健康记录。只读模式也能查看记录。
            </p>
            <p>
              日常模式仅开放记账与提醒响应。完整管理可通过「数据与备份」复查批次和回退，单笔更正可在「操作记录」核对。
            </p>
          </div>
        </>
      )}
    </section>
  )
}

export default function Settings(props: Props) {
  const [tab, choose] = useState(0)
  const { android, ask } = useDevice()
  return (
    <section className="bl-settings">
      <nav aria-label="设置分类">
        {(
          [
            [UserRound, '档案与目标'],
            [Bell, '提醒与建议'],
            [Database, '数据与备份'],
            [History, '操作记录'],
            [android ? MessageCircle : Unplug, android ? '助手设置' : 'Agent 接入'],
            [RefreshCw, '设备同步'],
          ] as const
        ).map(([Icon, text], i) => (
          <button key={text} aria-pressed={tab === i} onClick={() => choose(i)}>
            <Icon size={17} />
            {text}
          </button>
        ))}
      </nav>
      {tab === 0 && <Personal {...props} />}
      {tab === 1 && <Reminders {...props} />}
      {tab === 2 && <DataFiles {...props} />}
      {tab === 3 && <HistoryList {...props} />}
      {tab === 4 &&
        (android ? (
          <section className="panel set-sheet">
            <h3>
              <MessageCircle />
              记账助手
            </h3>
            <p>可在这里配置模型、密钥和操作权限。没有网络或密钥时，仍能使用手动记录和本地照片对比。</p>
            <p>仅在你同意后发送本次选中的照片。设备同步不包含照片和密钥。</p>
            <div className="set-actions">
              <button className="btn" onClick={() => ask('settings')}>
                模型与权限
              </button>
              <button className="btn primary" onClick={() => ask('chat')}>
                打开助手
              </button>
            </div>
          </section>
        ) : (
          <Agent {...props} />
        ))}
      {tab === 5 && <SyncSettings notify={props.notify} />}
    </section>
  )
}
