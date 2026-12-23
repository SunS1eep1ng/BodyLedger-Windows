//! Exercise the public desktop/agent boundary entirely in disposable databases.
use bodyledger::Database;
use serde_json::{json, Value};
use std::{fs, path::Path};
use tempfile::TempDir;
use uuid::Uuid;

const SUNDAY: &str = "2021-05-02";
const PNG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

fn fixture() -> (TempDir, Database) {
    let dir = TempDir::new().unwrap();
    let db = Database::new(dir.path().join("ledger.sqlite3")).unwrap();
    (dir, db)
}

fn call(db: &Database, action: &str, payload: Value) -> Value {
    db.call(action, payload, "desktop")
        .unwrap_or_else(|e| panic!("{action} failed: {e}"))
}

fn request(kind: &str, value: Value) -> Value {
    json!({"kind":kind, "value":value, "requestId":Uuid::new_v4().to_string()})
}

fn save(db: &Database, kind: &str, value: Value) -> Value {
    call(db, "save", request(kind, value))
}

fn version(db: &Database) -> Value {
    call(db, "version", json!({}))
}

fn undo(db: &Database, row: &Value) -> Value {
    call(
        db,
        "undo",
        json!({"id":row["id"], "rev":row["rev"], "requestId":Uuid::new_v4().to_string()}),
    )
}

fn summary(db: &Database, date: &str) -> Value {
    call(db, "summary", json!({"date":date}))
}

#[test]
fn invalid_business_data_in_a_sqlite_backup_rolls_back_the_whole_restore() {
    let (dir, db) = fixture();
    save(&db, "profile", json!({"name":"original"}));
    let path = dir.path().join("bad.sqlite3");
    call(&db, "backup", json!({"path":path}));
    // Corrupt the disposable fixture while leaving SQLite integrity intact.
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute("UPDATE records SET body=json_set(body,'$.name',17)", [])
        .unwrap();
    save(&db, "measure", json!({"date":SUNDAY,"weight":75}));
    let before = call(&db, "list", json!({}));
    let req = json!({"path":path,"version":version(&db),"confirmed":true,"requestId":"bad-backup-restore"});
    let err = db.call("restore", req, "manager").unwrap_err();
    assert!(err.to_string().contains("备份记录无效"));
    assert_eq!(call(&db, "list", json!({})), before);
}

fn food(db: &Database) -> Value {
    save(
        db,
        "food",
        json!({"name":"样品甲","source":"measured","basis":100,"unit":"g",
        "kcal":180,"protein":9,"fat":8,"carbs":12}),
    )
}

fn draft(f: &Value, date: &str, grams: u32) -> Value {
    json!({"name":"午餐","date":date,"items":[{"foodId":f["id"],"foodRev":f["rev"],"unit":"g","qty":grams}]})
}

#[test]
fn food_updates_never_change_prior_line_values_or_allow_stale_edits() {
    let (_dir, db) = fixture();
    let mut f = food(&db);
    let preview = json!({"value":draft(&f,SUNDAY,100)});
    let before = version(&db);
    let a = call(&db, "preview", preview.clone());
    let b = db.call("preview", preview.clone(), "agent").unwrap();
    assert_eq!(a, b);
    assert_eq!(before, version(&db));
    let m = save(&db, "meal", preview["value"].clone());
    assert_eq!(a["meal"]["items"], m["items"]);
    f["kcal"] = json!(240);
    let updated = save(&db, "food", f.clone());
    assert_eq!(updated["rev"], 2);
    let after = version(&db);
    assert!(db.call("save", request("food", f), "desktop").is_err());
    assert!(db.call("preview", preview, "desktop").is_err());
    assert_eq!(after, version(&db));
    assert_eq!(summary(&db, SUNDAY)["total"]["kcal"], 180.0);

    let mut edit = m.clone();
    edit["items"][0]["index"] = json!(0);
    edit["items"][0]["qty"] = json!(50);
    let preview_edit = call(&db, "preview", json!({"value":edit}));
    assert_eq!(preview_edit["after"]["total"]["kcal"], 90.0);
    let changed = save(&db, "meal", edit);
    assert_eq!(changed["items"][0]["food"]["kcal"], 180.0);
    assert!(db.call("delete", request("meal", m), "desktop").is_err());
    let latest = save(&db, "meal", draft(&updated, SUNDAY, 50));
    assert_eq!(latest["kcal"], 120.0);
    assert_eq!(summary(&db, SUNDAY)["total"]["kcal"], 210.0);
}

