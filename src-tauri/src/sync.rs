//! Two-device encrypted replication. All network operations happen outside
//! SQLite write locks. A cursor and its applied changes commit together.
use crate::{
    files,
    storage::{self, now, s, Database, Res},
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Mutex;
use tauri::AppHandle;
use uuid::Uuid;
#[cfg(windows)]
mod local;
mod replica;
#[cfg(test)]
mod tests;
mod transport;
use transport::{mailbox, random_key, Relay, EXPIRED};

fn uuid() -> String {
    Uuid::new_v4().to_string()
}
const KEY: &str = "sync";
const RECHECK: &str = "数据或配对已变化，请重新打开同步设置";
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
struct Change {
    row: Value,
    deleted: bool,
    parents: Vec<String>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
struct Delta {
    token: String,
    device: String,
    seq: i64,
    seen: i64,
    changes: Vec<Change>,
}
#[derive(Serialize, Deserialize)]
struct Invite {
    key: String,
    host: String,
    expires: i64,
}
#[derive(Serialize, Deserialize, Clone)]
struct State {
    room: String,
    server: String,
    device: String,
    slot: u8,
    peer: Option<String>,
    issued: i64,
    sent: i64,
    received: i64,
    last: Option<String>,
    paused: bool,
    #[serde(default)]
    invitation: Option<(String, i64)>,
}
impl State {
    fn new(server: String, key: &str, peer: Option<String>) -> Self {
        Self {
            room: mailbox(key),
            server,
            device: uuid(),
            slot: u8::from(peer.is_some()),
            peer,
            issued: 0,
            sent: 0,
            received: 0,
            last: None,
            paused: false,
            invitation: None,
        }
    }
    fn load(c: &Connection) -> Res<Option<Self>> {
        let raw: Option<String> = c
            .query_row("SELECT value FROM meta WHERE key='sync'", [], |r| r.get(0))
            .optional()?;
        Ok(raw.map(|v| serde_json::from_str(&v)).transpose()?)
    }
    fn save(&self, c: &Connection) -> Res<()> {
        c.execute(
            "INSERT OR REPLACE INTO meta VALUES('sync',?)",
            [serde_json::to_string(self)?],
        )?;
        Ok(())
    }
    fn check(&self, c: &Connection) -> Res<Self> {
        Self::load(c)?
            .filter(|v| v.device == self.device && !v.paused)
            .ok_or_else(|| RECHECK.into())
    }
}

pub(crate) fn capture(c: &Connection) -> Res<()> {
    if let Some(mut state) = State::load(c)? {
        if state.paused {
            c.execute("DELETE FROM sync_dirty", [])?;
        } else {
            replica::queue(c, &mut state, Default::default())?
        }
    }
    Ok(())
}
pub(crate) fn pause_after_restore(c: &Connection) -> Res<()> {
    if let Some(mut state) = State::load(c)? {
        state.paused = true;
        state.save(c)?;
        c.execute("DELETE FROM sync_dirty", [])?;
    }
    Ok(())
}
fn status(db: &Database, detail: bool) -> Res<Value> {
    let mut c = db.connect()?;
    let tx = c.transaction()?;
    let mut result =
        json!({"paired":false,"pending":0,"conflicts":0,"paused":false,"lastSync":null});
    if detail {
        result["version"] = json!(storage::revision(&tx)?)
    }
    if let Some(state) = State::load(&tx)? {
        let n: i64 = tx.query_row("SELECT COUNT(*) FROM sync_conflicts", [], |r| r.get(0))?;
        result["paired"] = json!(true);
        result["waiting"] = json!(state.peer.is_none());
        result["pending"] = json!(state.issued - state.sent);
        result["conflicts"] = json!(n);
        result["paused"] = json!(state.paused);
        result["lastSync"] = json!(state.last);
        if detail {
            result["server"] = json!(state.server);
            result["device"] = json!(&state.device[..8]);
            result["peer"] = json!(state.peer.map(|id| id.chars().take(8).collect::<String>()));
            if !state.paused {
                result["disputes"] = json!(replica::conflicts(&tx)?)
            }
        }
    }
    Ok(result)
}
pub(crate) fn public_status(db: &Database) -> Res<Value> {
    status(db, false)
}
fn exchange(db: &Database, state: &State, key: &str) -> Res<()> {
    if state.paused {
        return Err("恢复后同步已暂停，请先核对本机账本，再使用新的配对码".into());
    }
    if state.room != mailbox(key) {
        return Err("同步密钥不匹配，请重新配对".into());
    }
    let relay = Relay::new(&state.server)?;
    let mut c = db.connect()?;
    // A second process may already have uploaded a packet. The immutable slot
    // and authenticated equality check make retries safe across CLI and GUI.
    loop {
        let st = state.check(&c)?;
        if st.sent >= st.issued {
            break;
        }
        let data: Option<String> = c
            .query_row(
                "SELECT body FROM sync_outbox WHERE seq=?",
                [st.sent + 1],
                |r| r.get(0),
            )
            .optional()?;
        let Some(data) = data else {
            if state.check(&c)?.sent > st.sent {
                continue;
            }
            return Err("待发送队列不完整，请从安全副本核对".into());
        };
        let packet: Delta = serde_json::from_str(&data)?;
        if packet.device != st.device || packet.seq != st.sent + 1 {
            return Err(RECHECK.into());
        }
        relay.post(&st, key, &packet)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut fresh = state.check(&tx)?;
        if fresh.sent == st.sent {
            tx.execute("DELETE FROM sync_outbox WHERE seq=?", [packet.seq])?;
            fresh.sent = packet.seq;
            fresh.save(&tx)?;
        }
        tx.commit()?;
    }
    loop {
        let st = state.check(&c)?;
        let Some(packet) = relay.get(&st, key, st.received + 1)? else {
            break;
        };
        if packet.seq != st.received + 1 {
            return Err("同步序号不正确".into());
        }
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut fresh = state.check(&tx)?;
        replica::receive(&tx, &mut fresh, &packet)?;
        tx.commit()?;
    }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut fresh = state.check(&tx)?;
    fresh.last = Some(now());
    fresh.save(&tx)?;
    tx.commit()?;
    Ok(())
}
fn get_key(app: Option<&AppHandle>, db: &Database) -> Res<String> {
    let key = if let Some(app) = app {
        crate::secrets::get(app, KEY)?
    } else {
        #[cfg(windows)]
        {
            crate::secrets::get_local(db, KEY)?
        }
        #[cfg(not(windows))]
        {
            let _ = db;
            None
        }
    };
    key.ok_or_else(|| "设备密钥不可用，请从本机设置重新配对".into())
}
pub(crate) fn sync_now(db: &Database, app: Option<&AppHandle>) -> Res<Value> {
    if let Some(state) = State::load(&db.connect()?)? {
        exchange(db, &state, &get_key(app, db)?)?;
    }
    public_status(db)
}

struct Pending {
    state: State,
    key: String,
    baseline: Option<Delta>,
    version: String,
    expires: i64,
    ledger: String,
}
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
fn timestamp() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Isolated partner for emulator QA. It is absent from normal releases and
/// never takes a ledger directory or a production identity from the caller.
#[cfg(all(windows, feature = "ui-qa"))]
pub fn create_qa_peer(address: &str) -> Res<Value> {
    let url = tauri::Url::parse(address)?;
    if url.scheme() != "http" || url.host_str() != Some("127.0.0.1") {
        return Err("仅允许使用 http://127.0.0.1:端口 的本地测试中转".into());
    }
    let dir = std::env::temp_dir().join(format!("BodyLedger-qa-peer-{}", uuid()));
    std::fs::create_dir(&dir)?;
    let db = Database::new(dir.join("ledger.sqlite3"))?;
    let code = create(&db, None, &json!({"version":"new","server":address}))?;
    let current = status(&db, true)?;
    Ok(
        json!({"dir":dir,"ledgerId":db.ledger_id()?,"code":code["code"],
       "device":current["device"],"expires":code["expires"]}),
    )
}

fn check_unpaired(c: &Connection, version: &str) -> Res<()> {
    if State::load(c)?.is_some() || storage::revision(c)? != version {
        return Err(RECHECK.into());
    }
    Ok(())
}
fn set_key(app: Option<&AppHandle>, db: &Database, value: Option<&str>) -> Res<()> {
    if let Some(app) = app {
        return Ok(crate::secrets::set(app, KEY, value)?);
    }
    #[cfg(windows)]
    {
        Ok(crate::secrets::set_local(db, KEY, value)?)
    }
    #[cfg(not(windows))]
    {
        let _ = db;
        Err("请从应用进行配对".into())
    }
}
fn enable(db: &Database, app: Option<&AppHandle>, mut draft: Pending) -> Res<()> {
    let mut c = db.connect()?;
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_unpaired(&tx, &draft.version)?;
    if draft.expires < timestamp() || draft.ledger != db.ledger_id()? {
        return Err(EXPIRED.into());
    }
    files::snapshot(db)?;
    replica::baseline(&tx, &mut draft.state)?;
    if let Some(baseline) = draft.baseline {
        replica::receive(&tx, &mut draft.state, &baseline)?;
    }
    set_key(app, db, Some(&draft.key))?;
    storage::touch(&tx)?;
    tx.commit()?;
    Ok(())
}
fn create(db: &Database, app: Option<&AppHandle>, p: &Value) -> Res<Value> {
    use base64::Engine;
    let relay = Relay::new(s(p, "server"))?;
    let key = random_key()?;
    let mut state = State::new(relay.server.clone(), &key, None);
    let code = random_key()?;
    let expires = timestamp() + 600;
    state.invitation = Some((mailbox(&code), expires));
    let invite = Invite {
        key: key.clone(),
        host: state.device.clone(),
        expires,
    };
    check_unpaired(&db.connect()?, s(p, "version"))?;
    // Deliver only the temporary encrypted invitation until storage succeeds.
    // The QR code is never logged or stored in a ledger backup.
    relay.invite(&code, &invite)?;
    enable(
        db,
        app,
        Pending {
            state: state.clone(),
            key: key.clone(),
            expires,
            version: s(p, "version").to_owned(),
            ledger: db.ledger_id()?,
            baseline: None,
        },
    )?;
    exchange(db, &state, &key)?;
    let url = format!("BL1 {} {code}", relay.server);
    let qr = qrcode::QrCode::new(url.as_bytes())?
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(250, 250)
        .build();
    Ok(
        json!({"code":code,"qr":format!("data:image/svg+xml;base64,{}",base64::engine::general_purpose::STANDARD.encode(qr)),"expires":expires}),
    )
}
fn preview(db: &Database, p: &Value) -> Res<Value> {
    let relay = Relay::new(s(p, "server"))?;
    check_unpaired(&db.connect()?, s(p, "version"))?;
    let invite = relay.claim(s(p, "code").trim())?;
    if invite.expires < timestamp() {
        return Err(EXPIRED.into());
    }
    let mut state = State::new(relay.server.clone(), &invite.key, Some(invite.host));
    let incoming = relay
        .get(&state, &invite.key, 1)?
        .ok_or("对方尚未完成首批发送，请重新创建配对")?;
    let mut c = db.connect()?;
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    check_unpaired(&tx, s(p, "version"))?;
    let draft = Pending {
        state: state.clone(),
        key: invite.key,
        baseline: Some(incoming.clone()),
        version: storage::revision(&tx)?,
        expires: invite.expires,
        ledger: db.ledger_id()?,
    };
    replica::baseline(&tx, &mut state)?;
    let local: i64 = tx.query_row("SELECT COUNT(*) FROM sync_heads", [], |r| r.get(0))?;
    let (accepted, held) = replica::receive(&tx, &mut state, &incoming)?;
    tx.rollback()?;
    let result = json!({"ticket":draft.state.device,"peer":incoming.device.chars().take(8).collect::<String>(),"local":local,"accepted":accepted,"held":held});
    *PENDING.lock().map_err(|_| RECHECK)? = Some(draft);
    Ok(result)
}
fn alter(db: &Database, app: Option<&AppHandle>, action: &str, p: &Value) -> Res<Value> {
    let mut c = db.connect()?;
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if s(p, "version") != storage::revision(&tx)? {
        return Err(RECHECK.into());
    }
    let mut state = State::load(&tx)?.ok_or(RECHECK)?;
    match action {
        "unlink" => {
            files::snapshot(db)?;
            tx.execute_batch("DELETE FROM meta WHERE key='sync';DELETE FROM sync_dirty;DELETE FROM sync_heads;DELETE FROM sync_conflicts;DELETE FROM sync_outbox;")?;
            storage::touch(&tx)?;
            tx.commit()?;
            set_key(app, db, None)?;
            if let Some((locator, expires)) = state.invitation {
                if state.peer.is_none()
                    && timestamp() < expires
                    && Relay::new(&state.server)?.revoke(&locator).is_err()
                {
                    // Local revocation never waits for a disconnected service.
                    // The old code cannot access any subsequent pairing.
                    let mut result = status(db, true)?;
                    result["inviteExpires"] = json!(expires);
                    return Ok(result);
                }
            }
        }
        "resolve" if !state.paused => {
            files::snapshot(db)?;
            replica::resolve(&tx, &mut state, p)?;
            tx.commit()?;
        }
        _ => return Err(RECHECK.into()),
    }
    status(db, true)
}
fn dispatch(db: &Database, app: Option<&AppHandle>, action: &str, p: Value) -> Res<Value> {
    #[cfg(windows)]
    if app.is_some() {
        match action {
            "relay.start" | "relay.stop" | "relay.options" => return local::run(db, action, &p),
            "status" => {
                let mut state = status(db, true)?;
                state["localRelay"] = local::run(db, "relay.status", &p).unwrap_or_else(
                    |e| json!({"enabled":true,"running":false,"error":e.to_string()}),
                );
                return Ok(state);
            }
            // The front-end startup/online timer uses this action. A separate
            // CLI invocation always bypasses local relay management.
            "now" => {
                if let Err(e) = local::run(db, "relay.resume", &p) {
                    let paired = State::load(&db.connect()?)?;
                    if paired.is_none()
                        || paired.as_ref().is_some_and(|st| {
                            local::run(db, "relay.status", &p).is_ok_and(|v| v["url"] == st.server)
                        })
                    {
                        return Err(e);
                    }
                }
            }
            _ => {}
        }
    }
    match action {
        "status" => status(db, true),
        "now" => sync_now(db, app),
        "create" => create(db, app, &p),
        "preview" => preview(db, &p),
        "join" => {
            let draft = PENDING
                .lock()
                .map_err(|_| RECHECK)?
                .take()
                .filter(|v| v.state.device == s(&p, "ticket"))
                .ok_or(RECHECK)?;
            enable(db, app, draft)?;
            sync_now(db, app)
        }
        "cancel" => {
            *PENDING.lock().map_err(|_| RECHECK)? = None;
            Ok(json!({}))
        }
        "unlink" | "resolve" => alter(db, app, action, &p),
        _ => Err("未知同步操作".into()),
    }
}

#[tauri::command]
pub async fn sync_ledger(
    app: AppHandle,
    db: tauri::State<'_, Database>,
    action: String,
    payload: Value,
) -> Result<Value, String> {
    let db = db.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        dispatch(&db, Some(&app), &action, payload).map_err(|e| e.to_string())
    })
    .await
    .map_err(|_| "同步任务已中断".to_owned())?
}
