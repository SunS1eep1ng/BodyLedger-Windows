//! Import and batch journal. Preview executes the same validated mutations as
//! commit, under a transaction that the caller always rolls back.
use crate::{
    files, legacy, nutrition,
    storage::{self, get, hash, history, now, revision, s, write, Database, Res},
    validate,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

const MACROS: [&str; 4] = ["kcal", "protein", "fat", "carbs"];
fn csv(text: &str) -> Res<Vec<Value>> {
    let mut input = csv::Reader::from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let headers = input.headers()?.clone();
    let mut out = Vec::new();
    for row in input.records() {
        let row = row?;
        let mut v = json!({});
        for (key, raw) in headers.iter().zip(row.iter()) {
            if raw.is_empty() {
                continue;
            }
            if key == "details_json" {
                v = serde_json::from_str(raw)?;
                break;
            }
            v[key] = match key {
                "items" | "days" => serde_json::from_str(raw)?,
                "name" | "note" | "id" | "code" | "barcode" | "time" | "alias" | "brand"
                | "package" | "flavor" | "state" | "phase" | "date" | "rules" | "background"
                | "preferences" | "baseline" | "sex" | "method" | "diet" | "limits" | "meal"
                | "cardioName" | "training"
                    if key != "training" || !matches!(raw, "true" | "false") =>
                {
                    json!(raw)
                }
                _ => serde_json::from_str(raw).unwrap_or_else(|_| json!(raw)),
            }
        }
        out.push(v)
    }
    Ok(out)
}
fn source(p: &Value) -> Res<(Vec<Value>, Value, String)> {
    let format = s(p, "format");
    let sources = ["log", "logText", "path", "text", "records"];
    if sources.iter().filter(|key| !p[**key].is_null()).count() != 1
        || p["log"].is_null() != p["library"].is_null()
        || p["logText"].is_null() != p["libraryText"].is_null()
        || !match format {
            "markdown" | "" => {
                p["log"].is_string()
                    || p["logText"].is_string()
                    || (format.is_empty() && p["records"].is_array())
            }
            "records" => p["records"].is_array(),
            "csv" | "json" => p["text"].is_string() || p["path"].is_string(),
            _ => false,
        }
    {
        return Err("请指定一种与 format 一致的完整数据源".into());
    }
    let mut report = json!({"warnings":[],"matchedDays":0,"incompleteFoods":0});
    let (records, fingerprint) = match format {
        "markdown" | "" if p["records"].is_null() => {
            let (log, library) = match (p["logText"].as_str(), p["libraryText"].as_str()) {
                (Some(a), Some(b)) => (a.to_owned(), b.to_owned()),
                (None, None) => (
                    files::read_text(files::filepath(p, "log", &["md"])?)?,
                    files::read_text(files::filepath(p, "library", &["md"])?)?,
                ),
                _ => return Err("追踪正文与食物库正文必须同时提供".into()),
            };
            let parsed = legacy::parse(
                log.trim_start_matches('\u{feff}'),
                library.trim_start_matches('\u{feff}'),
            )?;
            report = parsed["report"].clone();
            (
                parsed["records"].as_array().unwrap().clone(),
                hash(format!("{log}\0{library}").as_bytes()),
            )
        }
        "json" | "csv" | "records" | "" => {
            let text = if p["path"].is_string() {
                files::read_text(files::filepath(
                    p,
                    "path",
                    if format == "csv" { &["csv"] } else { &["json"] },
                )?)?
            } else if p["text"].is_string() {
                s(p, "text").to_owned()
            } else {
                p["records"].to_string()
            };
            let records = if format == "csv" {
                csv(&text)?
            } else {
                let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
                value
                    .as_array()
                    .or_else(|| value["records"].as_array())
                    .ok_or("请输入 records 数组")?
                    .clone()
            };
            (records, hash(text.as_bytes()))
        }
        _ => return Err("不支持的导入格式".into()),
    };
    if records.is_empty() || records.len() > 20000 {
        return Err("一次导入应为 1 至 20000 条记录".into());
    }
    for (key, kind) in [
        ("foods", "food"),
        ("meals", "meal"),
        ("targets", "target"),
        ("days", "daily"),
        ("measures", "measure"),
        ("profiles", "profile"),
    ] {
        if report[key].is_null() {
            report[key] = json!(records.iter().filter(|r| r["kind"] == kind).count());
        }
    }
    report["items"] = json!(records
        .iter()
        .filter_map(|r| r["items"].as_array())
        .map(Vec::len)
        .sum::<usize>());
    Ok((records, report, fingerprint))
}
fn equivalent(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Object(x), Value::Object(y)) => {
            x.iter().all(|(k, v)| equivalent(v, &b[k]))
                && y.iter().all(|(k, v)| equivalent(v, &a[k]))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(i, j)| equivalent(i, j))
        }
        _ => a == b,
    }
}
fn clean(v: &mut Value) {
    if let Some(o) = v.as_object_mut() {
        for k in [
            "legacyRaw",
            "legacyLine",
            "updatedAt",
            "createdAt",
            "rev",
            "origin",
            "id",
            "media",
            "startsAt",
        ] {
            o.remove(k);
        }
        o.retain(|_, v| !v.is_null());
        for item in o.values_mut() {
            clean(item)
        }
    } else if let Some(list) = v.as_array_mut() {
        for item in list {
            clean(item)
        }
    }
}
fn key(v: &Value) -> String {
    let d = s(v, "date");
    let n = s(v, "name");
    let k = s(v, "kind");
    let suffix = match k {
        "meal" if n.is_empty() => format!("{d}:time:{}", s(v, "time")),
        "meal" => format!("{d}:{n}"),
        "food" if !s(v, "barcode").is_empty() => format!("barcode:{}", s(v, "barcode")),
        "food" if !s(v, "code").is_empty() => format!("code:{}", s(v, "code")),
        "food" => format!("{}:{n}:{}", s(v, "brand"), s(v, "flavor")),
        "reminder" => format!("{}:{}:{}", s(v, "clock"), s(v, "topic"), s(v, "meal")),
        _ => d.to_owned(),
    };
    format!("{k}:{suffix}")
}
fn compatible(a: &Value, b: &Value) -> bool {
    if a["kind"] != b["kind"] {
        return false;
    }
    // Several independent entries can share a minute, or have no historical time.
    if a["kind"] == "meal" && s(a, "name").is_empty() && s(b, "name").is_empty() {
        return a["date"] == b["date"]
            && a["time"] == b["time"]
            && storage::portions(a) == storage::portions(b);
    }
    if a["kind"] == "measure" {
        if a["date"] != b["date"] {
            return false;
        }
        if !s(a, "time").is_empty() && !s(b, "time").is_empty() {
            return a["time"] == b["time"] || (a["include"] == true && b["include"] == true);
        }
        return equivalent(&a["weight"], &b["weight"])
            || (a["morning"] == true && b["morning"] == true);
    }
    key(a) == key(b)
}
pub(crate) fn normalized(c: &Connection, raw: &Value, ids: &HashMap<String, String>) -> Res<Value> {
    let k = s(raw, "kind");
    if !raw["id"].is_null()
        && (s(raw, "id").trim().is_empty()
            || s(raw, "id").len() > 200
            || s(raw, "id").chars().any(char::is_control))
    {
        return Err("来源 id 需为非空短字符串".into());
    }
    if raw.get("previewOnly").is_some() || raw.get("image").is_some() {
        return Err("导入不可使用试算或内嵌图片字段".into());
    }
    if !matches!(
        k,
        "measure" | "daily" | "target" | "food" | "meal" | "profile" | "reminder"
    ) {
        return Err("不支持的记录类别，照片请通过完整备份或专用操作迁移".into());
    }
    let mut v = raw.clone();
    if k == "meal" {
        let items = v["items"]
            .as_array_mut()
            .filter(|a| (1..=100).contains(&a.len()))
            .ok_or("每餐需有 1 至 100 项明细")?;
        for line in items.iter_mut() {
            if !line.is_object() {
                return Err("无效餐食行".into());
            }
            if let Some(mapped) = ids.get(s(line, "foodId")) {
                line["foodId"] = json!(mapped)
            }
        }
        if items.iter().all(|i| i["food"].is_object()) {
            // Preserve historical observations, but validate every field and
            // derive the meal total exclusively from the supplied line values.
            for i in items.iter_mut() {
                if s(i, "foodId").is_empty()
                    || !matches!(s(i, "unit"), "g" | "mL" | "个" | "份" | "粒" | "袋")
                    || !i["qty"].as_f64().is_some_and(|q| q > 0. && q <= 100000.)
                {
                    return Err("历史份量或单位无效".into());
                }
                let mut food = nutrition::food(&i["food"])?;
                for key in [
                    "id",
                    "kind",
                    "origin",
                    "updatedAt",
                    "createdAt",
                    "legacyRaw",
                ] {
                    if i["food"][key].is_string() {
                        food[key] = i["food"][key].clone()
                    }
                }
                for key in ["legacyLine", "rev"] {
                    if i["food"][key].is_u64() {
                        food[key] = i["food"][key].clone()
                    }
                }
                if i["food"]["temporary"] == true {
                    food["temporary"] = json!(true)
                }
                i["food"] = food;
                for field in MACROS.into_iter().chain([
                    "minKcal",
                    "maxKcal",
                    "creatine",
                    "fiber",
                    "sugar",
                    "saturated",
                    "sodium",
                    "totalCarbs",
                    "convertedQty",
                ]) {
                    if !i[field].is_null()
                        && !i[field].as_f64().is_some_and(|n| (0.0..=1e10).contains(&n))
                    {
                        return Err("历史营养值无效".into());
                    }
                }
                if i["minKcal"].is_null() != i["maxKcal"].is_null()
                    || i["minKcal"].as_f64() > i["maxKcal"].as_f64()
                {
                    return Err("估算区间无效".into());
                }
                if ["note", "legacyRaw", "source", "portion"]
                    .iter()
                    .any(|k| !i[*k].is_null() && !i[*k].is_string())
                    || (!i["foodRev"].is_null() && !i["foodRev"].is_u64())
                    || (i["unit"] == "粒" && i["qty"].as_f64().unwrap().fract() != 0.)
                {
                    return Err("历史明细格式无效".into());
                }
                i.as_object_mut().unwrap().retain(|key, _| {
                    matches!(
                        key.as_str(),
                        "qty"
                            | "foodId"
                            | "foodRev"
                            | "food"
                            | "unit"
                            | "portion"
                            | "note"
                            | "source"
                            | "kcal"
                            | "protein"
                            | "fat"
                            | "carbs"
                            | "legacyRaw"
                            | "legacyLine"
                            | "minKcal"
                            | "maxKcal"
                            | "creatine"
                            | "fiber"
                            | "sugar"
                            | "saturated"
                            | "sodium"
                            | "totalCarbs"
                            | "convertedQty"
                    )
                });
            }
            let mut result = nutrition::totals(items);
            validate::date(s(&v, "date"))?;
            nutrition::meal_fields(&v, None, &mut result)?;
            if (!v["note"].is_null() && !v["note"].is_string())
                || s(&v, "date") > chrono::Local::now().format("%Y-%m-%d").to_string().as_str()
            {
                return Err("请核对历史饮食记录的备注和日期".into());
            }
            for field in ["date", "items", "note"] {
                if let Some(val) = v.get(field) {
                    result[field] = val.clone()
                }
            }
            result["kind"] = json!("meal");
            return Ok(result);
        }
        if items.iter().any(|i| !i["food"].is_null()) {
            return Err("同一餐不可混用历史快照与现算明细".into());
        }
    }
    let mut out = match k {
        "meal" => storage::validate_record(c, &v, k, None)?,
        "target" => nutrition::target(&v)?,
        "food" => nutrition::food(&v)?,
        "reminder" => crate::reminders::rule(&v)?,
        _ => validate::other(&v, k)?,
    };
    if matches!(k, "target" | "daily" | "measure") {
        validate::date(s(&v, "date"))?;
        out["date"] = v["date"].clone()
    }
    out["kind"] = json!(k);
    for field in ["legacyRaw", "legacyLine", "legacyTotals"] {
        if let Some(val) = v.get(field) {
            out[field] = val.clone()
        }
    }
    for (key, value) in raw.as_object().unwrap() {
        if !value.is_null()
            && !value.as_str().is_some_and(|v| v.trim().is_empty())
            && !out.as_object().unwrap().contains_key(key)
            && !matches!(
                key.as_str(),
                "id" | "rev" | "origin" | "updatedAt" | "createdAt" | "media" | "startsAt"
            )
        {
            return Err(format!("未识别 {k} 字段 {key}").into());
        }
    }
    Ok(out)
}

