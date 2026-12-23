//! JSON-lines bridge used only by tests/mobile-ui.mjs. No user paths, network or accounts.
use bodyledger::{Database, Res};
use serde_json::{json, Value};
use std::io::{self, BufRead};

fn call(db: &Database, temp: &std::path::Path, line: &str) -> Res<Value> {
    let message: Value = serde_json::from_str(line)?;
    let action = message["action"].as_str().ok_or("missing action")?;
    let mut payload = message["payload"].clone();
    match action {
        "list" | "activity" | "food.ids" | "food.search" | "food.check" | "summary" | "stats"
        | "preview" | "save" | "delete" | "undo" | "photo.get" | "reminders.due" | "history"
        | "import.history" | "manage.records" | "backup.list" => {}
        "export" => payload["path"] = json!(temp.join("export.json")),
        "backup" | "restore" => payload["path"] = json!(temp.join("copy.sqlite3")),
        "import.preview" | "import.commit" => {
            payload["path"] = json!(temp.join("export.json"));
            payload["format"] = json!("json");
        }
        _ => return Err("unsupported UI test command".into()),
    };
    let mut result = db.call(action, payload, "desktop")?;
    if action == "list" {
        result["platform"] = json!("android");
        result.as_object_mut().unwrap().remove("path");
        result.as_object_mut().unwrap().remove("mcpPath");
    }
    Ok(result)
}

fn main() -> Res<()> {
    let temp = tempfile::tempdir()?;
    let db = Database::new(temp.path().join("ledger.sqlite3"))?;
    for line in io::stdin().lock().lines() {
        let response = match call(&db, temp.path(), &line?) {
            Ok(result) => json!({"result":result}),
            Err(e) => json!({"error":e.to_string()}),
        };
        println!("{response}");
    }
    Ok(())
}
