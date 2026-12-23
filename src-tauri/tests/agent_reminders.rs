//! Exercise the real stdio server against the same isolated database as the desktop.
use bodyledger::Database;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};

#[test]
fn scheduler_to_agent_to_desktop_never_changes_intake() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::new(dir.path().join("ledger.sqlite3")).unwrap();
    let local = |action: &str, p| db.call(action, p, "desktop").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_bodyledger-mcp"))
        .env("BODYLEDGER_DATA_DIR", dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut request = |v: Value| -> Value {
        writeln!(input, "{v}").unwrap();
        input.flush().unwrap();
        if v["id"].is_null() {
            return Value::Null;
        }
        loop {
            let mut text = String::new();
            assert_ne!(output.read_line(&mut text).unwrap(), 0);
            let reply: Value = serde_json::from_str(&text).unwrap();
            if reply["id"] == v["id"] {
                assert!(reply["error"].is_null(), "{reply}");
                return reply["result"].clone();
            }
        }
    };
    request(
        json!({"jsonrpc":"2.0","method":"initialize","id":1,"params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"isolated","version":"1"}}}),
    );
    request(json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{}}));
    let mut invoke = |id: i32, name: &str, args: Value| {
        request(
            json!({"jsonrpc":"2.0","method":"tools/call","id":id,"params":{"name":name,"arguments":args}}),
        )
    };
    let clock = chrono::Local::now().format("%H:%M").to_string();
    local(
        "save",
        json!({"requestId":"create-test-1","kind":"reminder","value":{
         "days":[1,2,3,4,5,6,7],"clock":clock,"topic":"advice","meal":"晚餐","delivery":"agent","enabled":true
        }}),
    );
    assert!(local("reminders.due", json!({}))["due"]
        .as_array()
        .unwrap()
        .is_empty());
    let tasks = invoke(2, "reminders_due", json!({}));
    let task = &tasks["structuredContent"]["due"][0];
    assert_eq!(task["meal"], "晚餐");
    let date = task["date"].clone();
    let before = local("summary", json!({"date":date}));
    let payload = json!({"requestId":"agent-post-1","token":task["token"],"action":"publish","message":"还没有饮食记录，先核对今天吃过什么？"});
    let first = invoke(3, "reminder_reply", payload.clone());
    assert_eq!(first["structuredContent"]["ok"], true);
    assert_eq!(invoke(4, "reminder_reply", payload.clone()), first);
    assert_eq!(
        invoke(5, "reminders_due", json!({}))["structuredContent"]["due"],
        json!([])
    );
    let posted = local("reminders.due", json!({}));
    assert_eq!(posted["due"][0]["message"], payload["message"]);
    assert_eq!(before, local("summary", json!({"date":date})));
    assert_eq!(db.reserve_alerts().unwrap(), 1);
    assert_eq!(db.reserve_alerts().unwrap(), 0);
    local(
        "reminders.reply",
        json!({"requestId":"close-test-1","token":posted["due"][0]["token"],"action":"skip"}),
    );
    assert_eq!(local("reminders.due", json!({}))["due"], json!([]));
    drop(input);
    assert!(child.wait().unwrap().success());
}
