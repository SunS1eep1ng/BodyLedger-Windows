//! Optional Windows-only private relay. This module is only reached through
//! the local WebView. Starting CLI/MCP never starts a listener.
use super::*;
use std::{
    ffi::OsString,
    fs,
    io::{BufRead, BufReader, ErrorKind},
    net::Ipv4Addr,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

const SCRIPT: &str = include_str!("../../../relay/bodyledger-relay.mjs");
const INSPECT: &str = r#"
import { networkInterfaces } from 'node:os'
const cards = Object.entries(networkInterfaces()).flatMap(([name, items]) =>
  items.filter(item => item.family === 'IPv4').map(item => ({name, host:item.address})))
console.log(JSON.stringify([process.versions.node,cards]))
"#;
const NO_NODE: &str =
    "请先在 Windows 的 Program Files 安装 Node.js 22.13 或更高版本，推荐 24。仍可使用外部中转。";
const MISSING: &str = "所选的本机地址当前不可用。请连接原可信网络，或关闭本机中转后重新选择地址。";
const FAILED: &str = "本机中转启动失败。请检查 Node.js 版本、网络地址、数据目录和端口占用。";
const PORT: u16 = 48751;
const NO_WINDOW: u32 = 0x08000000;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
struct Card {
    name: String,
    host: Ipv4Addr,
}

struct Running {
    child: Child,
    owner: PathBuf,
    card: Card,
}
impl Drop for Running {
    fn drop(&mut self) {
        // EOF signals normal shutdown. Never kill a process merely because it
        // owns the expected port, only the exact child returned from spawn.
        drop(self.child.stdin.take());
        for _ in 0..40 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(25));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
static LIVE: Mutex<Option<Running>> = Mutex::new(None);

fn node_path() -> Res<PathBuf> {
    // CSIDL_PROGRAM_FILES from the shell, not the caller's PATH, working
    // directory, or an override in the ProgramFiles environment variable.
    #[link(name = "shell32")]
    extern "system" {
        fn SHGetFolderPathW(
            hwnd: isize,
            csidl: i32,
            token: isize,
            flags: u32,
            out: *mut u16,
        ) -> i32;
    }
    for csidl in [0x26, 0x2a] {
        let mut buf = [0_u16; 260];
        // SAFETY: SHGetFolderPathW accepts null handles and writes a terminated
        // string into a caller-owned MAX_PATH UTF-16 buffer on success.
        if unsafe { SHGetFolderPathW(0, csidl, 0, 0, buf.as_mut_ptr()) } != 0 {
            continue;
        }
        let end = buf.iter().position(|&ch| ch == 0).unwrap_or(buf.len());
        let root = PathBuf::from(OsString::from_wide(&buf[..end]));
        if !root.is_absolute() {
            continue;
        }
        let Ok(root) = root.canonicalize() else {
            continue;
        };
        let Ok(node) = root.join("nodejs").join("node.exe").canonicalize() else {
            continue;
        };
        if node.starts_with(&root) && node.is_file() {
            return Ok(node);
        }
    }
    Err(NO_NODE.into())
}
fn node(script: &str) -> Res<Command> {
    let exe = node_path()?;
    let mut command = Command::new(&exe);
    command
        .creation_flags(NO_WINDOW)
        .current_dir(exe.parent().ok_or(NO_NODE)?)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .args([
            "--no-warnings",
            "--input-type=module",
            "--eval",
            script,
            "--",
        ]);
    // In particular do not inherit NODE_OPTIONS, NODE_PATH, or model secrets.
    for name in ["SystemRoot", "WINDIR", "TEMP", "TMP", "USERPROFILE"] {
        if let Some(val) = std::env::var_os(name) {
            command.env(name, val);
        }
    }
    Ok(command)
}
fn cards() -> Res<Vec<Card>> {
    let info = node(INSPECT)?.output().map_err(|_| NO_NODE)?;
    if !info.status.success() {
        return Err(NO_NODE.into());
    }
    let (version, mut items): (String, Vec<Card>) =
        serde_json::from_slice(&info.stdout).map_err(|_| NO_NODE)?;
    let mut versions = version
        .split('.')
        .map(|v| v.parse::<u32>().unwrap_or_default());
    let version = (
        versions.next().unwrap_or_default(),
        versions.next().unwrap_or_default(),
    );
    if version < (22, 13) || ((23, 0)..(23, 4)).contains(&version) {
        return Err(NO_NODE.into());
    }
    items.retain(|c| c.host.is_private() || c.host.is_loopback());
    items.sort_by_key(|c| (c.host.is_loopback(), c.host));
    items.dedup_by_key(|c| c.host);
    Ok(items)
}

fn config(db: &Database) -> PathBuf {
    db.path.with_file_name("relay-local.json")
}
fn configured(db: &Database) -> Res<Option<Card>> {
    match fs::read(config(db)) {
        Ok(bytes) => Ok(Some(
            serde_json::from_slice(&bytes).map_err(|_| "本机中转设置异常，请关闭后重新启用")?,
        )),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err("无法读取本机中转设置".into()),
    }
}
fn alive(live: &mut Option<Running>, db: &Database) -> Res<bool> {
    let Some(child) = live else { return Ok(false) };
    if child.owner != db.path {
        return Err("本机中转正用于不同的账本".into());
    }
    if child.child.try_wait()?.is_some() {
        *live = None;
        return Ok(false);
    }
    Ok(true)
}
fn endpoint(card: &Card, port: u16) -> String {
    format!("http://{}:{port}", card.host)
}
fn start(owner: &Path, card: Card, port: u16) -> Res<Running> {
    let dir = owner.with_file_name("private-relay");
    if !dir.is_absolute() {
        return Err("中转需要绝对数据目录".into());
    }
    let mut child = node(SCRIPT)?
        .args([
            "--exit-on-stdin-close",
            "--host",
            &card.host.to_string(),
            "--port",
            &port.to_string(),
            "--dir",
        ])
        .arg(dir)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|_| FAILED)?;
    let stdout = child.stdout.take().ok_or(FAILED)?;
    let service = Running {
        child,
        owner: owner.to_owned(),
        card,
    };
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut line = String::new();
        if BufReader::new(stdout).read_line(&mut line).is_ok() {
            let _ = tx.send(line);
        }
    });
    if rx
        .recv_timeout(Duration::from_secs(6))
        .map_err(|_| FAILED)?
        .trim()
        != endpoint(&service.card, port)
    {
        return Err(FAILED.into());
    }
    Ok(service)
}
fn manage(db: &Database, action: &str, p: &Value, port: u16) -> Res<Value> {
    if action == "relay.options" {
        return Ok(json!({"cards":cards()?}));
    }
    let mut live = LIVE.lock().map_err(|_| FAILED)?;
    let running = alive(&mut live, db)?;
    if action == "relay.stop" {
        *live = None;
        if let Err(e) = fs::remove_file(config(db)) {
            if e.kind() != ErrorKind::NotFound {
                return Err("中转已停，但无法清除随应用启动的设置".into());
            }
        }
        return Ok(json!({"enabled":false,"running":false}));
    }
    let mut choice = configured(db)?;
    match action {
        "relay.start" => {
            if p["trusted"] != true {
                return Err("请先确认使用可信的私有网络".into());
            }
            let host = s(p, "host").parse::<Ipv4Addr>().map_err(|_| MISSING)?;
            if !host.is_private() && !host.is_loopback() {
                return Err(MISSING.into());
            }
            let card = cards()?
                .into_iter()
                .find(|v| v.host == host)
                .ok_or(MISSING)?;
            if choice.as_ref().is_some_and(|old| old != &card) {
                return Err("请先关闭原来的本机中转，再选择新地址".into());
            }
            if let Some(st) = State::load(&db.connect()?)? {
                if st.server != endpoint(&card, port)
                    || !db
                        .path
                        .with_file_name("private-relay")
                        .join("mailbox.sqlite3")
                        .is_file()
                {
                    return Err("已配对的账本使用另一中转，切换前请先核对队列并解除配对。".into());
                }
            }
            if !running {
                let service = start(&db.path, card.clone(), port)?;
                let temp = config(db).with_extension(format!("{}.tmp", uuid()));
                fs::write(&temp, serde_json::to_vec(&card)?)?;
                fs::rename(temp, config(db))?;
                *live = Some(service);
            }
            choice = Some(card);
        }
        "relay.resume" => {
            if let Some(card) = choice.as_ref() {
                if !running {
                    if !cards()?.contains(card) {
                        return Err(MISSING.into());
                    }
                    *live = Some(start(&db.path, card.clone(), port)?);
                }
            }
        }
        "relay.status" => {}
        _ => return Err("未知本机中转操作".into()),
    }
    Ok(match choice {
        Some(card) => {
            json!({"enabled":true,"running":alive(&mut live,db)?,"url":endpoint(&card,port),"card":card})
        }
        None => json!({"enabled":false,"running":false}),
    })
}
pub(super) fn run(db: &Database, action: &str, p: &Value) -> Res<Value> {
    manage(db, action, p, PORT)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_windows_relay_never_binds_by_default_or_accepts_wildcards() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::new(dir.path().join("ledger.sqlite3")).unwrap();
        for action in ["relay.status", "relay.resume"] {
            assert_eq!(run(&db, action, &json!({})).unwrap()["enabled"], false);
        }
        assert!(!config(&db).exists());
        assert!(!db.path.with_file_name("private-relay").exists());
        for bad in [
            "0.0.0.0",
            "8.8.8.8",
            "::",
            "localhost",
            "127.0.0.1:999",
            "--host",
        ] {
            assert!(run(&db, "relay.start", &json!({"host":bad,"trusted":true})).is_err());
        }
        assert!(run(&db, "relay.start", &json!({"host":"127.0.0.1"})).is_err());
        let assigned = cards().unwrap();
        let unassigned = (2..=254)
            .map(|v| Ipv4Addr::new(127, 0, 0, v))
            .find(|ip| !assigned.iter().any(|card| card.host == *ip))
            .unwrap();
        assert!(run(
            &db,
            "relay.start",
            &json!({"host":unassigned,"trusted":true})
        )
        .is_err());
        assert!(dispatch(
            &db,
            None,
            "relay.start",
            json!({"host":"127.0.0.1","trusted":true})
        )
        .is_err());
        assert!(!config(&db).exists());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let params = json!({"host":"127.0.0.1","trusted":true});
        assert!(manage(&db, "relay.start", &params, port).is_err());
        assert!(!config(&db).exists());
        drop(listener);
        let initial = manage(&db, "relay.start", &params, port).unwrap();
        assert_eq!(initial["running"], true);
        let relay = Relay::new(s(&initial, "url")).unwrap();
        let code = random_key().unwrap();
        let key = random_key().unwrap();
        relay
            .invite(
                &code,
                &Invite {
                    key: key.clone(),
                    host: uuid(),
                    expires: timestamp() + 600,
                },
            )
            .unwrap();
        // Dropping the parent pipe simulates an exit. A fresh start must keep
        // the original mailbox, and an explicit stop must clear the preference.
        let mut service = LIVE.lock().unwrap().take().unwrap();
        drop(service.child.stdin.take());
        let finished = (0..100).any(|_| {
            thread::sleep(Duration::from_millis(25));
            service
                .child
                .try_wait()
                .unwrap()
                .is_some_and(|code| code.success())
        });
        assert!(
            finished,
            "the relay must exit by itself when the parent pipe closes"
        );
        drop(service);
        assert_eq!(
            manage(&db, "relay.status", &json!({}), port).unwrap()["running"],
            false
        );
        let resumed = manage(&db, "relay.resume", &json!({}), port).unwrap();
        assert_eq!(resumed["running"], true);
        assert_eq!(relay.claim(&code).unwrap().key, key);
        assert_eq!(
            manage(&db, "relay.stop", &json!({}), port).unwrap()["enabled"],
            false
        );
        assert!(!config(&db).exists());
        assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
    }
}
