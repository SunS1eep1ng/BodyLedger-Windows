// Private, single-user mailbox. Node.js >=22.13. Keep this behind a trusted
// network / authenticated VPN and disable HTTP access logs for the /v1 route.
import { createServer } from 'node:http'
import { DatabaseSync } from 'node:sqlite'
import { resolve } from 'node:path'
import { mkdirSync } from 'node:fs'
import { homedir } from 'node:os'
import { parseArgs } from 'node:util'
const { values } = parseArgs({
  options: {
    host: { type: 'string', default: '127.0.0.1' },
    port: { type: 'string', default: '48751' },
    dir: { type: 'string', default: resolve(homedir(), '.bodyledger-relay') },
    'exit-on-stdin-close': { type: 'boolean', default: false },
  },
})
const dir = resolve(values.dir)
mkdirSync(dir, { recursive: true, mode: 0o700 })
const db = new DatabaseSync(resolve(dir, 'mailbox.sqlite3'))
db.exec(`
  PRAGMA trusted_schema=OFF;
  PRAGMA synchronous=FULL;
  PRAGMA busy_timeout=5000;
  PRAGMA max_page_count=131072;
  CREATE TABLE IF NOT EXISTS delivery(
    room TEXT, slot INTEGER, seq INTEGER, payload BLOB NOT NULL,
    PRIMARY KEY(room,slot,seq)
  );
  CREATE TABLE IF NOT EXISTS invites(
    token TEXT PRIMARY KEY, expiry INTEGER NOT NULL, payload BLOB NOT NULL
  );
`)
const claim = db.prepare('DELETE FROM invites WHERE token=? AND expiry>? RETURNING payload')
const prune = db.prepare('DELETE FROM invites WHERE expiry<=?')
const issue = db.prepare('INSERT OR IGNORE INTO invites VALUES(?,?,?)')
const find = db.prepare('SELECT payload FROM delivery WHERE room=? AND slot=? AND seq=?')
const present = db.prepare('SELECT 1 FROM delivery WHERE room=? AND slot=? AND seq=?')
const put = db.prepare('INSERT OR IGNORE INTO delivery VALUES(?,?,?,?)')
const max = 48 * 1024 * 1024
const server = createServer({ requestTimeout: 30000, headersTimeout: 10000 }, async (req, res) => {
  const end = (code, bytes) => {
    res.writeHead(code, {
      'Content-Type': 'application/octet-stream',
      'Cache-Control': 'no-store',
      'X-Content-Type-Options': 'nosniff',
    })
    res.end(bytes)
  }
  try {
    // No directory API or listing, no overwrite, delete or capability logging.
    if (req.headers.origin || req.headers['sec-fetch-site']) return end(403)
    const invite = req.url.match(/^\/v1\/invite\/([a-f0-9]{64})$/)
    const packet = req.url.match(/^\/v1\/([a-f0-9]{64})\/([01])\/([1-9]\d{0,14})$/)
    if (!invite && !packet) return end(404)
    const now = Date.now()
    prune.run(now)
    if (invite && req.method === 'POST') {
      const item = claim.get(invite[1], now)
      return item ? end(200, item.payload) : end(404)
    }
    const parts = packet && [packet[1], Number(packet[2]), Number(packet[3])]
    if (parts && req.method === 'GET') {
      const item = find.get(...parts)
      return item ? end(200, item.payload) : end(404)
    }
    if (req.method !== 'PUT') return end(405)
    if (req.headers['content-type'] !== 'application/octet-stream') return end(415)
    const size = Number(req.headers['content-length'])
    if (!(Number.isSafeInteger(size) && size >= 28 && size <= (invite ? 4096 : max))) return end(413)
    if (parts && parts[2] > 1 && !present.get(parts[0], parts[1], parts[2] - 1)) return end(422)
    const chunks = []
    let n = 0
    for await (const chunk of req) {
      n += chunk.length
      if (n > size) return end(413)
      chunks.push(chunk)
    }
    if (n !== size) return end(400)
    const body = Buffer.concat(chunks, n)
    const result = invite ? issue.run(invite[1], now + 600000, body) : put.run(...parts, body)
    end(result.changes ? 201 : 409)
  } catch {
    if (!res.headersSent) end(503)
    else res.destroy()
  }
})
server.maxConnections = 12
server.on('error', () => {
  console.error('中转服务启动失败，请检查地址和端口。')
  process.exitCode = 1
})
server.listen(Number(values.port), values.host, () => {
  console.log('http://' + values.host + ':' + server.address().port)
})
function stop() {
  server.close(() => db.close())
  server.closeAllConnections()
}
if (values['exit-on-stdin-close']) {
  process.stdin.on('end', stop)
  process.stdin.resume()
}
process.on('SIGINT', stop)
process.on('SIGTERM', stop)