struct Tombstone {
    kind: String,
    rev: i64,
    from_rollback: bool,
}

// A manual delete and an import rollback both leave a deleted row. Only the
// exact revision produced by undoing its import may be reused for a new import.
fn tombstones(c: &Connection) -> Res<HashMap<String, Tombstone>> {
    let mut deleted = HashMap::new();
    let mut q = c.prepare(
        "SELECT r.id,r.kind,r.rev,
                r.rev=2 AND json_extract(i.report,'$.changes') IS NULL
                AND coalesce(json_extract(i.report,'$.status'),'')='undone'
         FROM records r LEFT JOIN imports i ON i.id=r.batch WHERE r.deleted=1",
    )?;
    for item in q.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Tombstone {
                kind: r.get(1)?,
                rev: r.get(2)?,
                from_rollback: r.get(3)?,
            },
        ))
    })? {
        let (id, row) = item?;
        deleted.insert(id, row);
    }
    if !deleted.is_empty() {
        // records.batch on pre-existing rows may point at their first import.
        // Match later rollbacks by the journal's member ID and final revision.
        let mut members = c.prepare(
            "SELECT json_extract(m.value,'$.id'),json_extract(m.value,'$.rev')
             FROM imports i, json_each(i.report,'$.changes') m
             WHERE json_extract(i.report,'$.status')='undone'
             AND json_extract(i.report,'$.type')='import'",
        )?;
        for member in
            members.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        {
            let (id, rev) = member?;
            if let Some(row) = deleted.get_mut(&id) {
                row.from_rollback |= rev.checked_add(1) == Some(row.rev);
            }
        }
    }
    Ok(deleted)
}

