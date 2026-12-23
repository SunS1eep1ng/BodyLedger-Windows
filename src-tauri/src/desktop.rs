//! Device-local preferences shared by the WebView and authorized clients.
//! The live meta table survives backup restoration. Old tray.setting files are
//! read only until this device receives its first explicit preference change.
use crate::storage::{now, revision, s, Database, Res};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

impl Database {
    pub fn notifications_enabled(&self) -> bool {
        !cfg!(any(test, debug_assertions, feature = "ui-qa"))
            && std::env::var_os("BODYLEDGER_DATA_DIR").is_none()
            && dirs::data_local_dir()
                .is_some_and(|dir| self.path == dir.join("BodyLedger").join("ledger.sqlite3"))
    }
}

fn tray_setting(db: &Database, c: &Connection) -> Res<bool> {
    let setting: Option<String> = c
        .query_row("SELECT value FROM meta WHERE key='desktop.tray'", [], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(match setting {
        Some(v) => v == "on",
        None => std::fs::read_to_string(db.path.with_file_name("tray.setting"))
            .is_ok_and(|v| v.trim() == "on"),
    })
}

pub(crate) fn run(
    db: &Database,
    c: &Connection,
    action: &str,
    p: &Value,
    actor: &str,
) -> Res<Value> {
    let suppressed = !db.notifications_enabled();
    let mut result = json!({"tray":tray_setting(db,c)?, "version":revision(c)?,
        "notificationsSuppressed":suppressed});
    if action == "desktop.preferences" {
        return Ok(result);
    }
    if action != "desktop.update" || !matches!(actor, "desktop" | "manager") {
        return Err("无此权限".into());
    }
    if p["confirmed"] != true || s(p, "version").is_empty() || s(p, "requestId").len() < 8 {
        return Err("需要 confirmed=true、version 和唯一 requestId".into());
    }
    if p.as_object().is_none_or(|map| {
        map.keys().any(|key| {
            !matches!(
                key.as_str(),
                "tray" | "testNotification" | "confirmed" | "version" | "requestId"
            )
        })
    }) {
        return Err("不支持自定义通知内容或其他桌面参数".into());
    }
    let event = match (&p["tray"], &p["testNotification"]) {
        (Value::Bool(enabled), Value::Null) => {
            let value = if *enabled { "on" } else { "off" };
            c.execute(
                "INSERT OR REPLACE INTO meta(key,value) VALUES('desktop.tray',?)",
                [value],
            )?;
            result["tray"] = json!(enabled);
            if *enabled {
                "tray:on"
            } else {
                "tray:off"
            }
        }
        (Value::Null, Value::Bool(true)) => {
            result["notification"] = json!(if suppressed { "simulated" } else { "queued" });
            "testNotification"
        }
        _ => return Err("请只提供 tray 布尔值或 testNotification=true 中的一项".into()),
    };
    c.execute(
        "INSERT INTO history(record_id,action,actor,at,after_rev,was_delete) VALUES(?,'desktop.update',?,?,0,0)",
        params![event, actor, now()],
    )?;
    Ok(result)
}

#[cfg(target_os = "android")]
pub(crate) fn after_commit(_: &Connection, _: &str, _: &str, _: &mut Value) -> Res<()> {
    Ok(())
}

#[cfg(not(target_os = "android"))]
/// Only the transaction that first recorded this request reaches this point.
/// A process interruption may leave a queued receipt. Do not resend on replay.
pub(crate) fn after_commit(c: &Connection, req: &str, digest: &str, result: &mut Value) -> Res<()> {
    if result["notification"] != "queued" {
        return Ok(());
    }
    let mut test = notify_rust::Notification::new();
    #[cfg(windows)]
    test.app_id("app.bodyledger.desktop");
    let sent = test
        .summary("BodyLedger · 测试提醒")
        .body("这是一条本机测试通知。")
        .show();
    // The OS accepting a notification does not prove it was displayed.
    if sent.is_ok() {
        result["notification"] = json!("requested");
    } else {
        result["notification"] = json!("failed");
        result["recovery"] = json!("请检查 Windows 系统通知设置和当前应用的通知权限。");
    }
    c.execute(
        "UPDATE receipts SET result=? WHERE request_id=? AND digest=?",
        params![result.to_string(), req, digest],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tray_is_shared_versioned_and_does_not_modify_legacy_settings() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tray.setting");
        std::fs::write(&file, "on").unwrap();
        let db = Database::new(dir.path().join("ledger.sqlite3")).unwrap();
        let prefs = db
            .call("desktop.preferences", json!({}), "desktop")
            .unwrap();
        assert_eq!(prefs["tray"], true);
        let req = json!({"tray":false,"requestId":"tray-disable","confirmed":true,"version":prefs["version"]});
        assert!(db.call("desktop.update", req.clone(), "agent").is_err());
        let result = db.call("desktop.update", req.clone(), "manager").unwrap();
        assert_ne!(result["version"], prefs["version"]);
        assert_eq!(
            db.call("desktop.update", req.clone(), "manager").unwrap(),
            result
        );
        let mut stale = req;
        stale["requestId"] = json!("stale-command");
        assert!(db.call("desktop.update", stale, "desktop").is_err());
        assert_eq!(std::fs::read_to_string(file).unwrap(), "on");
        assert_eq!(
            db.call("desktop.preferences", json!({}), "desktop")
                .unwrap()["tray"],
            false
        );
    }

    #[test]
    fn tests_never_notify_and_only_accept_fixed_actions() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::new(dir.path().join("ledger.sqlite3")).unwrap();
        let prefs = db
            .call("desktop.preferences", json!({}), "manager")
            .unwrap();
        assert_eq!(prefs["notificationsSuppressed"], true);
        let req = json!({"testNotification":true,"requestId":"test-notification","confirmed":true,"version":prefs["version"]});
        for key in ["tray", "message"] {
            let mut bad = req.clone();
            bad[key] = json!(true);
            assert!(db.call("desktop.update", bad, "manager").is_err());
        }
        let result = db.call("desktop.update", req.clone(), "manager").unwrap();
        assert_eq!(result["notification"], "simulated");
        assert_eq!(result, db.call("desktop.update", req, "manager").unwrap());
    }
}
