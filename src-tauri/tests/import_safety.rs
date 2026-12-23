//! Reimporting an archive must respect manual edits and provide atomic undo.
use bodyledger::Database;
use serde_json::{json, Value};
use tempfile::TempDir;
use uuid::Uuid;

const DAY: &str = "2024-05-08";
const PNG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

fn fixture() -> (TempDir, Database) {
    let tmp = tempfile::tempdir().unwrap();
    let db = Database::new(tmp.path().join("ledger.sqlite3")).unwrap();
    (tmp, db)
}
fn call(db: &Database, action: &str, mut input: Value) -> Value {
    if matches!(
        action,
        "save" | "delete" | "undo" | "import.commit" | "import.undo"
    ) {
        input["requestId"] = json!(Uuid::new_v4().to_string());
        input["confirmed"] = json!(true);
        if input["version"].is_null() {
            input["version"] = db.call("version", json!({}), "desktop").unwrap();
        }
    }
    let actor = if action.starts_with("import.") {
        "manager"
    } else {
        "desktop"
    };
    db.call(action, input, actor)
        .unwrap_or_else(|err| panic!("{action}: {err}"))
}
fn import(db: &Database, mut input: Value) -> Value {
    let plan = call(db, "import.preview", input.clone());
    assert_eq!(plan["canCommit"], true, "{plan}");
    input["batch"] = plan["batch"].clone();
    input["version"] = plan["version"].clone();
    let result = call(db, "import.commit", input);
    assert_eq!(result["report"], plan["report"]);
    plan
}
fn get(db: &Database, id: &Value, deleted: bool) -> Value {
    call(db, "manage.records", json!({"id":id,"deleted":deleted}))["records"][0].clone()
}
fn remove(db: &Database, id: &Value) -> Value {
    let row = get(db, id, false);
    call(
        db,
        "delete",
        json!({"kind":row["kind"],"value":{"id":id,"rev":row["rev"]}}),
    )
}
fn label() -> Value {
    json!({"kind":"food","id":"test-label","name":"测试食品","source":"label","unit":"g","basis":100,
        "kcal":100,"protein":10,"fat":4,"carbs":6})
}
fn meal() -> Value {
    json!({"kind":"meal","id":"first","name":"早餐","date":DAY,"items":[{"foodId":"test-label","qty":100,"unit":"g"}]})
}
#[test]
fn a_manual_delete_blocks_reimport_and_new_meal_links_without_losing_media() {
    let (_tmp, db) = fixture();
    let measure = json!({"kind":"measure","id":"observation","date":DAY,"weight":70});
    let plan = import(&db, json!({"records":[label(),measure,meal()]}));
    let id = &plan["changes"][0]["id"];
    let mid = &plan["changes"][1]["id"];
    let breakfast = get(&db, &plan["changes"][2]["id"], false);
    call(
        &db,
        "save",
        json!({"kind":"food","patch":true,"value":{"id":id,"rev":1,"note":"人工修订","kcal":125,"image":PNG}}),
    );
    let deleted = remove(&db, id);
    let deleted_measure = remove(&db, mid);
    let mut raw = meal();
    raw["id"] = json!("second");
    raw["name"] = json!("午餐");
    let snap =
        json!({"kind":"meal","id":"third","name":"晚餐","date":DAY,"items":breakfast["items"]});
    let mut input =
        json!({"records":[label(),measure,raw,snap,{"kind":"daily","date":DAY,"steps":2000}]});
    for strategy in ["safe", "merge", "missing", "keep"] {
        input["strategy"] = json!(strategy);
        let checked = call(&db, "import.preview", input.clone());
        assert_eq!(checked["canCommit"], true, "{checked}");
        assert_eq!(checked["report"]["added"], 1);
        assert_eq!(checked["report"]["updated"], 0);
        for row in checked["changes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["kind"] != "daily")
        {
            assert_eq!(row["action"], "skip");
            assert_eq!(
                row["reasonCode"],
                if row["kind"] == "meal" {
                    "DELETED_FOOD_REFERENCE"
                } else {
                    "DELETED_RECORD"
                }
            );
        }
    }
    let forced = json!({"records":[label()],"resolutions":[{"index":0,"action":"overwrite"}]});
    let conflict = call(&db, "import.preview", forced);
    assert_eq!(conflict["canCommit"], false);
    assert_eq!(conflict["report"]["conflicts"], 1);
    let preview = import(&db, input);
    assert_eq!(
        preview["report"]["nutrition"][0]["change"]["kcal"].as_f64(),
        Some(0.)
    );
    assert_eq!(get(&db, id, true), deleted);
    assert_eq!(get(&db, mid, true), deleted_measure);
    assert_eq!(get(&db, &breakfast["id"], false), breakfast);
    assert_eq!(
        call(&db, "manage.records", json!({"kind":"meal"}))["count"],
        1
    );
    assert_eq!(
        call(&db, "manage.records", json!({"kind":"daily"}))["records"][0]["steps"],
        2000
    );
    let restored = call(&db, "undo", json!({"id":id,"rev":deleted["rev"]}));
    assert_eq!(restored["note"], "人工修订");
    assert_eq!(restored["kcal"].as_f64(), Some(125.));
    assert_eq!(call(&db, "photo.get", json!({"id":id})), PNG);
}
#[test]
fn rollback_allows_repeated_reimport_until_manually_deleted() {
    let (_tmp, db) = fixture();
    let input = json!({"records":[label(),meal()]});
    let mut id = Value::Null;
    for expected_rev in [1, 3, 5] {
        let plan = import(&db, input.clone());
        assert_eq!(plan["report"]["added"], 2);
        if id.is_null() {
            id = plan["changes"][0]["id"].clone();
        }
        assert_eq!(get(&db, &id, false)["rev"], expected_rev);
        if expected_rev < 5 {
            let undone = call(&db, "import.undo", json!({"batch":plan["batch"]}));
            assert_eq!(undone["removed"], 2);
            assert_eq!(get(&db, &id, true)["rev"], expected_rev + 1);
        }
    }
    let deleted = remove(&db, &id);
    let final_plan = import(&db, input);
    assert_eq!(final_plan["report"]["added"], 0);
    assert_eq!(get(&db, &id, true), deleted);
}
#[test]
fn complementary_rows_have_one_undo_entry_without_relaxing_management_batches() {
    for existing in [false, true] {
        let (_tmp, db) = fixture();
        if existing {
            call(
                &db,
                "save",
                json!({"kind":"daily","value":{"date":DAY,"nap":1}}),
            );
        }
        let input = json!({"records":[{"kind":"daily","date":DAY,"steps":3000},{"kind":"daily","date":DAY,"sleep":7}]});
        let plan = import(&db, input.clone());
        assert_eq!(plan["report"]["added"], i32::from(!existing));
        assert_eq!(plan["report"]["updated"], i32::from(existing));
        let id = &plan["changes"][0]["id"];
        let saved = get(&db, id, false);
        assert_eq!(saved["steps"], 3000);
        assert_eq!(saved["sleep"], 7);
        let history = call(&db, "history", json!({}));
        assert_eq!(
            history
                .as_array()
                .unwrap()
                .iter()
                .filter(|h| h["action"] == "import")
                .count(),
            1
        );
        assert_eq!(history[0]["rev"], saved["rev"]);
        let repeated = import(&db, input);
        assert_eq!(repeated["report"]["duplicates"], 2);
        let op = |rev: i64| json!({"kind":"daily","action":"save","value":{"id":id,"rev":rev,"sleep":rev}});
        let rev = saved["rev"].as_i64().unwrap();
        assert!(db
            .call(
                "batch.preview",
                json!({"operations":[op(rev),op(rev+1)]}),
                "manager"
            )
            .unwrap_err()
            .to_string()
            .contains("同一批次"));
        let undone = call(&db, "import.undo", json!({"batch":plan["batch"]}));
        assert_eq!(undone["removed"], i32::from(!existing));
        assert_eq!(undone["restored"], i32::from(existing));
        let after = get(&db, id, false);
        if existing {
            assert_eq!(after["nap"], 1);
            assert!(after["sleep"].is_null() && after["steps"].is_null());
            assert_eq!(after["rev"], rev + 1);
        } else {
            assert!(after.is_null());
        }
    }
}
#[test]
fn merge_must_not_recalculate_existing_nutrients() {
    let (_tmp, db) = fixture();
    let mut usda = label();
    usda["id"] = json!("sample-usda");
    usda["name"] = json!("合成食品");
    usda["source"] = json!("usda");
    usda["fiber"] = json!(2);
    let initial = import(&db, json!({"records":[label(),usda]}));
    let mut incoming = label();
    incoming["kj"] = json!(836.8);
    usda["totalCarbs"] = json!(20);
    let mut input = json!({"strategy":"merge","records":[incoming,usda]});
    let preview = call(&db, "import.preview", input.clone());
    assert_eq!(preview["canCommit"], false);
    assert_eq!(preview["report"]["conflicts"], 2);
    let cases = [("kcal", 100., 200.), ("carbs", 6., 18.)];
    for (i, (field, before, after)) in cases.iter().enumerate() {
        let row = &preview["changes"][i];
        assert_eq!(row["reasonCode"], "MERGE_WOULD_OVERWRITE");
        assert_eq!(row["differences"][field]["merged"].as_f64(), Some(*after));
        assert_eq!(
            get(&db, &initial["changes"][i]["id"], false)[field].as_f64(),
            Some(*before)
        );
    }
    input["resolutions"] =
        json!([{"index":0,"action":"overwrite"},{"index":1,"action":"overwrite"}]);
    let overwrite = import(&db, input);
    assert_eq!(overwrite["report"]["updated"], 2);
    for (i, (field, _, after)) in cases.iter().enumerate() {
        assert_eq!(
            get(&db, &initial["changes"][i]["id"], false)[field].as_f64(),
            Some(*after)
        );
    }
}
#[test]
fn moving_a_meal_previews_nutrition_for_both_dates() {
    let (_tmp, db) = fixture();
    let plan = import(&db, json!({"records":[label(),meal()]}));
    let id = &plan["changes"][1]["id"];
    let mut moved = get(&db, id, false);
    moved["date"] = json!("2024-05-09");
    let plan = import(
        &db,
        json!({"records":[moved],"resolutions":[{"index":0,"id":id,"action":"overwrite"}]}),
    );
    let days = &plan["report"]["nutrition"];
    assert_eq!(days[0]["date"], DAY);
    assert_eq!(days[0]["change"]["kcal"].as_f64(), Some(-100.));
    assert_eq!(days[1]["date"], moved["date"]);
    assert_eq!(days[1]["change"]["kcal"].as_f64(), Some(100.));
    assert_eq!(get(&db, id, false)["date"], moved["date"]);
    call(&db, "import.undo", json!({"batch":plan["batch"]}));
    assert_eq!(get(&db, id, false)["date"], DAY);
}
