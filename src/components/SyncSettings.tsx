import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { ArrowLeftRight, Check, Link2, RefreshCw, ScanLine, ShieldCheck, Unplug } from 'lucide-react'
import { pickImages } from '../platform'
import './sync.css'

type RecordView = Record<string, any>
type NetworkCard = { host: string; name: string }
type LocalRelay = {
  enabled: boolean
  running: boolean
  url?: string
  card?: NetworkCard
  error?: string
}
type Dispute = {
  id: string
  token: string
  reason: string
  local: RecordView
  remote: RecordView
  localDeleted: boolean
  remoteDeleted: boolean
}
type Status = {
  paired: boolean
  paused: boolean
  pending: number
  conflicts: number
  disputes?: Dispute[]
  version: string
  device?: string
  server?: string
  peer?: string
  lastSync?: string
  localRelay?: LocalRelay
}
type Invite = { code: string; qr: string; expires: number }
type Preview = { ticket: string; local: number; accepted: number; held: number; peer: string }
const sync = <T,>(action: string, payload = {}) => invoke<T>('sync_ledger', { action, payload })
let running: Promise<Status> | undefined
let lastError = ''
function run() {
  if (!running) {
    running = sync<Status>('now')
      .then((state) => {
        lastError = ''
        if (state.pending && !state.paused) {
          window.setTimeout(() => {
            if (!document.hidden) void run().catch(() => {})
          }, 800)
        }
        return state
      })
      .catch((e) => {
        lastError = String(e)
        throw e
      })
      .finally(() => {
        running = undefined
        window.dispatchEvent(new Event('bodyledger:sync'))
      })
  }
  return running
}

// A record written by MCP also changes the version watched by App. A short
// debounce collapses a burst of edits. A failed attempt cannot disable manual use.
export function useAutoSync(version?: string) {
  useEffect(() => {
    if (!version) return
    const attempt = () => {
      if (!document.hidden) void run().catch(() => {})
    }
    const startup = window.setTimeout(attempt, 700)
    const timer = window.setInterval(attempt, 120000)
    window.addEventListener('online', attempt)
    document.addEventListener('visibilitychange', attempt)
    return () => {
      window.clearTimeout(startup)
      window.clearInterval(timer)
      window.removeEventListener('online', attempt)
      document.removeEventListener('visibilitychange', attempt)
    }
  }, [version])
}

async function scan() {
  const [src] = await pickImages('camera')
  if (!src) return
  const { default: jsQR } = await import('jsqr')
  const img = new Image()
  img.src = src
  await img.decode()
  const canvas = document.createElement('canvas')
  const scale = Math.min(1, 1600 / Math.max(img.width, img.height))
  canvas.width = Math.round(img.width * scale)
  canvas.height = Math.round(img.height * scale)
  const ctx = canvas.getContext('2d')
  if (!ctx) throw new Error('此设备不能识别二维码，请手动输入配对码。')
  ctx.drawImage(img, 0, 0, canvas.width, canvas.height)
  const pixels = ctx.getImageData(0, 0, canvas.width, canvas.height)
  const match = jsQR(pixels.data, pixels.width, pixels.height)?.data.match(/^BL1 (\S+) ([A-Za-z0-9_-]{43})$/)
  if (!match) throw new Error('没有找到完整的 BodyLedger 配对码，请让二维码占据画面中央。')
  return { server: match[1], code: match[2] }
}

function recordLabel(r: RecordView, deleted: boolean) {
  if (deleted) return '已删除'
  const description = r.items
    ?.map((line: RecordView) => [line.food?.name, line.qty + line.unit].join(' '))
    .join('、')
  return (
    [
      r.date,
      r.time,
      r.name || r.phase,
      description,
      r.weight && r.weight + ' kg',
      r.steps != null && r.steps + ' 步',
      r.note,
    ]
      .filter(Boolean)
      .join(' · ') || '查看详情'
  )
}