fn import_id(kind: &str, identity: &str, content: &str) -> String {
    format!(
        "import-{}",
        &hash(format!("{kind}:{identity}:{content}").as_bytes())[..32]
    )
}

fn publish(
    c: &Connection,
    mut row: Value,
    id: &str,
    old: Option<&Value>,
    batch: &str,
    actor: &str,
    start: i64,
) -> Res<Value> {
    let prev = c
        .query_row("SELECT rev,kind FROM records WHERE id=?", [id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })
        .optional()?;
    if prev.as_ref().is_some_and(|(_, k)| k != s(&row, "kind")) {
        return Err("记录类别不匹配".into());
    }
    row["id"] = json!(id);
    row["rev"] = json!(prev.map_or(1, |(rev, _)| rev + 1));
    row["origin"] = json!(actor);
    row["createdAt"] = old
        .and_then(|v| v.get("createdAt"))
        .cloned()
        .unwrap_or_else(|| json!(now()));
    row["updatedAt"] = json!(now());
    if let Some(media) = old.and_then(|r| r.get("media")) {
        row["media"] = media.clone()
    }
    write(c, &row, false, Some(batch))?;
    // Several source rows may complement a single record. Keep the first
    // prior body and advance the same transaction's event to the final rev.
    if old.is_none()
        || c.execute(
            "UPDATE history SET after_rev=? WHERE seq>? AND record_id=? AND action='import'",
            params![row["rev"].as_i64(), start, id],
        )? == 0
    {
        history(c, "import", actor, old, &row, false)?;
    }
    Ok(row)
}
pub(crate) fn journal(c: &Connection, id: &str, kind: &str, start: i64, report: &Value) -> Res<()> {
    let mut q = c.prepare("SELECT record_id,after_rev FROM history WHERE seq>? ORDER BY seq")?;
    let mut seen = HashSet::new();
    let mut changes = vec![];
    for row in q.query_map([start], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })? {
        let (id, rev) = row?;
        if !seen.insert(id.clone()) {
            return Err("同一批次不可多次更改同一条记录，请合并更改后再提交".into());
        }
        changes.push(json!({"id":id,"rev":rev}));
    }
    let entry = json!({"type":kind,"status":"active","changes":changes,"summary":report});
    c.execute(
        "INSERT INTO imports VALUES(?,?,?)",
        params![id, now(), entry.to_string()],
    )?;
    Ok(())
}
pub(crate) fn seq(c: &Connection) -> Res<i64> {
    Ok(c.query_row("SELECT COALESCE(MAX(seq),0) FROM history", [], |r| r.get(0))?)
}
pub(crate) fn ticket(c: &Connection, p: &Value, scope: &str, stamp: &str) -> Res<String> {
    let v = json!([
        revision(c)?,
        scope,
        p["format"],
        stamp,
        p["strategy"],
        p["resolutions"],
        p["operations"]
    ]);
    Ok(hash(v.to_string().as_bytes()))
}

