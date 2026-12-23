import { useState, useEffect } from 'react'
import { open, confirm } from '@tauri-apps/plugin-dialog'
import { FileInput, FolderOpen, History, SlidersHorizontal } from 'lucide-react'
import { api, uid, fmt, mealLabel, mealTime, type Row } from '../api'
import { useDevice } from './Device'
import { pickDocument } from '../platform'
const names: Record<string, string> = {
  meal: '饮食记录',
  food: '食物',
  measure: '身体测量',
  daily: '日常',
  target: '阶段目标',
  profile: '档案',
  photo: '照片',
  reminder: '提醒',
}
const actions: Record<string, string> = {
  add: '新增',
  merge: '补空缺',
  duplicate: '另存一条',
  conflict: '待处理',
  skip: '重复',
  keep: '保留',
  overwrite: '覆盖',
}
const title = (r: Row) =>
  [
    r.date,
    r.brand,
    r.kind === 'meal' ? mealLabel(r) : r.name || r.phase || r.pose || r.clock || r.code,
    r.weight != null ? r.weight + ' kg' : '',
    r.id.slice(0, 10),
  ]
    .filter(Boolean)
    .join(' · ')
const ref = (r: Row) => ({ id: r.id, rev: r.rev })
const ask = (message: string) =>
  confirm(message, { title: '请核对变更', kind: 'warning', okLabel: '确认执行', cancelLabel: '返回' })
