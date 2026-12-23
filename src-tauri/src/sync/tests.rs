use super::*;
use std::io::BufRead;
const DAY: &str = "2025-05-03";
fn temp() -> (tempfile::TempDir, Database) {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::new(dir.path().join("ledger.sqlite3")).unwrap();
    (dir, db)
}
fn save(db: &Database, k: &str, value: Value) -> Value {
    db.call(
        "save",
        json!({"requestId":uuid(),"kind":k,"value":value}),
        "desktop",
    )
    .unwrap()
}
fn read(db: &Database, id: &str) -> Value {
    storage::get(&db.connect().unwrap(), id)
        .unwrap()
        .unwrap_or_default()
}
fn state(db: &Database) -> State {
    State::load(&db.connect().unwrap()).unwrap().unwrap()
}
fn queued(db: &Database, seq: i64) -> Delta {
    let body: String = db
        .connect()
        .unwrap()
        .query_row("SELECT body FROM sync_outbox WHERE seq=?", [seq], |r| {
            r.get(0)
        })
        .unwrap();
    serde_json::from_str(&body).unwrap()
}
fn receive(db: &Database, packet: &Delta) -> Res<(usize, usize)> {
    let mut c = db.connect()?;
    let tx = c.transaction()?;
    let mut state = State::load(&tx)?.unwrap();
    let report = replica::receive(&tx, &mut state, packet)?;
    tx.commit()?;
    Ok(report)
}
fn pair(a: &Database, b: &Database) {
    let key = random_key().unwrap();
    let mut host = State::new("http://127.0.0.1".into(), &key, None);
    let mut guest = State::new(host.server.clone(), &key, Some(host.device.clone()));
    for (db, s) in [(a, &mut host), (b, &mut guest)] {
        let mut c = db.connect().unwrap();
        let tx = c.transaction().unwrap();
        replica::baseline(&tx, s).unwrap();
        tx.commit().unwrap();
    }
    receive(b, &queued(a, 1)).unwrap();
    receive(a, &queued(b, 1)).unwrap();
}
fn resolve(db: &Database, choice: &str) {
    let report = status(db, true).unwrap();
    let d = &report["disputes"][0];
    alter(
        db,
        None,
        "resolve",
        &json!({"id":d["id"],"token":d["token"],"version":report["version"],"choice":choice}),
    )
    .unwrap();
}
fn rice(qty: i64) -> Value {
    json!({"date":DAY,"time":"11:30","items":[{"foodId":"usda-168930","unit":"g","qty":qty},{"foodId":"usda-173424","unit":"个","qty":2}]})
}

