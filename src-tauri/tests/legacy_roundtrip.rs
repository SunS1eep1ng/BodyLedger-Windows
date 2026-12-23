//! Set BODYLEDGER_LEGACY_DIR to also audit an existing pair of Markdown files.
//! All database writes, including this optional audit, are confined to tempdirs.
use bodyledger::Database;
use serde_json::{json, Value};
use std::{fs, path::Path};
use tempfile::TempDir;

fn call(db: &Database, action: &str, p: Value) -> Value {
    db.call(action, p, "desktop")
        .unwrap_or_else(|e| panic!("{action} failed: {e}"))
}
fn fixture() -> (TempDir, Database, Value) {
    let dir = TempDir::new().unwrap();
    let db = Database::new(dir.path().join("test.sqlite3")).unwrap();
    let log = dir.path().join("journal.md");
    let library = dir.path().join("foods.md");
    fs::write(
        &library,
        "\
| P090 测试牛奶 | 测试工坊 牛奶 | 1 L | 每 100 mL | 209.2 kJ | 50 | 3 | 2 | 5 | | 0 | 约 1.01 g/mL |
| 173424 | 水煮蛋 | 155 | 12.58 | 10.61 | 1.12 | 0 | 1.12 |",
    )
    .unwrap();
    fs::write(
        &log,
        "\
| 2020-01-05 | 下午茶 | P090 测试牛奶 | 101 g | 50 | 3 | 2 | 5 | 原标签 |
| 2020-01-05 | 晚餐 | 173424 水煮蛋 | 100 g | 155 | 12.58 | 10.61 | 1.12 | 熟重 |
| 2020-01-05 |  |  | 205 | 15.58 | 12.61 | 6.12 | | | | | | 完整 | |",
    )
    .unwrap();
    (dir, db, json!({"log":log, "library":library}))
}
fn ids(db: &Database) -> Vec<String> {
    let mut all: Vec<String> = call(db, "list", json!({}))["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["id"].as_str().unwrap().to_owned())
        .collect();
    all.sort();
    all
}
fn preview(db: &Database, request: &Value) -> (Value, Value) {
    let version = call(db, "version", json!({}));
    let plan = call(db, "import.preview", request.clone());
    assert_eq!(call(db, "version", json!({})), version);
    assert!(plan.get("records").is_none());
    let mut commit = request.clone();
    commit["batch"] = plan["batch"].clone();
    commit["requestId"] = json!("test-import");
    (plan["report"].clone(), commit)
}

fn roundtrip(db: &Database, request: Value) -> Value {
    let before = ids(db);
    let (report, commit) = preview(db, &request);
    assert!(report["days"].as_u64().is_some_and(|n| n > 0));
    assert_eq!(report["days"], report["matchedDays"]);
    assert_eq!(call(db, "import.commit", commit.clone()), report);
    let version = call(db, "version", json!({}));
    assert_eq!(call(db, "import.commit", commit.clone()), report);
    let mut repeated = commit.clone();
    repeated["requestId"] = json!("test-import-repeat");
    assert!(db.call("import.commit", repeated, "desktop").is_err());
    assert_eq!(call(db, "version", json!({})), version);

    let state = call(db, "list", json!({}));
    let records = state["rows"].as_array().unwrap();
    assert!(state["batch"] == commit["batch"]);
    let imported: Vec<_> = records.iter().filter(|r| r["origin"] == "legacy").collect();
    let meals: Vec<_> = imported.iter().filter(|r| r["kind"] == "meal").collect();
    let items: usize = meals
        .iter()
        .map(|r| r["items"].as_array().unwrap().len())
        .sum();
    assert_eq!(report["items"], items);
    assert_eq!(report["meals"], meals.len());
    assert_eq!(
        report["foods"],
        imported.iter().filter(|r| r["kind"] == "food").count()
    );
    for food in imported.iter().filter(|r| r["source"] == "usda") {
        assert_eq!(
            records.iter().filter(|r| r["code"] == food["code"]).count(),
            1
        );
    }
    for day in imported.iter().filter(|r| r["kind"] == "daily") {
        let summary = call(db, "summary", json!({"date":day["date"]}));
        assert!(
            summary["total"] == day["legacyTotals"],
            "daily totals mismatch"
        );
    }
    let undo = json!({"batch":commit["batch"],"requestId":"test-undo"});
    assert_eq!(
        call(db, "import.undo", undo.clone())["removed"],
        imported.len()
    );
    assert_eq!(call(db, "import.undo", undo)["removed"], imported.len());
    assert_eq!(before, ids(db));
    assert!(call(db, "list", json!({}))["batch"].is_null());
    report
}

#[test]
fn import_replay_reject_duplicate_batch_and_rollback() {
    let (_dir, db, p) = fixture();
    let summary = roundtrip(&db, p);
    assert_eq!(summary["foods"], 2);
    assert_eq!(summary["items"], 2);

    if let Some(path) = std::env::var_os("BODYLEDGER_LEGACY_DIR") {
        let log = Path::new(&path).join("减脂与体成分追踪.md");
        let library = Path::new(&path).join("食物库.md");
        let original = (fs::read(&log).unwrap(), fs::read(&library).unwrap());
        let isolated = TempDir::new().unwrap();
        let db = Database::new(isolated.path().join("audit.sqlite3")).unwrap();
        let summary = roundtrip(&db, json!({"log":log,"library":library}));
        assert!(fs::read(log).unwrap() == original.0 && fs::read(library).unwrap() == original.1);
        println!(
            "Audited {} foods, {} meals, {} lines and {} matching days. Source files unchanged.",
            summary["foods"], summary["meals"], summary["items"], summary["matchedDays"]
        );
    }
}

#[test]
fn source_changes_require_fresh_preview() {
    let (_dir, db, p) = fixture();
    let before = call(&db, "list", json!({}));
    let (_, commit) = preview(&db, &p);
    let path = p["library"].as_str().unwrap();
    fs::write(path, format!("{}\n", fs::read_to_string(path).unwrap())).unwrap();
    assert!(db.call("import.commit", commit, "desktop").is_err());
    assert!(before == call(&db, "list", json!({})));
}

#[test]
fn collision_reverts_even_earlier_inserted_foods() {
    let (_dir, db, p) = fixture();
    let (_, commit) = preview(&db, &p);
    call(
        &db,
        "save",
        json!({"requestId":"existing-day","kind":"daily",
        "value":{"date":"2020-01-05","steps":100}}),
    );
    let before = call(&db, "list", json!({}));
    assert!(db.call("import.commit", commit, "desktop").is_err());
    assert!(before == call(&db, "list", json!({})));
}

#[test]
fn user_edits_and_new_references_protect_imported_data() {
    for edit in [false, true] {
        let (_dir, db, p) = fixture();
        let (_, commit) = preview(&db, &p);
        call(&db, "import.commit", commit.clone());
        let request = if edit {
            json!({"requestId":"edit-daily","kind":"daily","value":{
                "id":"legacy-daily-2020-01-05","rev":1,"date":"2020-01-05","steps":900}})
        } else {
            json!({"requestId":"use-food","kind":"meal","value":{
                "name":"夜宵","date":"2020-01-06",
                "items":[{"foodId":"legacy-P090","qty":150,"unit":"mL"}]}})
        };
        call(&db, "save", request);
        let before = call(&db, "list", json!({}));
        let undo = json!({"batch":commit["batch"],"requestId":"test-undo"});
        assert!(db.call("import.undo", undo, "desktop").is_err());
        assert!(before == call(&db, "list", json!({})));
    }
}