fn diffs(old: &Value, incoming: &Value) -> (Vec<String>, Vec<String>) {
    let mut a = old.clone();
    let mut b = incoming.clone();
    clean(&mut a);
    clean(&mut b);
    let mut conflicts = vec![];
    let mut missing = vec![];
    for (field, value) in b.as_object().unwrap() {
        if a[field].is_null() {
            missing.push(field.clone())
        } else if !equivalent(&a[field], value) {
            conflicts.push(field.clone())
        }
    }
    (conflicts, missing)
}
pub fn run(db: &Database, c: &Connection, action: &str, p: &Value, actor: &str) -> Res<Value> {
    let commit = action == "import.commit";
    let (records, mut report, stamp) = match source(p) {
        Ok(data) => data,
        Err(e) if !commit && !e.is::<std::io::Error>() => {
            return Ok(
                json!({"version":revision(c)?,"canCommit":false,"changes":[],
            "report":{"added":0,"updated":0,"duplicates":0,"kept":0,"conflicts":0,"warnings":[],"missing":[],"unrecognized":[{"index":0,"reason":e.to_string()}],"nutrition":[]}}),
            )
        }
        Err(e) => return Err(e),
    };
    let batch = ticket(c, p, "import", &stamp)?;
    if commit && p["batch"] != batch {
        return Err("预检后来源或账本已更新，请重新预检".into());
    }
    let mode = s(p, "strategy");
    if !matches!(mode, "" | "safe" | "missing" | "keep" | "merge") {
        return Err("未知导入策略".into());
    }
    let mut choices = HashMap::new();
    for choice in p["resolutions"].as_array().into_iter().flatten() {
        let i = choice["index"].as_u64().ok_or("缺少冲突行号")? as usize;
        if i >= records.len()
            || !matches!(
                s(choice, "action"),
                "keep" | "merge" | "overwrite" | "duplicate"
            )
            || choices.insert(i, choice).is_some()
        {
            return Err("冲突选择重复或无效".into());
        }
    }
    let start = seq(c)?;
    let before = storage::rows(c)?;
    let mut existing: Vec<_> = before.iter().filter(|r| r["rev"] != 0).cloned().collect();
    let mut deleted = tombstones(c)?;
    let mut affected = HashSet::new();
    let mut ids = HashMap::new();
    let mut order: Vec<_> = records.iter().enumerate().collect();
    order.sort_by_key(|(_, r)| r["kind"] == "meal");
    let (mut added, mut updated, mut duplicates, mut kept, mut pending) = (0, 0, 0, 0, 0);
    let mut changes = vec![];
    let mut missing = vec![];
    let mut invalid = vec![];
    let mut dates = BTreeSet::new();
    let legacy = p["log"].is_string() || p["logText"].is_string();
    let mut backup = None;
    let mut seen_source = HashSet::new();
    for (i, raw) in order {
        let original = s(raw, "id");
        if !original.is_empty() && !seen_source.insert(original) {
            invalid.push(json!({"index":i,"reason":"来源编号重复"}));
            continue;
        }
        let kind = s(raw, "kind");
        let normalized_row = normalized(c, raw, &ids);
        let row = normalized_row.as_ref().unwrap_or(raw);
        let auto_id = if original.starts_with("legacy-") && legacy {
            original.to_string()
        } else if original.is_empty() {
            import_id(kind, &key(row), &row.to_string())
        } else if original.starts_with("legacy-meal-") {
            import_id(kind, &key(row), "")
        } else {
            import_id(kind, original, "")
        };
        let choice = choices.get(&i).copied().unwrap_or(&Value::Null);
        let removed = [original, auto_id.as_str()]
            .into_iter()
            .filter_map(|key| deleted.get_key_value(key))
            .find(|(_, t)| t.kind == kind && !t.from_rollback);
        // Snapshot imports can bypass the live food lookup. Check their links
        // here as well, without altering stored historical meals.
        let missing_food = if kind == "meal" {
            raw["items"]
                .as_array()
                .into_iter()
                .flatten()
                .find_map(|line| {
                    let source = s(line, "foodId");
                    let mapped = ids.get(source).map(String::as_str).unwrap_or(source);
                    deleted
                        .get_key_value(mapped)
                        .or_else(|| deleted.get_key_value(&import_id("food", source, "")))
                        .filter(|(_, t)| t.kind == "food")
                })
        } else {
            None
        };
        if let Some((blocked_id, t)) = removed.or(missing_food) {
            if matches!(kind, "meal" | "daily") && validate::date(s(raw, "date")).is_ok() {
                dates.insert(s(raw, "date").to_owned());
            }
            let reference = removed.is_none();
            let reason = if reference {
                "餐食引用的食品已删除，请先恢复食品再导入"
            } else {
                "保留已删除的记录，如需重导请先恢复原记录"
            };
            let conflict = !matches!(s(choice, "action"), "" | "keep");
            if conflict {
                pending += 1
            } else {
                duplicates += 1
            }
            if !original.is_empty() && kind == "food" {
                ids.insert(original.to_owned(), blocked_id.clone());
            }
            changes.push(json!({"index":i,"kind":kind,"date":raw["date"],"time":raw["time"],"name":raw["name"],"sourceId":original,
                "id":if reference{&auto_id}else{blocked_id},"deletedId":blocked_id,"deletedRev":t.rev,
                "action":if conflict{"conflict"}else{"skip"},"reason":reason,
                "reasonCode":if reference{"DELETED_FOOD_REFERENCE"}else{"DELETED_RECORD"}}));
            report["warnings"]
                .as_array_mut()
                .unwrap()
                .push(json!(format!("来源 {i}：{reason}")));
            continue;
        }
        let mut row = match normalized_row {
            Ok(row) => row,
            Err(e) => {
                invalid.push(json!({"index":i,"kind":raw["kind"],"reason":e.to_string()}));
                continue;
            }
        };
        if kind == "meal" || kind == "daily" {
            dates.insert(s(&row, "date").to_owned());
        }
        if kind == "food" {
            for key in MACROS {
                if row[key].is_null() {
                    missing.push(json!({"index":i,"field":key}))
                }
            }
        }
        if kind == "meal" {
            for (n, item) in row["items"].as_array().unwrap().iter().enumerate() {
                for key in MACROS {
                    if item[key].is_null() {
                        missing.push(json!({"index":i,"line":n,"field":key}))
                    }
                }
            }
        }
        let mut id = auto_id.clone();
        let forced = s(choice, "id");
        let candidate = existing.iter().find(|r| {
            r["kind"] == kind
                && ((!original.is_empty()
                    && r["id"] == original
                    && (!original.starts_with("legacy-meal-") || r["name"] == row["name"]))
                    || (r["id"] == auto_id
                        && (!legacy || kind != "meal" || r["name"] == row["name"])))
        });
        let matches: Vec<_> = existing.iter().filter(|r| compatible(r, &row)).collect();
        let exact = matches
            .iter()
            .find(|r| {
                let (a, b) = diffs(r, &row);
                a.is_empty() && b.is_empty()
            })
            .copied();
        let old = if !forced.is_empty() {
            Some(
                candidate
                    .filter(|r| r["id"] == forced)
                    .or_else(|| matches.iter().copied().find(|r| r["id"] == forced))
                    .ok_or("指定的冲突记录不匹配")?,
            )
        } else {
            candidate.or(exact).or_else(|| matches.first().copied())
        };
        let mut entry = json!({"index":i,"kind":kind,"date":row["date"],"time":row["time"],"name":row["name"],"sourceId":original});
        let mut prior = None;
        let mut op = "add";
        if let Some(old) = old {
            id = s(old, "id").to_owned();
            let (conflict, gaps) = diffs(old, &row);
            let identical = conflict.is_empty() && gaps.is_empty();
            let same_weight = kind == "measure"
                && (s(&row, "time").is_empty()
                    || s(old, "time").is_empty()
                    || row["time"] == old["time"])
                && row["weight"].is_number()
                && equivalent(&row["weight"], &old["weight"])
                && row["date"] == old["date"]
                && conflict
                    .iter()
                    .chain(gaps.iter())
                    .all(|f| matches!(f.as_str(), "time" | "note" | "morning" | "include"));
            entry["existingId"] = json!(id);
            entry["rev"] = old["rev"].clone();
            let ambiguous =
                candidate.is_none() && exact.is_none() && matches.len() > 1 && forced.is_empty();
            if ambiguous {
                entry["candidates"] = json!(matches.iter().map(|r| &r["id"]).collect::<Vec<_>>());
            }
            let selected = s(choice, "action");
            op = match selected {
                "duplicate" if matches!(kind, "food" | "measure" | "meal" | "reminder") => {
                    "duplicate"
                }
                "duplicate" => return Err("单例记录不允许重复，请选择保留或合并".into()),
                "keep" => "keep",
                "merge" | "overwrite" if ambiguous => "conflict",
                "merge" | "overwrite" => selected,
                _ if identical || same_weight => "skip",
                _ if matches!(mode, "missing" | "keep") => "keep",
                _ if ambiguous => "conflict",
                _ if conflict.is_empty() || mode == "merge" => "merge",
                _ => "conflict",
            };
            if op != "skip" || !identical {
                if op == "skip" && same_weight {
                    report["warnings"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!(format!(
                            "{} 同日同体重，保留原称重及均值设置。可展开核对备注与测量条件。",
                            s(&row, "date")
                        )));
                }
                entry["fields"] = json!(conflict);
                entry["complementary"] = json!(gaps);
                let mut differences = json!({});
                for field in conflict.iter().chain(gaps.iter()) {
                    if field == "items" {
                        differences[field] =
                            json!({"existing":old["items"],"incoming":row["items"]});
                    } else {
                        differences[field] = json!({"existing":old[field],"incoming":row[field]});
                    }
                }
                entry["differences"] = differences;
            }
            if op == "merge" {
                let mut merged = old.clone();
                for name in &gaps {
                    // Derived meal totals always follow the chosen snapshot.
                    if kind == "meal" && MACROS.contains(&name.as_str()) {
                        continue;
                    }
                    merged[name] = row[name].clone()
                }
                if gaps.is_empty() {
                    op = "keep"
                } else {
                    // Filling a missing kJ value, fiber, or total carbohydrate
                    // can recalculate a field that the user already booked.
                    // Compare in reverse to catch removed fields as well.
                    match normalized(c, &merged, &ids) {
                        Ok(proposed) => {
                            let (mut changed, removed) = diffs(&proposed, old);
                            changed.extend(removed);
                            if changed.is_empty() {
                                row = proposed;
                            } else {
                                op = "conflict";
                                entry["reasonCode"] = json!("MERGE_WOULD_OVERWRITE");
                                entry["reason"] =
                                    json!("补全字段会改变已有值，请保留原记录或明确覆盖");
                                for field in &changed {
                                    entry["differences"][field]["existing"] = old[field].clone();
                                    entry["differences"][field]["incoming"] = row[field].clone();
                                    entry["differences"][field]["merged"] = proposed[field].clone();
                                    let fields = entry["fields"].as_array_mut().unwrap();
                                    if !fields.contains(&json!(field)) {
                                        fields.push(json!(field));
                                    }
                                }
                            }
                        }
                        Err(error) => {
                            op = "conflict";
                            entry["reasonCode"] = json!("INCOMPATIBLE_MERGE");
                            entry["reason"] = json!(format!(
                                "补全字段后校验失败，请保留原记录或明确覆盖：{error}"
                            ));
                        }
                    }
                }
            }
            if op == "duplicate" {
                id = format!("import-{}-{i}", &batch[..24]);
            }
            if matches!(op, "merge" | "overwrite") {
                if kind == "meal" {
                    dates.insert(s(old, "date").to_owned());
                }
                prior = Some(old.clone())
            }
            match op {
                "keep" => kept += 1,
                "skip" => duplicates += 1,
                "conflict" => pending += 1,
                _ => (),
            }
        }
        if op == "add" && existing.iter().any(|r| r["id"] == id) {
            id = format!("import-{}-{i}", &batch[..24]);
        }
        if !original.is_empty() {
            ids.insert(original.to_string(), id.clone());
        }
        entry["action"] = json!(op);
        entry["id"] = json!(id);
        changes.push(entry);
        if !matches!(op, "add" | "merge" | "overwrite" | "duplicate") {
            continue;
        }
        if kind == "measure"
            && row["include"] == true
            && storage::has_morning(c, s(&row, "date"), &id)?
        {
            invalid.push(json!({"index":i,"kind":kind,"reason":"同日只允许一条有效晨重，保留已有记录或将新增测量的 include 设为 false"}));
            continue;
        }
        if commit && backup.is_none() && p["autoBackup"] != false {
            backup = Some(files::snapshot(db)?)
        }
        let actor = if actor == "desktop" && legacy {
            "legacy"
        } else {
            actor
        };
        let saved = publish(c, row, &id, prior.as_ref(), &batch, actor, start)?;
        deleted.remove(&id);
        let first_change = affected.insert(id.clone());
        if prior.is_some() {
            if first_change {
                updated += 1;
            }
            existing.retain(|r| r["id"] != id)
        } else {
            added += 1
        }
        existing.push(saved);
    }
    let mut daily = vec![];
    for day in dates {
        let total = |data: &[Value]| {
            nutrition::totals(
                &data
                    .iter()
                    .filter(|r| r["kind"] == "meal" && r["date"] == day)
                    .cloned()
                    .collect::<Vec<_>>(),
            )
        };
        let a = total(&before);
        let b = total(&existing);
        let expected = records
            .iter()
            .find(|r| r["kind"] == "daily" && r["date"] == day)
            .map(|r| &r["legacyTotals"])
            .unwrap_or(&Value::Null);
        let mut delta = json!({});
        let mut discrepancy = json!({});
        for key in MACROS {
            let difference = |left: &Value, right: &Value| {
                left[key]
                    .as_f64()
                    .zip(right[key].as_f64())
                    .map(|(x, y)| ((x - y) * 100.).round() / 100.)
            };
            delta[key] = json!(difference(&b, &a));
            discrepancy[key] = json!(difference(&b, expected));
        }
        daily.push(json!({"date":day,"before":a,"after":b,"change":delta,"expected":expected,"difference":discrepancy}))
    }
    report["added"] = json!(added);
    report["updated"] = json!(updated);
    report["duplicates"] = json!(duplicates);
    report["kept"] = json!(kept);
    report["conflicts"] = json!(pending);
    report["missing"] = json!(missing);
    report["unrecognized"] = json!(invalid);
    report["nutrition"] = json!(daily);
    if !commit {
        // Exercise the same journal constraints even during dry runs.
        if added + updated > 0 {
            journal(c, &batch, "import", start, &report)?;
        }
        return Ok(
            json!({"batch":batch,"version":revision(c)?,"report":report,"changes":changes,"canCommit":pending==0&&invalid.is_empty()}),
        );
    }
    if pending > 0 || !invalid.is_empty() {
        return Err("仍有未处理冲突或无效记录，请逐项解决或选择仅新增缺失记录".into());
    }
    if added + updated > 0 {
        journal(c, &batch, "import", start, &report)?;
    }
    if actor == "desktop" {
        return Ok(report);
    }
    Ok(json!({"batch":batch,"report":report,"backup":backup,"unchanged":added+updated==0}))
}

