//! A preview ticket must survive a hand-off between the desktop and a fresh CLI process.
use bodyledger::Database;
use serde_json::{json, Value};
use std::{
    io::Write,
    process::{Command, Stdio},
};
use uuid::Uuid;

fn cli(db: &Database, tool: &str, payload: &Value) -> Value {
    let dir = db.path.parent().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_bodyledger-mcp"))
        .current_dir(dir)
        .env("BODYLEDGER_DATA_DIR", dir)
        .args([
            "--full",
            "--expect",
            &db.ledger_id().unwrap(),
            "--call",
            tool,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{tool}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn desktop_resolves_cli_commits_desktop_rolls_back() {
    hand_off("merge", true);
}

#[test]
fn cli_resolves_desktop_commits_cli_rolls_back() {
    hand_off("overwrite", false);
}

fn hand_off(action: &str, cli_commits: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let db = Database::new(tmp.path().join("ledger.sqlite3")).unwrap();
    let desktop = |op: &str, p: Value| db.call(op, p, "desktop").unwrap();
    let day = "2024-05-08";
    let dashboard = || desktop("list", json!({"date":day}));
    let existing = desktop(
        "save",
        json!({"kind":"daily","value":{"date":day,"sleep":6,"steps":2300},"requestId":Uuid::new_v4().to_string()}),
    );
    let baseline = dashboard();
    let rows = json!([
      {"kind":"daily","date":day,"sleep":8,"nap":1},
      {"kind":"meal","name":"测试早餐","date":day,"items":[{"foodId":"usda-168930","qty":150,"unit":"g"}]}
    ]);
    // Same format and resolution fields as the GUI. Omit the optional candidate id;
    // a typed adapter must not turn this into an explicit null in the ticket input.
    let mut input =
        json!({"format":"json","text":rows.to_string(),"strategy":"safe","resolutions":[]});
    let conflict = desktop("import.preview", input.clone());
    assert_eq!(conflict["canCommit"], false);
    assert_eq!(conflict["report"]["conflicts"], 1);
    assert_eq!(conflict["changes"][0]["existingId"], existing["id"]);
    input["resolutions"] = json!([{"index":0,"action":action}]);
    let from_ui = desktop("import.preview", input.clone());
    let from_cli = cli(&db, "import_resolve_conflicts", &input);
    assert_eq!(from_ui, from_cli);
    assert_eq!(from_ui["canCommit"], true);
    assert_eq!(from_ui["report"]["added"], 1);
    assert_eq!(from_ui["report"]["updated"], 1);
    assert_eq!(dashboard(), baseline);
    let plan = if cli_commits { from_ui } else { from_cli };
    input["version"] = plan["version"].clone();
    input["batch"] = plan["batch"].clone();
    input["confirmed"] = json!(true);
    input["requestId"] = json!(Uuid::new_v4().to_string());
    if cli_commits {
        let receipt = cli(&db, "import_commit", &input);
        assert_eq!(receipt["report"], plan["report"]);
        assert_eq!(receipt["version"], dashboard()["version"]);
    } else {
        assert_eq!(desktop("import.commit", input), plan["report"]);
    }
    let state = dashboard();
    assert_ne!(state["version"], baseline["version"]);
    assert_eq!(state["batch"], plan["batch"]);
    assert_eq!(state["summary"]["total"]["kcal"].as_f64(), Some(195.));
    assert_eq!(
        state["summary"],
        cli(&db, "day_summary", &json!({"date":day}))
    );
    let updated = state["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == existing["id"])
        .unwrap();
    assert_eq!(updated["sleep"], if action == "merge" { 6 } else { 8 });
    assert_eq!(updated["nap"], 1);
    assert_eq!(
        updated["steps"],
        if action == "merge" {
            json!(2300)
        } else {
            Value::Null
        }
    );
    let undo = json!({"version":state["version"],"batch":plan["batch"],"requestId":Uuid::new_v4().to_string(),"confirmed":true});
    let reverted = if cli_commits {
        desktop("import.undo", undo)
    } else {
        cli(&db, "import_undo", &undo)
    };
    assert_eq!(reverted["removed"], 1);
    assert_eq!(reverted["restored"], 1);
    let after = dashboard();
    assert_eq!(after["summary"], baseline["summary"]);
    assert!(after["batch"].is_null());
    let lookup = cli(&db, "record_query", &json!({"kind":"daily","date":day}));
    assert_eq!(lookup["count"], 1);
    let daily = &lookup["records"][0];
    for key in ["id", "steps", "sleep", "nap"] {
        assert_eq!(daily[key], existing[key]);
    }
    let status = cli(&db, "import_status", &json!({"batch":plan["batch"]}));
    assert_eq!(status["batches"][0]["status"], "undone");
}