export function SyncSettings({ notify }: { notify: (text: string) => void }) {
  const [status, setStatus] = useState<Status>()
  const [server, setServer] = useState('')
  const [code, setCode] = useState('')
  const [join, setJoin] = useState(false)
  const [busy, setBusy] = useState(false)
  const [invite, setInvite] = useState<Invite>()
  const [preview, setPreview] = useState<Preview>()
  const [confirm, setConfirm] = useState('')
  const [error, setError] = useState('')
  const [offline, setOffline] = useState(lastError)
  const [cards, setCards] = useState<NetworkCard[]>()
  const [host, setHost] = useState('')
  const relay = status?.localRelay
  useEffect(() => {
    if (!status?.paired && relay?.running && relay.url) {
      const url = relay.url
      setServer((last) => last || url)
    }
  }, [status?.paired, relay?.running, relay?.url])
  function refresh() {
    return sync<Status>('status')
      .then((v) => {
        setStatus(v)
        setOffline(lastError)
        if (v.peer || !v.paired) setInvite(undefined)
      })
      .catch((e) => setError(String(e)))
  }
  useEffect(() => {
    const onUpdate = () => void refresh()
    onUpdate()
    window.addEventListener('bodyledger:sync', onUpdate)
    return () => window.removeEventListener('bodyledger:sync', onUpdate)
  }, [])
  useEffect(() => {
    if (!invite) return
    const t = window.setTimeout(() => setInvite(undefined), Math.max(0, invite.expires * 1000 - Date.now()))
    return () => window.clearTimeout(t)
  }, [invite])
  async function action(fn: () => Promise<void>) {
    if (busy) return
    setBusy(true)
    setError('')
    try {
      await fn()
      setConfirm('')
    } catch (e) {
      setError(String(e))
    } finally {
      await refresh()
      setBusy(false)
    }
  }
  function choose(d: Dispute, choice: 'local' | 'remote' | 'both') {
    return action(async () => {
      await sync('resolve', { id: d.id, token: d.token, version: status?.version, choice })
      notify('已保存你的选择，另一台设备同步后会更新')
      await run()
    })
  }
  return (
    <section className="panel set-sheet ledger-sync">
      <h3>
        <ArrowLeftRight /> 双向同步
      </h3>
      {relay && (
        <div className="sync-receipt local-relay">
          <div className="local-relay-heading">
            <strong>随应用启动本机中转</strong>
            <button
              type="button"
              className="relay-switch"
              role="switch"
              aria-label="随应用启动本机中转"
              aria-checked={relay.enabled}
              aria-expanded={!relay.enabled && !!cards}
              disabled={busy || !!preview}
              onClick={() =>
                action(async () => {
                  if (relay.enabled) {
                    await sync('relay.stop')
                    if (server === relay.url) setServer('')
                    lastError = ''
                    notify('本机中转已关闭，配对和中转数据已保留')
                  } else if (cards) {
                    setCards(undefined)
                  } else {
                    const options = await sync<{ cards: NetworkCard[] }>('relay.options')
                    setHost('')
                    setCards(options.cards)
                  }
                })
              }
            >
              <span />
            </button>
          </div>
          {!relay.enabled && !cards && (
            <p>使用这台电脑转发加密记录，需要 Node.js 22.13 以上版本。也可以保持关闭，填写自己的中转地址。</p>
          )}
          {relay.enabled && (
            <>
              <p>
                {relay.running ? '运行中' : '尚未启动'} · {relay.card?.name} {relay.url}
              </p>
              <p>只在可信网络使用。退出 BodyLedger 会停止中转，最小化到托盘会继续运行。</p>
              {(relay.error || (!relay.running && offline)) && (
                <p role="alert" className="sync-error">
                  {relay.error || offline}
                </p>
              )}
              {!relay.running && (
                <div className="sync-buttons">
                  <button
                    className="btn"
                    disabled={busy}
                    onClick={() =>
                      action(async () => {
                        await run()
                      })
                    }
                  >
                    重新启动中转
                  </button>
                </div>
              )}
            </>
          )}
          {!relay.enabled && cards && (
            <>
              <label className="field">
                <span>选择手机也能访问的本机网卡</span>
                <select value={host} disabled={busy} onChange={(e) => setHost(e.target.value)}>
                  <option value="">选择地址</option>
                  {cards.map((card) => (
                    <option key={card.host} value={card.host}>
                      {card.host} · {card.host.startsWith('127.') ? '仅本机测试' : card.name}
                    </option>
                  ))}
                </select>
              </label>
              <p>
                仅在可信家庭网络启用。应用每次打开时会在选定地址监听 48751 端口，不会修改防火墙或设置 Windows
                开机自启。更换网络前请关闭。
              </p>
              <div className="sync-buttons">
                <button
                  className="btn primary"
                  disabled={busy || !host}
                  onClick={() =>
                    action(async () => {
                      const next = await sync<LocalRelay>('relay.start', { host, trusted: true })
                      if (!status?.paired && next.url) setServer(next.url)
                      setCards(undefined)
                      lastError = ''
                      notify('已启动本机中转，下次打开应用时自动运行')
                      if (status?.paired) await run()
                    })
                  }
                >
                  信任此网络并启动
                </button>
                <button className="btn" disabled={busy} onClick={() => setCards(undefined)}>
                  取消
                </button>
              </div>
            </>
          )}
        </div>
      )}
      {status && !status.paired && (
        <>
          <p>
            两台设备都能离线记账。设置中转后，应用启动、联网或回到前台时自动对账。同步包括饮食、身体数据、已保存的分析、目标、档案和提醒规则。
          </p>
          <p className="sync-tip">
            <ShieldCheck size={18} /> 原图、对话和模型密钥仅留本机。配对前会自动备份。
          </p>
          <div className="sync-buttons">
            <button
              className={join ? 'btn' : 'btn primary'}
              disabled={busy || !!preview}
              onClick={() => setJoin(false)}
            >
              创建配对
            </button>
            <button className={join ? 'btn primary' : 'btn'} disabled={busy} onClick={() => setJoin(true)}>
              加入另一台设备
            </button>
          </div>
          {join && !preview && (
            <div className="sync-buttons">
              <button
                className="btn"
                disabled={busy}
                onClick={() =>
                  action(async () => {
                    const found = await scan()
                    if (found) {
                      setServer(found.server)
                      setCode(found.code)
                    }
                  })
                }
              >
                <ScanLine size={17} /> 拍摄配对二维码
              </button>
            </div>
          )}
          <label className="field">
            <span>加密中转地址</span>
            <input
              type="url"
              autoCapitalize="none"
              placeholder="https://…"
              value={server}
              disabled={busy || !!preview}
              onChange={(e) => setServer(e.target.value)}
            />
          </label>
          {join ? (
            <label className="field">
              <span>一次性配对码</span>
              <input
                type="password"
                autoComplete="off"
                disabled={busy || !!preview}
                value={code}
                onChange={(e) => setCode(e.target.value.trim())}
              />
            </label>
          ) : (
            <p>
              需要两台设备都能连接的中转服务。使用电脑上的局域网中转时，手机与电脑需同时在线。请勿使用陌生人提供的地址。
            </p>
          )}
          {preview ? (
            <>
              <div className="sync-receipt">
                <strong>对方设备 {preview.peer}</strong>
                <p>
                  本机将发送 {preview.local} 条，接收 {preview.accepted} 条，另有 {preview.held}{' '}
                  条需核对。争议记录会留在待处理列表。
                </p>
              </div>
              <div className="sync-buttons">
                <button
                  className="btn primary"
                  disabled={busy}
                  onClick={() =>
                    action(async () => {
                      await sync('join', { ticket: preview.ticket })
                      setPreview(undefined)
                      setCode('')
                      notify('已配对并完成首次同步')
                    })
                  }
                >
                  确认配对并同步
                </button>
                <button
                  className="btn"
                  disabled={busy}
                  onClick={() =>
                    action(async () => {
                      await sync('cancel')
                      setPreview(undefined)
                      setCode('')
                    })
                  }
                >
                  放弃配对
                </button>
              </div>
            </>
          ) : (
            <div className="sync-buttons">
              <button
                className="btn primary"
                disabled={busy || !server.trim() || (join && !code)}
                onClick={() =>
                  action(async () => {
                    if (join)
                      setPreview(await sync<Preview>('preview', { code, server, version: status.version }))
                    else setInvite(await sync<Invite>('create', { server, version: status.version }))
                  })
                }
              >
                <Link2 size={17} />
                {join ? '领取配对码并核对差异' : '备份并创建配对码'}
              </button>
            </div>
          )}
        </>
      )}
      {status?.paired && (
        <>
          <div className="sync-receipt">
            <strong>
              {status.paused
                ? '恢复后已暂停'
                : !status.peer
                  ? '等待另一台设备加入'
                  : status.conflicts
                    ? '有变更需要核对'
                    : '已配对'}
            </strong>
            <p>
              本机 {status.device} {status.peer && ' · 对方 ' + status.peer}
            </p>
            <p>{status.server}</p>
            <p>上次对账 {status.lastSync ? new Date(status.lastSync).toLocaleString() : '尚未完成'}</p>
            <p>
              待发送 {status.pending} 批 · 待核对 {status.conflicts} 条
            </p>
          </div>
          {invite && !status.peer && (
            <div className="sync-invite">
              <p>
                在另一台设备选择「加入另一台设备」，拍下二维码，核对设备编号。10 分钟内有效，请勿分享给他人。
              </p>
              <img src={invite.qr} alt="一次性配对二维码" />
              <details>
                <summary>手动输入配对码</summary>
                <code>{invite.code}</code>
              </details>
            </div>
          )}
          {!invite && !status.peer && !status.paused && (
            <p>若未保存配对码或已超时，请解除配对，再重新创建。</p>
          )}
          {status.paused && (
            <p>
              已保留恢复前的待发送队列，不会用恢复后的账本覆盖另一端。核对安全副本后，解除配对并使用新码建立新的同步账本。
            </p>
          )}
          {!status.paused && (
            <div className="sync-buttons">
              <button
                className="btn primary"
                disabled={busy}
                onClick={() =>
                  action(async () => {
                    const s = await run()
                    notify(s.conflicts ? '同步完成，请核对冲突' : '已完成对账')
                  })
                }
              >
                <RefreshCw size={17} /> 立即同步
              </button>
            </div>
          )}
          {status.disputes?.map((d) => (
            <div key={d.id + d.token} className="sync-receipt">
              <strong>{d.reason}</strong>
              <p>本机 · {recordLabel(d.local, d.localDeleted)}</p>
              <p>对方 · {recordLabel(d.remote, d.remoteDeleted)}</p>
              <details>
                <summary>核对全部字段</summary>
                <pre>{JSON.stringify({ 本机: d.local, 对方: d.remote }, null, 2)}</pre>
              </details>
              {confirm === d.id ? (
                <>
                  <p>选择会同步到两台设备，操作前会自动创建安全副本。</p>
                  <div className="sync-buttons">
                    <button className="btn" disabled={busy} onClick={() => choose(d, 'local')}>
                      保留本机
                    </button>
                    <button className="btn" disabled={busy} onClick={() => choose(d, 'remote')}>
                      保留对方
                    </button>
                    {d.local.id !== d.remote.id && ['meal', 'food'].includes(d.remote.kind) && (
                      <button className="btn" disabled={busy} onClick={() => choose(d, 'both')}>
                        两条都保留
                      </button>
                    )}
                    <button className="btn" disabled={busy} onClick={() => setConfirm('')}>
                      取消
                    </button>
                  </div>
                </>
              ) : (
                <button className="btn" disabled={busy} onClick={() => setConfirm(d.id)}>
                  <Check size={16} /> 处理差异
                </button>
              )}
            </div>
          ))}
          {confirm === 'unlink' ? (
            <>
              <p>
                本机账本会保留并自动备份。解除会清除本机队列和待核对副本，已发送的密文仍在中转。重新创建配对后会换用新密钥。
              </p>
              <div className="sync-buttons">
                <button
                  className="btn"
                  disabled={busy}
                  onClick={() =>
                    action(async () => {
                      const result = await sync<{ inviteExpires?: number }>('unlink', {
                        version: status.version,
                      })
                      if (result.inviteExpires) {
                        setError(
                          '本机已解除配对，暂时无法撤回中转上的旧码。旧码在 ' +
                            new Date(result.inviteExpires * 1000).toLocaleTimeString() +
                            ' 前仍可能读取旧账本，不能访问新的配对。',
                        )
                      }
                      setCode('')
                      setPreview(undefined)
                      setInvite(undefined)
                      lastError = ''
                    })
                  }
                >
                  确认解除
                </button>
                <button className="btn" disabled={busy} onClick={() => setConfirm('')}>
                  取消
                </button>
              </div>
            </>
          ) : (
            <div className="sync-buttons">
              <button className="btn" disabled={busy} onClick={() => setConfirm('unlink')}>
                <Unplug size={16} /> 解除配对
              </button>
            </div>
          )}
        </>
      )}
      {busy && <p role="status">正在处理，请稍候…</p>}
      {(error || (status?.paired && offline)) && (
        <p className="sync-error" role="alert">
          {error || offline}
        </p>
      )}
    </section>
  )
}