#[test]
fn envelope_rejects_alteration_wrong_direction_and_wrong_key() {
    let key = random_key().unwrap();
    let blob = transport::seal(&key, "0/1", br#"{"name":"synthetic"}"#.to_vec()).unwrap();
    assert!(!blob.windows(9).any(|w| w == b"synthetic"));
    assert_eq!(
        transport::open::<Value>(&key, "0/1", blob.clone()).unwrap()["name"],
        "synthetic"
    );
    assert!(transport::open::<Value>(&key, "1/1", blob.clone()).is_err());
    assert!(transport::open::<Value>(&random_key().unwrap(), "0/1", blob.clone()).is_err());
    let mut bad = blob;
    bad[12] ^= 1;
    assert!(transport::open::<Value>(&key, "0/1", bad).is_err());
    for server in [
        "http://example.org",
        "file:///tmp/x",
        "https://name:pass@example.org",
        "https://example.org/?x=2",
    ] {
        assert!(Relay::new(server).is_err())
    }
}
#[test]
fn attachment_whitelist_removes_nested_media_free_text_paths_and_unknown_fields() {
    let v = json!({"kind":"meal","image":"secret","media":"secret","chat":"secret","note":"file:///secret", "items":[{"image":"secret","imagePath":"secret","food":{"media":"secret","name":"米饭","data":"secret","note":"data:image/png;base64,secret"}}]});
    let clean = replica::portable(&v).unwrap();
    assert!(!clean.to_string().contains("secret"));
    assert_eq!(clean["items"][0]["food"]["name"], "米饭");
    assert!(replica::portable(&json!({"kind":"photo"})).is_err())
}
#[test]
fn replay_rollback_no_echo_and_exact_macros() {
    let (_d, a) = temp();
    let (_e, b) = temp();
    pair(&a, &b);
    let meal = save(&a, "meal", rice(150));
    let packet = queued(&a, 2);
    let mut bad = packet.clone();
    bad.seq += 1;
    assert!(receive(&b, &bad).is_err());
    let mut invalid = packet.changes[0].clone();
    invalid.row["id"] = json!("other");
    invalid.row["kcal"] = json!(555);
    bad.seq = packet.seq;
    bad.changes.push(invalid);
    assert!(receive(&b, &bad).is_err());
    assert_eq!(state(&b).received, 1);
    assert!(read(&b, s(&meal, "id")).is_null());
    assert_eq!(receive(&b, &packet).unwrap(), (1, 0));
    assert_eq!(receive(&b, &packet).unwrap(), (0, 0));
    assert_eq!(state(&b).issued, 1);
    let copy = read(&b, s(&meal, "id"));
    assert_eq!(meal, copy);
    for (field, v) in [
        ("kcal", 350.),
        ("protein", 16.15),
        ("fat", 10.93),
        ("carbs", 44.01),
    ] {
        assert_eq!(copy[field].as_f64(), Some(v))
    }
    let mut edit = rice(120);
    edit["id"] = meal["id"].clone();
    edit["rev"] = meal["rev"].clone();
    let changed = save(&b, "meal", edit);
    receive(&a, &queued(&b, 2)).unwrap();
    assert_eq!(read(&a, s(&meal, "id")), changed);
    b.call(
        "undo",
        json!({"id":changed["id"],"rev":changed["rev"],"requestId":uuid()}),
        "desktop",
    )
    .unwrap();
    receive(&a, &queued(&b, 3)).unwrap();
    assert_eq!(read(&a, s(&meal, "id"))["items"][0]["qty"], 150.);
}
#[test]
fn two_offline_edits_and_delete_are_quarantined_then_resolved() {
    let (_d, a) = temp();
    let (_e, b) = temp();
    let mut row = save(&a, "daily", json!({"date":DAY,"steps":1}));
    let id = s(&row, "id").to_owned();
    pair(&a, &b);
    row["steps"] = json!(30);
    save(&a, "daily", row.clone());
    row["steps"] = json!(40);
    save(&b, "daily", row);
    for (sender, receiver) in [(&a, &b), (&b, &a)] {
        assert_eq!(receive(receiver, &queued(sender, 2)).unwrap(), (0, 1))
    }
    assert_eq!(read(&a, &id)["steps"], 30);
    assert_eq!(read(&b, &id)["steps"], 40);
    resolve(&a, "remote");
    receive(&b, &queued(&a, 3)).unwrap();
    assert_eq!(status(&b, true).unwrap()["conflicts"], 0);
    assert_eq!(read(&a, &id)["steps"], 40);
    let mut row = read(&b, &id);
    row["steps"] = json!(55);
    save(&b, "daily", row);
    a.call(
        "delete",
        json!({"value":read(&a,&id),"requestId":uuid(),"kind":"daily"}),
        "desktop",
    )
    .unwrap();
    assert_eq!(receive(&b, &queued(&a, 4)).unwrap(), (0, 1));
    assert_eq!(receive(&a, &queued(&b, 3)).unwrap(), (0, 1));
    resolve(&b, "remote");
    receive(&a, &queued(&b, 4)).unwrap();
    assert!(read(&a, &id).is_null() && read(&b, &id).is_null());
}
#[test]
fn independent_morning_weights_do_not_double_count() {
    let (_d, a) = temp();
    let (_e, b) = temp();
    pair(&a, &b);
    let mut items = vec![];
    for (db, kg) in [(&a, 70.), (&b, 71.)] {
        items.push(save(
            db,
            "measure",
            json!({"date":DAY,"weight":kg,"morning":true,"include":true}),
        ));
    }
    for (sender, receiver) in [(&a, &b), (&b, &a)] {
        assert_eq!(receive(receiver, &queued(sender, 2)).unwrap(), (0, 1))
    }
    resolve(&a, "local");
    receive(&b, &queued(&a, 3)).unwrap();
    for db in [&a, &b] {
        assert_eq!(read(db, s(&items[0], "id"))["weight"], 70.);
        assert!(read(db, s(&items[1], "id")).is_null());
        assert_eq!(public_status(db).unwrap()["conflicts"], 0);
    }
}
#[test]
fn longer_offline_branch_and_stale_conflict_decision() {
    let (_d, a) = temp();
    let (_e, b) = temp();
    let base = save(&a, "daily", json!({"date":DAY,"steps":123}));
    let id = s(&base, "id");
    pair(&a, &b);
    let mut field = base.clone();
    field["steps"] = json!(400);
    save(&a, "daily", field);
    let mut edited = base.clone();
    let mut previous = json!({});
    for i in 2..=5 {
        edited["steps"] = json!(800 + i);
        edited = save(&b, "daily", edited);
        assert_eq!(receive(&a, &queued(&b, i)).unwrap(), (0, 1));
        if i == 2 {
            let status = status(&a, true).unwrap();
            previous = json!({"version":status["version"],"token":status["disputes"][0]["token"],"id":id,"choice":"remote"});
        }
    }
    receive(&b, &queued(&a, 2)).unwrap();
    assert!(alter(&a, None, "resolve", &previous).is_err());
    assert_eq!(read(&a, id)["steps"], 400);
    resolve(&a, "remote");
    receive(&b, &queued(&a, 3)).unwrap();
    assert_eq!(read(&a, id), read(&b, id));
    assert_eq!(read(&b, id)["steps"], 805);
    assert_eq!(read(&b, id)["rev"], 6);
    assert_eq!(public_status(&a).unwrap()["conflicts"], 0);
    assert_eq!(public_status(&b).unwrap()["conflicts"], 0);
}
#[test]
fn private_photos_stay_local_through_food_edits_and_nested_meal_snapshots() {
    let (_d, a) = temp();
    let (_e, b) = temp();
    let image="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";
    let food = save(
        &a,
        "food",
        json!({"name":"虚构食品","source":"label","unit":"g","basis":100,"kcal":120,"protein":5,"fat":4,"carbs":16,"image":image}),
    );
    let dish = save(
        &a,
        "meal",
        json!({"date":DAY,"items":[{"foodId":food["id"],"qty":80,"unit":"g"}]}),
    );
    let id = s(&food, "id");
    assert!(dish["items"][0]["food"]["media"].is_string());
    pair(&a, &b);
    let blob = serde_json::to_string(&queued(&a, 1)).unwrap();
    for private in [s(&food, "media"), "media", "image", "base64"] {
        assert!(!blob.contains(private));
    }
    let body = save(&a, "photo", json!({"date":DAY,"image":image,"pose":"正面"}));
    assert_eq!(state(&a).issued, 1);
    assert!(read(&b, s(&body, "id")).is_null());
    let mut edit = read(&b, id);
    edit["brand"] = json!("合成测试品牌");
    save(&b, "food", edit);
    receive(&a, &queued(&b, 2)).unwrap();
    assert_eq!(read(&a, id)["media"], food["media"]);
    assert!(read(&b, id)["media"].is_null());
    assert_eq!(read(&a, id)["brand"], "合成测试品牌");
    assert_eq!(read(&b, s(&dish, "id"))["kcal"], 96.);
}
#[test]
fn hidden_notes_survive_round_trip_portion_correction() {
    let (_d, a) = temp();
    let (_e, b) = temp();
    let food = save(
        &a,
        "food",
        json!({"name":"合成测试","source":"label","basis":100,"unit":"g","kcal":100,"protein":7,"fat":4,"carbs":9,"note":"file:///tmp/private-label"}),
    );
    let dish = save(
        &a,
        "meal",
        json!({"date":DAY,"note":"file:///tmp/private-receipt",
        "items":[{"foodId":"usda-168930","qty":35,"unit":"g"},{"foodId":food["id"],"qty":82,"unit":"g","note":"file:///tmp/private-portion"}]}),
    );
    pair(&a, &b);
    assert!(!serde_json::to_string(&queued(&a, 1))
        .unwrap()
        .contains("private-"));
    let id = s(&dish, "id");
    let mut edit = read(&b, id);
    assert_eq!(edit["note"], "[已隐藏本机内容]");
    edit["items"] = json!([{"foodId":food["id"],"index":1,"qty":80,"unit":"g"}]);
    save(&b, "meal", edit);
    receive(&a, &queued(&b, 2)).unwrap();
    let updated = read(&a, id);
    assert_eq!(updated["note"], dish["note"]);
    assert_eq!(updated["items"][0]["note"], dish["items"][1]["note"]);
    assert_eq!(updated["items"][0]["food"]["note"], food["note"]);
    assert_eq!(updated["items"][0]["qty"], 80.);
    let mut public_note = read(&b, s(&food, "id"));
    public_note["note"] = json!("见店内标签");
    save(&b, "food", public_note);
    receive(&a, &queued(&b, 3)).unwrap();
    assert_eq!(read(&a, s(&food, "id"))["note"], "见店内标签");
}
#[test]
fn split_and_concurrent_edit_do_not_double_book_the_new_portion() {
    let (_d, a) = temp();
    let (_e, b) = temp();
    let base = save(&a, "meal", rice(150));
    pair(&a, &b);
    let mut corrected = rice(120);
    corrected["id"] = base["id"].clone();
    corrected["rev"] = base["rev"].clone();
    save(&a, "meal", corrected);
    let operations = json!([{"action":"split","id":base["id"],"rev":base["rev"],"indices":[1]}]);
    let plan = b
        .call("batch.preview", json!({"operations":operations}), "manager")
        .unwrap();
    assert_eq!(state(&b).issued, 1);
    b.call(
        "batch.commit",
        json!({"operations":operations,"requestId":uuid(),"confirmed":true,
        "batch":plan["batch"],"version":plan["version"]}),
        "manager",
    )
    .unwrap();
    assert_eq!(receive(&a, &queued(&b, 2)).unwrap(), (0, 2));
    assert_eq!(
        a.call("manage.records", json!({"kind":"meal"}), "desktop")
            .unwrap()["count"],
        1
    );
    assert_eq!(
        status(&a, true).unwrap()["disputes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    receive(&b, &queued(&a, 2)).unwrap();
    for seq in 3..=4 {
        resolve(&a, "local");
        receive(&b, &queued(&a, seq)).unwrap();
    }
    for db in [&a, &b] {
        assert_eq!(public_status(db).unwrap()["conflicts"], 0);
        assert_eq!(
            db.call("manage.records", json!({"kind":"meal"}), "desktop")
                .unwrap()["count"],
            1
        );
        assert_eq!(read(db, s(&base, "id"))["items"][0]["qty"], 120.);
    }
}
#[test]
fn same_meal_created_on_two_devices_is_held_until_review() {
    let (_d, a) = temp();
    let (_e, b) = temp();
    pair(&a, &b);
    save(&a, "meal", rice(150));
    save(&b, "meal", rice(150));
    for (sender, receiver) in [(&a, &b), (&b, &a)] {
        assert_eq!(receive(receiver, &queued(sender, 2)).unwrap(), (0, 1));
        assert_eq!(
            receiver
                .call("manage.records", json!({"kind":"meal"}), "desktop")
                .unwrap()["count"],
            1
        );
    }
    resolve(&a, "both");
    assert_eq!(receive(&b, &queued(&a, 3)).unwrap(), (2, 0));
    for db in [&a, &b] {
        assert_eq!(
            db.call("manage.records", json!({"kind":"meal"}), "desktop")
                .unwrap()["count"],
            2
        );
        assert_eq!(public_status(db).unwrap()["conflicts"], 0);
    }
}
#[test]
fn restore_pauses_replication_and_preserves_queue_and_identity() {
    let (_d, a) = temp();
    let (_e, b) = temp();
    let ledger = a.ledger_id().unwrap();
    let backup = a.call("backup", json!({}), "desktop").unwrap();
    pair(&a, &b);
    save(&a, "meal", rice(150));
    let result = public_status(&a).unwrap();
    let version = storage::revision(&a.connect().unwrap()).unwrap();
    a.call(
        "restore",
        json!({"path":backup["path"],"version":version}),
        "desktop",
    )
    .unwrap();
    let after = public_status(&a).unwrap();
    assert_eq!(after["paused"], true);
    assert_eq!(after["pending"], result["pending"]);
    assert_eq!(a.ledger_id().unwrap(), ledger);
    assert!(receive(&a, &queued(&b, 1)).is_err());
}
#[cfg(windows)]
#[test]
fn real_http_mailbox_vault_preview_and_two_ledger_roundtrip() {
    use std::process::{Command, Stdio};
    let (_a, a) = temp();
    let (_b, b) = temp();
    let relay = tempfile::tempdir().unwrap();
    let mut service = Command::new("node")
        .arg("../relay/bodyledger-relay.mjs")
        .args(["--exit-on-stdin-close", "--port", "0", "--dir"])
        .arg(relay.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let address = std::io::BufReader::new(service.stdout.take().unwrap())
        .lines()
        .next()
        .unwrap()
        .unwrap();
    let record = save(
        &a,
        "profile",
        json!({"name":"test-account-plaintext-must-not-appear"}),
    );
    let unused = dispatch(
        &a,
        None,
        "create",
        json!({"server":address,"version":storage::revision(&a.connect().unwrap()).unwrap()}),
    )
    .unwrap();
    let old = state(&a);
    dispatch(
        &a,
        None,
        "unlink",
        json!({"version":storage::revision(&a.connect().unwrap()).unwrap()}),
    )
    .unwrap();
    assert!(get_key(None, &a).is_err());
    assert!(dispatch(
        &b,
        None,
        "preview",
        json!({"server":address,"code":unused["code"],"version":"new"})
    )
    .is_err());
    let code = dispatch(
        &a,
        None,
        "create",
        json!({"server":address,"version":storage::revision(&a.connect().unwrap()).unwrap()}),
    )
    .unwrap();
    let request = json!({"server":address,"code":code["code"],"version":"new"});
    assert_ne!(state(&a).room, old.room);
    let preview = dispatch(&b, None, "preview", request.clone()).unwrap();
    assert_eq!(preview["accepted"], 1);
    assert!(read(&b, s(&record, "id")).is_null());
    assert!(dispatch(&b, None, "preview", request).is_err());
    dispatch(&b, None, "join", preview).unwrap();
    assert_eq!(read(&b, s(&record, "id")), record);
    let meal = save(&b, "meal", rice(82));
    let mut edit = rice(80);
    edit["id"] = meal["id"].clone();
    edit["rev"] = meal["rev"].clone();
    save(&b, "meal", edit);
    drop(b);
    let b = Database::new(_b.path().join("ledger.sqlite3")).unwrap();
    // Simulate a crash after the relay accepted a message but before the
    // sender persisted its cursor. A second upload must be idempotent.
    Relay::new(&address)
        .unwrap()
        .post(&state(&b), &get_key(None, &b).unwrap(), &queued(&b, 2))
        .unwrap();
    sync_now(&b, None).unwrap();
    sync_now(&a, None).unwrap();
    let id = s(&meal, "id");
    assert_eq!(read(&a, id)["items"][0]["qty"], 80.);
    let mut change = rice(75);
    change["id"] = meal["id"].clone();
    change["rev"] = read(&a, id)["rev"].clone();
    a.call(
        "save",
        json!({"value":change,"kind":"meal","confirmed":true,"requestId":uuid()}),
        "agent",
    )
    .unwrap();
    sync_now(&a, None).unwrap();
    sync_now(&b, None).unwrap();
    assert_eq!(read(&b, id)["items"][0]["qty"], 75.);
    assert_eq!(public_status(&b).unwrap()["pending"], 0);
    let relay_bytes = std::fs::read(relay.path().join("mailbox.sqlite3")).unwrap();
    for secret in [
        s(&record, "name"),
        s(&code, "code"),
        "usda-168930",
        &get_key(None, &a).unwrap(),
    ] {
        assert!(!relay_bytes
            .windows(secret.len())
            .any(|part| part == secret.as_bytes()))
    }
    drop(service.stdin.take());
    service.wait().unwrap();
    save(&b, "daily", json!({"date":DAY,"sleep":7}));
    assert!(sync_now(&b, None).is_err());
    assert_eq!(public_status(&b).unwrap()["pending"], 1);
}