pub fn history_list(c: &Connection, p: &Value) -> Res<Value> {
    let mut out = vec![];
    let mut q=c.prepare("SELECT id,at,report FROM imports WHERE (?1='' OR id=?1) ORDER BY rowid DESC LIMIT ?2 OFFSET ?3")?;
    for item in q.query_map(
        params![
            s(p, "batch"),
            p["limit"].as_u64().unwrap_or(50).min(500) as i64,
            p["offset"].as_i64().unwrap_or(0)
        ],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        },
    )? {
        let (id, at, text) = item?;
        let data: Value = serde_json::from_str(&text)?;
        let mut row = json!({"batch":id,"at":at,"type":data["type"].as_str().unwrap_or("import"),"status":data["status"].as_str().unwrap_or("active"),"report":data.get("summary").unwrap_or(&data)});
        if !s(p, "batch").is_empty() {
            row["changes"] = data["changes"].clone()
        }
        out.push(row)
    }
    Ok(json!({"batches":out,"version":revision(c)?}))
}

pub fn rollback(db: &Database, c: &Connection, p: &Value, actor: &str) -> Res<Value> {
    let id = s(p, "batch");
    let text: String = c
        .query_row("SELECT report FROM imports WHERE id=?", [id], |r| r.get(0))
        .optional()?
        .ok_or("找不到此批次")?;
    let mut entry: Value = serde_json::from_str(&text)?;
    if entry["status"] == "undone" {
        return Err("批次已经回退".into());
    }
    let legacy = !entry["changes"].is_array();
    let changes = if legacy {
        c.prepare("SELECT id FROM records WHERE batch=?")?
            .query_map([id], |r| Ok(json!({"id":r.get::<_,String>(0)?,"rev":1})))?
            .collect::<Result<Vec<_>, _>>()?
    } else {
        entry["changes"].as_array().unwrap().clone()
    };
    let ids: HashSet<_> = changes.iter().map(|v| s(v, "id")).collect();
    let mut foods = HashSet::new();
    for item in &changes {
        let key = s(item, "id");
        let (rev, k): (i64, String) =
            c.query_row("SELECT rev,kind FROM records WHERE id=?", [key], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        if item["rev"] != rev {
            return Err("该批次记录已更新，不能覆盖后续编辑".into());
        }
        if k == "food"
            && (legacy
                || c.query_row(
                    "SELECT prior IS NULL FROM history WHERE record_id=? ORDER BY seq DESC LIMIT 1",
                    [key],
                    |r| r.get::<_, bool>(0),
                )?)
        {
            foods.insert(key);
        }
    }
    if !foods.is_empty()
        && storage::rows(c)?.iter().any(|r| {
            r["kind"] == "meal"
                && !ids.contains(s(r, "id"))
                && r["items"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|i| foods.contains(s(i, "foodId"))))
        })
    {
        return Err("该批次食物被其他餐食引用，请先核对依赖".into());
    }
    let backup = files::snapshot(db)?;
    let mut removed = 0;
    for item in changes.iter().rev() {
        let key = s(item, "id");
        if legacy {
            let mut row = get(c, key)?.ok_or("旧记录已变化")?;
            let before = row.clone();
            row["rev"] = json!(2);
            write(c, &row, true, None)?;
            history(c, "undo", actor, Some(&before), &row, true)?;
        } else {
            storage::undo(c, item, actor)?;
        }
        if get(c, key)?.is_none() {
            removed += 1
        }
    }
    entry["status"] = json!("undone");
    entry["undoneAt"] = json!(now());
    c.execute(
        "UPDATE imports SET report=? WHERE id=?",
        params![entry.to_string(), id],
    )?;
    Ok(json!({"batch":id,"removed":removed,"restored":changes.len()-removed,"backup":backup}))
}