#[test]
fn undo_restores_deleted_meal_and_rejects_a_stale_undo() {
    let (_dir, db) = fixture();
    let f = food(&db);
    let meal = save(&db, "meal", draft(&f, SUNDAY, 50));
    save(&db, "daily", json!({"date":SUNDAY,"complete":true}));
    assert_eq!(summary(&db, SUNDAY)["complete"], true);
    let removed = call(&db, "delete", request("meal", meal.clone()));
    let empty = summary(&db, SUNDAY);
    assert_eq!(empty["logged"], false);
    assert_eq!(empty["complete"], false);
    let stats = call(&db, "stats", json!({"start":SUNDAY,"end":SUNDAY}));
    assert_eq!(stats["days"][0]["complete"], empty["complete"]);
    assert_eq!(stats["completeDays"], 0);
    assert_eq!(empty["week"]["days"], 0);
    assert_eq!(empty["week"]["used"], 0.0);
    let restored = undo(&db, &removed);
    assert_eq!(restored["id"], meal["id"]);
    assert_eq!(restored["rev"], 3);
    assert_eq!(restored["items"], meal["items"]);
    assert_eq!(summary(&db, SUNDAY)["complete"], true);
    assert_eq!(summary(&db, SUNDAY)["week"]["used"], 90.0);
    let stale = json!({"id":removed["id"],"rev":removed["rev"],"requestId":"old-undo"});
    assert!(db.call("undo", stale, "desktop").is_err());
    assert_eq!(call(&db, "history", json!({}))[0]["action"], "undo");
    undo(&db, &restored);
    assert_eq!(summary(&db, SUNDAY)["logged"], false);
}

#[test]
fn sunday_budget_uses_its_own_version_and_partial_days_do_not_bias_mean() {
    let (_dir, db) = fixture();
    let f = food(&db);
    for (date, kcal, weekly) in [(SUNDAY, 2100, 14500), ("2021-05-05", 2200, 15500)] {
        save(
            &db,
            "target",
            json!({"date":date,"phase":"测试","kcal":kcal,"weekly":weekly,
            "protein":110,"fat":60,"carbs":250,"pMin":90,"pMax":120,"fMin":50,"fMax":70}),
        );
    }
    for (date, grams) in [
        ("2021-05-01", 900),
        (SUNDAY, 100),
        (SUNDAY, 50),
        ("2021-05-05", 200),
        ("2021-05-08", 250),
        ("2021-05-09", 600),
    ] {
        save(&db, "meal", draft(&f, date, grams));
    }
    for date in [SUNDAY, "2021-05-08"] {
        save(&db, "daily", json!({"date":date,"complete":true}));
    }
    save(
        &db,
        "daily",
        json!({"date":"2021-05-05","complete":false,"steps":9000,"cardio":true,"cardioMinutes":15}),
    );
    let day = summary(&db, "2021-05-05");
    assert_eq!(day["goal"]["kcal"], 2200.0);
    assert_eq!(day["left"]["kcal"], 1840.0);
    assert_eq!(day["week"]["start"], SUNDAY);
    assert_eq!(day["week"]["end"], "2021-05-08");
    assert_eq!(day["week"]["days"], 3);
    assert_eq!(day["week"]["budget"], 14500.0);
    assert_eq!(day["week"]["used"], 1080.0);
    assert_eq!(day["week"]["left"], 13420.0);
    assert_eq!(summary(&db, SUNDAY)["goal"]["kcal"], 2100.0);
    assert_eq!(summary(&db, "2021-05-09")["week"]["budget"], 15500.0);
    let stats = call(&db, "stats", json!({"start":SUNDAY,"end":"2021-05-08"}));
    assert_eq!(stats["completeDays"], 2);
    assert_eq!(stats["meanKcal"], 360.0);
    assert_eq!(stats["days"].as_array().unwrap().len(), 3);
    let partial = call(
        &db,
        "stats",
        json!({"start":"2021-05-05","end":"2021-05-06"}),
    );
    assert_eq!(partial["completeDays"], 0);
    assert!(partial["meanKcal"].is_null());
}

#[test]
fn body_photos_are_only_retrieved_on_demand_by_the_desktop() {
    let (_dir, db) = fixture();
    let photo = json!({"date":SUNDAY,"image":PNG,"pose":"正面","note":"测试照片"});
    assert!(db
        .call("save", request("photo", photo.clone()), "agent")
        .is_err());
    for invalid in [
        "data:text/plain;base64,QQ==",
        "data:image/png;base64,QQ==",
        "file:///missing",
    ] {
        let bad = json!({"date":SUNDAY,"image":invalid});
        assert!(db.call("save", request("photo", bad), "desktop").is_err());
    }
    let saved = save(&db, "photo", photo);
    let id = json!({"id":saved["id"]});
    assert!(saved["image"].is_null());
    assert_eq!(call(&db, "photo.get", id.clone()), PNG);
    assert!(!call(&db, "list", json!({})).to_string().contains(PNG));
    assert!(db.call("photo.get", id.clone(), "agent").is_err());
    assert!(db.call("list", json!({}), "agent").is_err());
    let visible = db.call("records", json!({"date":SUNDAY}), "agent").unwrap();
    assert_eq!(visible["count"], 0);
    let removed = call(&db, "delete", request("photo", saved));
    assert!(db.call("photo.get", id.clone(), "desktop").is_err());
    undo(&db, &removed);
    assert_eq!(call(&db, "photo.get", id), PNG);
}