type Obj = Record<string, any>
export function Management({
  version,
  audit,
  refresh,
  notify,
  restoreBackup,
}: {
  version: string
  audit: number
  refresh: () => Promise<void>
  notify: (s: string) => void
  restoreBackup?: (path: string) => () => Promise<void>
}) {
  const { android } = useDevice()
  const [format, setFormat] = useState('markdown')
  const [paths, setPaths] = useState<Obj>({})
  const [text, setText] = useState('')
  const [strategy, setStrategy] = useState('safe')
  const [choices, choose] = useState<Record<number, Obj>>({})
  const [preview, show] = useState<Obj>()
  const [dirty, mark] = useState(false)
  const [busy, wait] = useState(false)
  const [error, fail] = useState('')
  const [history, list] = useState<Obj[]>([])
  const [page, setPage] = useState(0)
  const [backups, files] = useState<Obj[]>([])
  const [kind, setKind] = useState('meal')
  const [deleted, bin] = useState(false)
  const [rows, load] = useState<Row[]>([])
  const [offset, scroll] = useState(0)
  const [count, total] = useState(0)
  const [selected, pick] = useState('')
  const [other, pair] = useState('')
  const [date, move] = useState('')
  const [time, setTime] = useState('')
  const [indices, split] = useState<number[]>([])
  const [operations, edit] = useState('[]')
  const [review, view] = useState<Obj>()
  const [check, inspect] = useState<Obj>()
  const report = preview?.report
  const selectedRow = rows.find((r) => r.id === selected)
  const second = rows.find((r) => r.id === other)
  const reset = () => {
    show(undefined)
    choose({})
    mark(false)
  }
  const run = (fn: () => Promise<void>) => async () => {
    if (busy) return
    wait(true)
    fail('')
    try {
      await fn()
    } catch (e) {
      fail(String(e))
      notify(String(e))
    } finally {
      wait(false)
    }
  }
  useEffect(() => {
    let live = true
    Promise.all([api('import.history', { limit: 11, offset: page * 10 }), api('backup.list')])
      .then(([h, b]) => {
        if (live) {
          list(h.batches)
          files(b.backups)
        }
      })
      .catch((e) => {
        if (live) fail(String(e))
      })
    return () => {
      live = false
    }
  }, [version, page, audit])
  useEffect(() => {
    let live = true
    pick('')
    pair('')
    split([])
    inspect(undefined)
    api('manage.records', { kind, deleted, limit: 500, offset })
      .then((v) => {
        if (live) {
          load(v.records)
          total(v.count)
        }
      })
      .catch((e) => {
        if (live) fail(String(e))
      })
    return () => {
      live = false
    }
  }, [version, kind, deleted, offset])
  const selectFile = (key: string, ext: string) =>
    run(async () => {
      const path = android
        ? await pickDocument(ext)
        : await open({
            filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
            multiple: false,
            directory: false,
          })
      if (path) {
        reset()
        setPaths({ ...paths, [key]: path })
        setText('')
      }
    })
  const input = () => ({
    format,
    ...(format === 'markdown'
      ? { log: paths.log, library: paths.library }
      : text.trim()
        ? { text }
        : { path: paths[format] }),
    strategy,
    resolutions: Object.values(choices),
  })
  const validate = run(async () => {
    const v = await api('import.preview', input())
    show(v)
    mark(false)
  })
  const commit = run(async () => {
    if (
      !preview ||
      !report ||
      !(await ask('将新增 ' + report.added + ' 条、更新 ' + report.updated + ' 条。系统会在写入前自动备份。'))
    )
      return
    const r = await api('import.commit', {
      ...input(),
      batch: preview.batch,
      version: preview.version,
      confirmed: true,
      requestId: uid(),
    })
    notify('已新增 ' + r.added + ' 条、更新 ' + r.updated + ' 条，跳过重复 ' + r.duplicates + ' 条')
    reset()
    setPage(0)
    await refresh()
  })
  const rollback = (batch: string) =>
    run(async () => {
      if (!(await ask('回退此批次并保留安全副本。已被修改或引用的新增记录会阻止回退。'))) return
      const r = await api('import.undo', { batch, version, confirmed: true, requestId: uid() })
      notify('已移除 ' + r.removed + ' 条，恢复 ' + r.restored + ' 条')
      reset()
      await refresh()
    })
  const draft = (ops: Obj[]) => {
    edit(JSON.stringify(ops, null, 2))
    view(undefined)
  }
  const append = (op: Obj) => {
    try {
      draft([...JSON.parse(operations), op])
    } catch {
      fail('操作列表需为 JSON 数组')
    }
  }
  const trial = run(async () =>
    view(await api('batch.preview', { operations: JSON.parse(operations), version })),
  )
  const submit = run(async () => {
    if (!review || !(await ask('将提交 ' + review.results.length + ' 项操作，并保留操作前的完整备份。')))
      return
    await api('batch.commit', {
      operations: JSON.parse(operations),
      batch: review.batch,
      version: review.version,
      confirmed: true,
      requestId: uid(),
    })
    draft([])
    setPage(0)
    notify('批量修改已保存')
    await refresh()
  })
  return (
    <div className="manage-sections">
      {error && (
        <p role="alert" className="set-notice set-danger">
          {error}
        </p>
      )}
      <section className="panel set-sheet" aria-busy={busy}>
        <div className="set-between">
          <h3>
            <FileInput />
            导入与补记
          </h3>
          <select
            aria-label="导入格式"
            value={format}
            onChange={(e) => {
              setFormat(e.target.value)
              setText('')
              reset()
            }}
          >
            {['markdown', 'json', 'csv'].map((f) => (
              <option key={f} value={f}>
                {f.toUpperCase()}
              </option>
            ))}
          </select>
        </div>
        <p>可分多次导入，原文件只读。先核对重复项与营养差异，提交前自动备份。</p>
        {(format === 'markdown' ? ['log', 'library'] : [format]).map((key) => (
          <div key={key} className="set-pick">
            <span>{key === 'log' ? '追踪档案' : key === 'library' ? '食物库' : '数据文件'}</span>
            <span title={paths[key]}>
              {(android ? paths[key]?.split('/').at(-1) : paths[key]) ||
                (key === 'log'
                  ? '减脂与体成分追踪.md'
                  : key === 'library'
                    ? '食物库.md'
                    : '选择文件或直接粘贴内容')}
            </span>
            <button
              className="btn"
              disabled={busy}
              onClick={selectFile(key, format === 'markdown' ? 'md' : format)}
            >
              <FolderOpen size={16} />
              选择文件
            </button>
          </div>
        ))}
        {format !== 'markdown' && (
          <textarea
            aria-label="导入正文"
            rows={4}
            value={text}
            placeholder={
              format === 'json' ? '粘贴带 kind 的记录数组或导出的 JSON' : '首行填写列名，如 kind,date,weight'
            }
            onChange={(e) => {
              setText(e.target.value)
              setPaths({ ...paths, [format]: '' })
              reset()
            }}
          />
        )}
        <div className="set-between">
          <select
            aria-label="导入策略"
            value={strategy}
            onChange={(e) => {
              setStrategy(e.target.value)
              reset()
            }}
          >
            <option value="safe">自动去重，逐项核对冲突</option>
            <option value="missing">仅新增，保留已有记录</option>
            <option value="merge">保留已有值，只补空缺</option>
          </select>
          <button
            className="btn primary"
            disabled={
              busy || (format === 'markdown' ? !paths.log || !paths.library : !paths[format] && !text.trim())
            }
            onClick={validate}
          >
            {preview ? '重新预检' : '开始预检'}
          </button>
        </div>
        {report && (
          <div className="set-report">
            <strong>
              {dirty || version !== preview?.version ? '内容已变，请重新预检' : '预检完成 · 尚未写入'}
            </strong>
            <div className="set-counts">
              {Object.entries({
                新增: report.added,
                更新: report.updated,
                重复: report.duplicates,
                保留: report.kept,
                冲突: report.conflicts,
                缺失字段: report.missing.length,
                无法识别: report.unrecognized.length,
                食物: report.foods,
                饮食记录: report.meals,
                明细: report.items,
                身体测量: report.measures,
                档案: report.profiles,
                目标: report.targets,
              }).map(([k, n]) => (
                <span key={k} hidden={n == null}>
                  {k} <b>{n}</b>
                </span>
              ))}
            </div>
            {report.warnings.map((w: string, i: number) => (
              <p key={i}>{w}</p>
            ))}
            {report.unrecognized.map((w: Obj, i: number) => (
              <p key={i} className="set-danger">
                来源 {w.index} · {w.reason}
              </p>
            ))}
            {report.missing.length > 0 && (
              <details>
                <summary>缺失字段</summary>
                {report.missing.map((w: Obj, i: number) => (
                  <p key={i}>
                    来源 {w.index} · {w.field}
                  </p>
                ))}
              </details>
            )}
            {report.nutrition.map((d: Obj) => (
              <p key={d.date}>
                {d.date}　{fmt(d.before.kcal, 2)} → {fmt(d.after.kcal, 2)} kcal{' '}
                {d.expected &&
                  ' · 与原表差值（热量 / 蛋白 / 脂肪 / 碳水） ' +
                    ['kcal', 'protein', 'fat', 'carbs'].map((k) => fmt(d.difference[k], 2)).join(' / ')}
              </p>
            ))}
            {preview?.changes
              .filter((r: Obj) => r.action !== 'add')
              .map((r: Obj) => (
                <details key={r.index} className="manage-choice" open={r.action === 'conflict'}>
                  <summary>
                    #{r.index} · {names[r.kind]} {r.date} {r.time || r.name || r.sourceId} ·{' '}
                    {actions[r.action]}
                  </summary>
                  {r.reason && <p>{r.reason}</p>}
                  {r.differences &&
                    Object.entries(r.differences as Record<string, Obj>).map(([field, d]) => (
                      <p key={field}>
                        <strong>
                          {(
                            {
                              steps: '步数',
                              sleep: '夜间睡眠',
                              nap: '补觉',
                              weight: '体重',
                              note: '备注',
                              items: '明细',
                              name: '名称',
                              include: '计入均值',
                              morning: '晨重',
                              training: '力量训练',
                              cardio: '有氧',
                              kcal: '热量',
                              protein: '蛋白质',
                              fat: '脂肪',
                              carbs: '碳水',
                            } as Record<string, string>
                          )[field] || field}
                        </strong>
                        {typeof d.incoming === 'object' ? (
                          <code style={{ display: 'block', whiteSpace: 'pre-wrap' }}>
                            {JSON.stringify(d, null, 2)}
                          </code>
                        ) : (
                          '　已有 ' + (d.existing ?? '—') + '　→　导入 ' + d.incoming
                        )}
                      </p>
                    ))}
                  {r.candidates && (
                    <select
                      aria-label="匹配记录"
                      value={choices[r.index]?.id || ''}
                      onChange={(e) => {
                        mark(true)
                        choose({
                          ...choices,
                          [r.index]: { ...choices[r.index], index: r.index, id: e.target.value },
                        })
                      }}
                    >
                      <option value="">选择目标</option>
                      {r.candidates.map((id: string) => (
                        <option key={id}>{id}</option>
                      ))}
                    </select>
                  )}
                  <select
                    aria-label="处理方式"
                    value={choices[r.index]?.action || ''}
                    onChange={(e) => {
                      mark(true)
                      const next = { ...choices }
                      if (e.target.value)
                        next[r.index] = { ...next[r.index], index: r.index, action: e.target.value }
                      else delete next[r.index]
                      choose(next)
                    }}
                  >
                    <option value="">按导入策略</option>
                    <option value="keep">保留已有</option>
                    <option value="merge">只补空缺</option>
                    <option value="overwrite">用来源覆盖</option>
                    {['food', 'meal', 'measure', 'reminder'].includes(r.kind) && (
                      <option value="duplicate">明确另存一条</option>
                    )}
                  </select>
                </details>
              ))}
            <div className="set-actions">
              <button
                className="btn primary"
                disabled={
                  busy ||
                  dirty ||
                  !preview?.canCommit ||
                  version !== preview?.version ||
                  report.added + report.updated === 0
                }
                onClick={commit}
              >
                确认导入
              </button>
            </div>
          </div>
        )}
      </section>
      <section className="panel set-sheet">
        <h3>
          <History />
          批次与安全副本
        </h3>
        {!history.length && <p>还没有导入或批量修改记录</p>}
        {history.slice(0, 10).map((h) => (
          <div className="set-between" key={h.batch}>
            <details>
              <summary>
                {new Date(h.at).toLocaleString()} · {h.type === 'import' ? '导入' : '批量修改'} ·{' '}
                {h.batch.slice(0, 8)}
              </summary>
              <pre>{JSON.stringify(h.report, null, 2)}</pre>
            </details>
            {h.status === 'active' ? (
              <button className="btn" disabled={busy} onClick={rollback(h.batch)}>
                回退批次
              </button>
            ) : (
              <span>已回退</span>
            )}
          </div>
        ))}
        {(page > 0 || history.length > 10) && (
          <div className="set-actions">
            <button disabled={!page} onClick={() => setPage(page - 1)}>
              上一页
            </button>
            <button disabled={history.length <= 10} onClick={() => setPage(page + 1)}>
              下一页
            </button>
          </div>
        )}
        <details className="set-fold">
          <summary>备份文件 · {backups.length}</summary>
          {backups.map((b) => (
            <div className="set-path" key={b.path}>
              {new Date(b.modifiedMs).toLocaleString()}　{android ? b.path.split('/').at(-1) : b.path}
              {restoreBackup && (
                <button className="text-btn" disabled={busy} onClick={restoreBackup(b.path)}>
                  从这份备份恢复
                </button>
              )}
            </div>
          ))}
        </details>
      </section>
      <section className="panel set-sheet">
        <div className="set-between">
          <h3>
            <SlidersHorizontal />
            记录管理
          </h3>
          <button className="btn" disabled={busy} onClick={run(async () => inspect(await api('integrity')))}>
            检查数据
          </button>
        </div>
        {check && (
          <div className="set-report">
            <strong>
              {check.consistent ? '一致性检查通过' : '发现 ' + check.issues.length + ' 项异常'} ·{' '}
              {check.duplicates.length} 组疑似重复
            </strong>
            <details>
              <summary>查看记录与修复建议</summary>
              <pre>{JSON.stringify(check, null, 2)}</pre>
            </details>
            {!!check.repairPreview.length && (
              <button className="btn" onClick={() => draft(check.repairPreview)}>
                载入修复建议
              </button>
            )}
          </div>
        )}
        <div className="set-actions">
          <select
            aria-label="记录类别"
            value={kind}
            onChange={(e) => {
              setKind(e.target.value)
              scroll(0)
            }}
          >
            {Object.entries(names).map(([k, v]) => (
              <option key={k} value={k}>
                {v}
              </option>
            ))}
          </select>
          <select
            aria-label="记录状态"
            value={deleted ? 'deleted' : 'active'}
            onChange={(e) => {
              bin(e.target.value === 'deleted')
              scroll(0)
            }}
          >
            <option value="active">当前记录</option>
            <option value="deleted">已删除</option>
          </select>
          <select
            aria-label="选择记录"
            value={selected}
            onChange={(e) => {
              pick(e.target.value)
              pair('')
              split([])
              const row = rows.find((r) => r.id === e.target.value)
              move(row?.date || '')
              setTime(row?.kind === 'meal' ? mealTime(row) : '')
            }}
          >
            <option value="">选择记录 · 共 {count} 条</option>
            {rows
              .filter((r) => r.id !== 'default')
              .map((r) => (
                <option key={r.id} value={r.id}>
                  {title(r)}
                </option>
              ))}
          </select>
          {count > 500 && (
            <>
              <button disabled={!offset} onClick={() => scroll(offset - 500)}>
                上页
              </button>
              <button disabled={offset + 500 >= count} onClick={() => scroll(offset + 500)}>
                下页
              </button>
            </>
          )}
        </div>
        {selectedRow && (
          <>
            <details>
              <summary>查看完整记录</summary>
              <pre>{JSON.stringify(selectedRow, null, 2)}</pre>
            </details>
            <div className="set-actions">
              {deleted ? (
                <button className="btn" onClick={() => append({ action: 'restore', ...ref(selectedRow) })}>
                  恢复记录
                </button>
              ) : (
                <>
                  <button
                    className="btn"
                    onClick={() => append({ action: 'delete', kind, value: ref(selectedRow) })}
                  >
                    删除记录
                  </button>
                  {selectedRow.rev > 0 && (
                    <button className="btn" onClick={() => append({ action: 'undo', ...ref(selectedRow) })}>
                      撤销上次修改
                    </button>
                  )}
                  {['food', 'meal'].includes(kind) && (
                    <>
                      <select aria-label="并入记录" value={other} onChange={(e) => pair(e.target.value)}>
                        <option value="">选择要并入的另一条记录</option>
                        {rows
                          .filter((r) => r.id !== selected)
                          .map((r) => (
                            <option key={r.id} value={r.id}>
                              {title(r)}
                            </option>
                          ))}
                      </select>
                      <button
                        className="btn"
                        disabled={!second}
                        onClick={() =>
                          second &&
                          append({
                            action: kind === 'meal' ? 'mergeMeals' : 'mergeFoods',
                            ...ref(selectedRow),
                            other: ref(second),
                          })
                        }
                      >
                        合并到所选记录
                      </button>
                    </>
                  )}
                </>
              )}
            </div>
            {!deleted && kind === 'meal' && (
              <>
                <div className="set-actions">
                  <input
                    aria-label="目标日期"
                    type="date"
                    value={date}
                    onChange={(e) => move(e.target.value)}
                  />
                  <input
                    aria-label="目标时间"
                    type="time"
                    value={time}
                    onChange={(e) => setTime(e.target.value)}
                  />
                  <button
                    className="btn"
                    disabled={!date}
                    onClick={() =>
                      append({ action: 'move', ...ref(selectedRow), date, time: time || undefined })
                    }
                  >
                    移动记录
                  </button>
                </div>
                <div className="set-actions">
                  {selectedRow.items.map((line: Obj, i: number) => (
                    <label key={i}>
                      <input
                        type="checkbox"
                        checked={indices.includes(i)}
                        onChange={(e) =>
                          split(e.target.checked ? [...indices, i] : indices.filter((j) => j !== i))
                        }
                      />
                      {line.food.name} {line.qty}
                      {line.unit}
                    </label>
                  ))}
                  <button
                    className="btn"
                    disabled={!date || !indices.length || indices.length === selectedRow.items.length}
                    onClick={() =>
                      append({ action: 'split', ...ref(selectedRow), time: time || undefined, date, indices })
                    }
                  >
                    拆出勾选项
                  </button>
                </div>
              </>
            )}
          </>
        )}
        <p>操作先加入下方清单。也可直接编辑 JSON 数组，试算后再决定是否提交。</p>
        <textarea
          aria-label="批量操作"
          rows={5}
          value={operations}
          onChange={(e) => {
            edit(e.target.value)
            view(undefined)
          }}
        />
        <div className="set-actions">
          <button className="set-link" onClick={() => draft([])}>
            清空清单
          </button>
          <button className="btn" disabled={busy || operations === '[]'} onClick={trial}>
            预览变更
          </button>
        </div>
        {review && (
          <div className="set-report">
            <strong>
              共 {review.results.length} 项操作 ·{' '}
              {review.version !== version ? '账本已变化，请重新预览' : '尚未写入'}
            </strong>
            {review.days.map((d: Obj) => (
              <p key={d.date}>
                {d.date} · {fmt(d.total.kcal, 2)} kcal
              </p>
            ))}
            <details>
              <summary>查看预览明细</summary>
              <pre>{JSON.stringify(review.results, null, 2)}</pre>
            </details>
            <button className="btn primary" disabled={busy || version !== review.version} onClick={submit}>
              提交批量修改
            </button>
          </div>
        )}
      </section>
    </div>
  )
}