#[test]
fn exports_retain_line_snapshots_and_escape_spreadsheet_formulas() {
    let (dir, db) = fixture();
    let f = food(&db);
    let mut meal = draft(&f, SUNDAY, 150);
    meal["name"] = json!("加餐，水果");
    meal["note"] = json!("=1+2, 备注\n第二行");
    let m = save(&db, "meal", meal);
    let deleted = save(&db, "measure", json!({"date":SUNDAY,"weight":60}));
    call(&db, "delete", request("measure", deleted));
    let json_path = dir.path().join("导出.json");
    let csv_path = dir.path().join("导出.csv");
    for path in [&json_path, &csv_path] {
        let payload = json!({"path":path});
        assert!(db.call("export", payload.clone(), "agent").is_err());
        let exported = call(&db, "export", payload.clone());
        assert_eq!(exported["count"], 2);
        let original = fs::read(path).unwrap();
        assert!(db.call("export", payload, "desktop").is_err());
        assert_eq!(fs::read(path).unwrap(), original);
    }
    let data: Value = serde_json::from_slice(&fs::read(json_path).unwrap()).unwrap();
    assert_eq!(data["version"], 1);
    let records = data["records"].as_array().unwrap();
    assert_eq!(records.len(), 2);
    assert!(records.contains(&m));
    let mut reader = csv::Reader::from_path(csv_path).unwrap();
    let headers = reader.headers().unwrap().clone();
    let index = |key: &str| headers.iter().position(|k| k == key).unwrap();
    let csv_rows: Vec<_> = reader.records().map(Result::unwrap).collect();
    assert_eq!(csv_rows.len(), 2);
    let row = csv_rows
        .iter()
        .find(|r| &r[index("kind")] == "meal")
        .unwrap();
    assert_eq!(&row[index("note")], "'=1+2, 备注\n第二行");
    let parsed: Value = serde_json::from_str(&row[index("details_json")]).unwrap();
    assert_eq!(parsed, m);
}

#[test]
fn restore_on_another_database_preserves_the_previous_local_ledger_and_receipts() {
    let (src_dir, src) = fixture();
    let f = food(&src);
    let insert = request("meal", draft(&f, SUNDAY, 75));
    let saved = call(&src, "save", insert.clone());
    let photo = save(
        &src,
        "photo",
        json!({"date":SUNDAY,"pose":"侧面","image":PNG}),
    );
    let path = src_dir.path().join("备份 #1.sqlite3");
    let backup = json!({"path":path});
    assert!(src.call("backup", backup.clone(), "agent").is_err());
    call(&src, "backup", backup.clone());
    assert!(src.call("backup", backup, "desktop").is_err());
    let image = fs::read(&path).unwrap();
    let (dst_dir, dst) = fixture();
    let old_version = version(&dst);
    let prior = save(&dst, "measure", json!({"date":SUNDAY,"weight":70}));
    let current = version(&dst);
    assert!(dst
        .call(
            "restore",
            json!({"path":path,"version":old_version}),
            "desktop"
        )
        .is_err());
    let restore = json!({"path":path,"version":current});
    assert!(dst.call("restore", restore.clone(), "agent").is_err());
    assert!(dst
        .call(
            "restore",
            json!({"path":dst.path,"version":current}),
            "desktop"
        )
        .is_err());
    assert_eq!(version(&dst), current);
    let response = call(&dst, "restore", restore);
    assert_ne!(version(&dst), current);
    assert_eq!(fs::read(path).unwrap(), image);
    let safety = Path::new(response["safety"].as_str().unwrap());
    assert_eq!(safety.parent(), Some(dst_dir.path()));
    assert!(safety.is_file());
    let old_db = Database::new(safety.to_owned()).unwrap();
    let previous = call(&old_db, "records", json!({"date":SUNDAY}));
    assert_eq!(previous["records"], json!([prior]));
    assert_eq!(call(&dst, "save", insert), saved);
    assert_eq!(summary(&dst, SUNDAY)["total"]["kcal"], 135.0);
    assert_eq!(call(&dst, "photo.get", json!({"id":photo["id"]})), PNG);
    assert_eq!(
        call(&dst, "records", json!({"date":SUNDAY,"kind":"measure"}))["count"],
        0
    );
    undo(&dst, &saved);
    assert_eq!(summary(&dst, SUNDAY)["logged"], false);
}

#[test]
fn corrupt_backup_is_rejected_before_existing_records_are_touched() {
    let (dir, db) = fixture();
    let before = save(&db, "measure", json!({"date":SUNDAY,"waist":74}));
    let version_before = version(&db);
    let invalid = dir.path().join("invalid.sqlite3");
    fs::write(&invalid, b"this is not a database").unwrap();
    let p = json!({"version":version_before,"path":invalid});
    assert!(db.call("restore", p, "desktop").is_err());
    assert_eq!(version(&db), version_before);
    assert_eq!(
        call(&db, "records", json!({"date":SUNDAY}))["records"],
        json!([before])
    );
}
