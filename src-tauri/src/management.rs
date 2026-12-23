//! Operations shared by desktop and full management clients.
use crate::{
    files, imports, nutrition,
    storage::{self, change, current, get, history, now, revision, rows, s, write, Database, Res},
    summary, validate,
};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
fn query(c: &Connection, p: &Value) -> Res<Value> {
    let kind = s(p, "kind");
    let deleted = p["deleted"] == true;
    let data = if deleted {
        c.prepare("SELECT body FROM records WHERE deleted=1 ORDER BY updated DESC")?
            .query_map([], |r| r.get::<_, String>(0))?
            .map(|v| Ok(serde_json::from_str(&v?)?))
            .collect::<Res<Vec<Value>>>()?
    } else {
        rows(c)?
    };
    let mut found = Vec::new();
    for item in data {
        if (!kind.is_empty() && item["kind"] != kind)
            || (!s(p, "id").is_empty() && p["id"] != item["id"])
            || (!s(p, "date").is_empty() && p["date"] != item["date"])
            || (!s(p, "start").is_empty() && s(&item, "date") < s(p, "start"))
            || (!s(p, "end").is_empty() && s(&item, "date") > s(p, "end"))
        {
            continue;
        }
        if p["ids"]
            .as_array()
            .is_some_and(|a| !a.contains(&item["id"]))
        {
            continue;
        }
        if !s(p, "query").is_empty()
            && ![
                "name", "brand", "code", "barcode", "alias", "flavor", "state",
            ]
            .iter()
            .any(|f| {
                s(&item, f)
                    .to_lowercase()
                    .contains(&s(p, "query").to_lowercase())
            })
        {
            continue;
        }
        found.push(item)
    }
    let count = found.len();
    let offset = p["offset"].as_u64().unwrap_or(0) as usize;
    let records: Vec<_> = found
        .into_iter()
        .skip(offset)
        .take(p["limit"].as_u64().unwrap_or(50).clamp(1, 500) as usize)
        .collect();
    Ok(json!({"records":records,"count":count,"deleted":deleted,"version":revision(c)?}))
}

pub(crate) fn verify_restored(c: &Connection) -> Res<()> {
    let mut q = c.prepare("SELECT id,kind,day,rev,body FROM records")?;
    let mut cursor = q.query([])?;
    while let Some(row) = cursor.next()? {
        let v: Value = serde_json::from_str(&row.get::<_, String>(4)?)?;
        let k = row.get::<_, String>(1)?;
        if v["id"] != row.get::<_, String>(0)?
            || v["kind"] != k
            || s(&v, "date") != row.get::<_, String>(2)?
            || v["rev"] != row.get::<_, i64>(3)?
        {
            return Err("备份记录标识或版本不一致".into());
        }
        match k.as_str() {
            "promptState" => {
                validate::date(s(&v, "date"))?;
            }
            "photo" => {
                validate::date(s(&v, "date"))?;
                validate::other(&v, "photo")?;
                if !v["media"].is_string() {
                    return Err("备份缺少照片".into());
                }
            }
            _ => {
                imports::normalized(c, &v, &Default::default())
                    .map_err(|e| format!("备份记录无效：{e}"))?;
            }
        }
    }
    let invalid:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM imports WHERE NOT json_valid(report)) OR EXISTS(SELECT 1 FROM history WHERE prior IS NOT NULL AND NOT json_valid(prior)) OR EXISTS(SELECT 1 FROM receipts WHERE NOT json_valid(result))",[],|r|r.get(0))?;
    if invalid || check(c)?["consistent"] != true {
        return Err("备份数据一致性检查失败，当前账本未改变".into());
    }
    Ok(())
}
fn check(c: &Connection) -> Res<Value> {
    let sql: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    let data = rows(c)?;
    let mut issues = vec![];
    let mut fixes = vec![];
    let mut groups = BTreeMap::<String, Vec<Value>>::new();
    let mut morning = HashSet::new();
    for r in &data {
        let id = s(r, "id");
        let name = s(r, "name");
        let mut keys = vec![];
        if r["kind"] == "measure" && r["include"] == true {
            let day = s(r, "date");
            if !morning.insert(day) {
                issues.push(
                    json!({"id":id,"date":day,"reason":"同日存在多条计入均值的晨重，请保留一条"}),
                )
            }
        }
        match s(r, "kind") {
            "meal" => {
                if let Some(lines) = r["items"].as_array() {
                    let total = nutrition::totals(lines);
                    if ["kcal", "fat", "protein", "carbs"]
                        .iter()
                        .any(|k| total[*k].as_f64() != r[*k].as_f64())
                    {
                        issues.push(
                            json!({"id":id,"reason":"餐食合计与历史明细不同","expected":total}),
                        );
                        fixes.push(json!({"action":"recalculate","id":id,"rev":r["rev"]}))
                    }
                    let portion = storage::portions(r);
                    keys.push(format!("meal:{}:{name}:{portion:?}", s(r, "date")))
                } else {
                    issues.push(json!({"id":id,"reason":"缺少餐食明细"}))
                }
            }
            "food" => {
                if !s(r, "barcode").is_empty() {
                    keys.push(format!("barcode:{}", s(r, "barcode")))
                }
                keys.push(
                    format!("food:{}:{name}:{}", s(r, "brand"), s(r, "flavor"))
                        .to_lowercase()
                        .replace(' ', ""),
                );
                if nutrition::food(r).is_err() {
                    issues.push(json!({"id":id,"reason":"食品标签需核对"}))
                }
            }
            "measure" if r["weight"].is_number() => keys.push(format!(
                "weight:{}:{}",
                s(r, "date"),
                r["weight"].as_f64().unwrap()
            )),
            _ => (),
        }
        if r["media"].is_string()
            && !c.query_row(
                "SELECT EXISTS(SELECT 1 FROM images WHERE id=?)",
                [s(r, "media")],
                |row| row.get::<_, bool>(0),
            )?
        {
            issues.push(json!({"id":id,"reason":"缺少图片附件"}))
        }
        for key in keys {
            groups.entry(key).or_default().push(
                json!({"id":id,"rev":r["rev"],"kind":r["kind"],"name":r["name"],"date":r["date"],"time":r["time"]}),
            )
        }
    }
    let duplicates: Vec<_> = groups.into_values().filter(|list| list.len() > 1).collect();
    Ok(
        json!({"version":revision(c)?,"sqlite":sql,"consistent":sql=="ok"&&issues.is_empty(),"issues":issues,"duplicates":duplicates,"repairPreview":fixes}),
    )
}

fn snapshot(c: &Connection, mut meal: Value, old: Option<&Value>, actor: &str) -> Res<Value> {
    validate::date(s(&meal, "date"))?;
    if s(&meal, "date") > chrono::Local::now().format("%Y-%m-%d").to_string().as_str() {
        return Err("饮食记录不能移到未来日期".into());
    }
    let total = nutrition::totals(
        meal["items"]
            .as_array()
            .filter(|a| (1..=100).contains(&a.len()))
            .ok_or("餐食需保留 1 至 100 条明细")?,
    );
    meal.as_object_mut()
        .unwrap()
        .extend(total.as_object().unwrap().clone());
    meal["updatedAt"] = json!(now());
    meal["origin"] = json!(actor);
    if let Some(previous) = old {
        meal["rev"] = json!(previous["rev"].as_i64().unwrap() + 1)
    } else {
        meal["rev"] = json!(1);
        meal["id"] = json!(uuid::Uuid::new_v4());
        meal["createdAt"] = json!(now())
    }
    write(c, &meal, false, None)?;
    history(c, "save", actor, old, &meal, false)?;
    Ok(meal)
}
fn meal_action(c: &Connection, op: &Value, actor: &str) -> Res<Vec<Value>> {
    let old = current(c, op, "meal")?.ok_or("需要原餐 id、rev")?;
    let mut meal = old.clone();
    let mut results = vec![];
    match s(op, "action") {
        "move" => {
            meal["date"] = op["date"].clone();
            nutrition::meal_fields(op, Some(&old), &mut meal)?;
        }
        "recalculate" => (),
        "item" => {
            let index = op["index"].as_u64().ok_or("缺少明细 index")? as usize;
            let mut input = old.clone();
            let lines = input["items"].as_array_mut().unwrap();
            if index >= lines.len() {
                return Err("餐食行号超出范围".into());
            }
            for (i, line) in lines.iter_mut().enumerate() {
                line["index"] = json!(i)
            }
            if op["remove"] == true {
                lines.remove(index);
            } else {
                let patch = op["value"].as_object().ok_or("请传入要修改的明细字段")?;
                let line = &mut lines[index];
                if patch.contains_key("foodId") && op["value"]["foodId"] != line["foodId"] {
                    *line = json!({"qty":line["qty"],"unit":line["unit"]})
                }
                for (field, v) in patch {
                    if !matches!(
                        field.as_str(),
                        "foodId" | "foodRev" | "qty" | "unit" | "note" | "temporary"
                    ) {
                        return Err("不支持的明细字段".into());
                    }
                    line[field] = v.clone()
                }
            }
            let saved = change(c, &json!({"kind":"meal","value":input}), "save", actor)?;
            return Ok(vec![saved]);
        }
        "split" => {
            let indices: HashSet<usize> = op["indices"]
                .as_array()
                .ok_or("缺少拆分行号")?
                .iter()
                .map(|n| n.as_u64().map(|x| x as usize).ok_or("无效行号"))
                .collect::<Result<_, _>>()?;
            let lines = old["items"].as_array().unwrap();
            if indices.iter().any(|i| *i >= lines.len())
                || indices.is_empty()
                || indices.len() >= lines.len()
            {
                return Err("须拆出部分有效明细".into());
            }
            let mut other =
                json!({"kind":"meal","date":op.get("date").unwrap_or(&old["date"]),"items":[]});
            nutrition::meal_fields(op, Some(&old), &mut other)?;
            meal["items"] = json!([]);
            for (i, line) in lines.iter().enumerate() {
                let dst = if indices.contains(&i) {
                    &mut other
                } else {
                    &mut meal
                };
                dst["items"].as_array_mut().unwrap().push(line.clone());
            }
            results.push(snapshot(c, other, None, actor)?);
        }
        "mergeMeals" => {
            let other = current(c, &op["other"], "meal")?.ok_or("请提供另一餐 id 和 rev")?;
            if old["id"] == other["id"] {
                return Err("不可合并自身".into());
            }
            meal["items"]
                .as_array_mut()
                .unwrap()
                .extend(other["items"].as_array().unwrap().clone());
            if !s(&other, "note").is_empty() {
                meal["note"] = json!(format!("{}\n{}", s(&old, "note"), s(&other, "note")).trim())
            }
            results.push(change(
                c,
                &json!({"kind":"meal","value":other}),
                "delete",
                actor,
            )?);
        }
        _ => return Err("不支持的餐食操作".into()),
    }
    results.insert(0, snapshot(c, meal, Some(&old), actor)?);
    Ok(results)
}
fn merge_food(c: &Connection, op: &Value, actor: &str) -> Res<Vec<Value>> {
    let keep = current(c, op, "food")?.ok_or("需要保留的食品 id 和 rev")?;
    let other = current(c, &op["other"], "food")?.ok_or("需要合并的食品 id 和 rev")?;
    if keep["id"] == other["id"] || keep["archived"] == true {
        return Err("请选择不同且有效的目标食品".into());
    }
    let mut patch = keep.clone();
    for key in ["brand", "barcode", "package", "note", "flavor"] {
        if patch[key].is_null() && other[key].is_string() {
            patch[key] = other[key].clone()
        }
    }
    patch["alias"] = json!([
        s(&keep, "alias"),
        s(&other, "name"),
        s(&other, "alias"),
        s(&other, "code")
    ]
    .join(" ")
    .trim());
    let a = change(c, &json!({"kind":"food","value":patch}), "save", actor)?;
    let b = change(c, &json!({"kind":"food","value":other}), "delete", actor)?;
    let mut results = vec![a, b];
    for r in rows(c)?.iter().filter(|r| r["kind"] == "meal") {
        let mut meal = r.clone();
        let mut changed = false;
        for line in meal["items"].as_array_mut().unwrap() {
            if line["foodId"] == other["id"] {
                line["foodId"] = keep["id"].clone();
                changed = true;
            }
        }
        if changed {
            results.push(snapshot(c, meal, Some(r), actor)?)
        }
    }
    Ok(results)
}
pub fn run(db: &Database, c: &Connection, action: &str, p: &Value, actor: &str) -> Res<Value> {
    match action {
        "manage.records" => return query(c, p),
        "integrity" => return check(c),
        _ => (),
    }
    let commit = action == "batch.commit";
    let operations = p["operations"]
        .as_array()
        .filter(|a| (1..=1000).contains(&a.len()))
        .ok_or("批量操作需要 1 至 1000 项")?;
    let mut pictures = BTreeMap::new();
    let mut stamp = String::new();
    let mut encoded_bytes = 0;
    for (i, op) in operations.iter().enumerate() {
        let v = &op["value"];
        if v.get("imagePath").is_none() {
            continue;
        }
        if op["action"] != "save"
            || !matches!(s(op, "kind"), "food" | "photo")
            || !v["image"].is_null()
            || v["clearImage"] == true
        {
            return Err("imagePath 仅允许保存食物或照片，不能同时上传或清除其他图片".into());
        }
        let (uri, digest) = files::image_from_path(v)?;
        stamp.push_str(&digest);
        encoded_bytes += uri.len();
        if encoded_bytes > 64 * 1024 * 1024 {
            return Err("本批图片总量过大，请分批提交".into());
        }
        pictures.insert(i, uri);
    }
    let batch = imports::ticket(c, p, "batch", &stamp)?;
    if commit && p["batch"] != batch {
        return Err("账本、图片文件或操作已更新，请重新预检".into());
    }
    let backup = if commit && p["autoBackup"] != false {
        Some(files::snapshot(db)?)
    } else {
        None
    };
    let start = imports::seq(c)?;
    let mut output = vec![];
    let mut dates = BTreeSet::new();
    for (i, op) in operations.iter().enumerate() {
        for original in [op, &op["other"], &op["value"]] {
            if !s(original, "id").is_empty() {
                if let Some(r) = get(c, s(original, "id"))? {
                    if r["kind"] == "meal" {
                        dates.insert(s(&r, "date").to_owned());
                    }
                }
            }
        }
        let one = || -> Res<Vec<Value>> {
            let kind = s(op, "kind");
            let result = match s(op, "action") {
                "save" | "delete" => {
                    let mut request = op.clone();
                    if let Some(image) = pictures.get(&i) {
                        request["value"]
                            .as_object_mut()
                            .unwrap()
                            .remove("imagePath");
                        request["value"]["image"] = json!(image);
                    }
                    if !matches!(
                        kind,
                        "food"
                            | "meal"
                            | "profile"
                            | "target"
                            | "measure"
                            | "daily"
                            | "reminder"
                            | "photo"
                    ) || !op["value"].is_object()
                    {
                        return Err("缺少合法 kind 或 value".into());
                    }
                    request["patch"] = json!(op["replace"] != true);
                    if op["value"]["id"].is_null() != op["value"]["rev"].is_null() {
                        return Err("更正需要 id 和 rev".into());
                    }
                    if !op["value"]["id"].is_null()
                        && (s(&op["value"], "id").trim().is_empty() || !op["value"]["rev"].is_u64())
                    {
                        return Err("更正需要有效 id 和 rev".into());
                    }
                    if !commit
                        && kind == "meal"
                        && op["action"] == "save"
                        && s(&op["value"], "date")
                            > chrono::Local::now().format("%Y-%m-%d").to_string().as_str()
                    {
                        let mut v = op["value"].clone();
                        v["previewOnly"] = json!(true);
                        let mut meal = storage::prepare(c, &v, "meal", None)?;
                        meal["id"] = json!(uuid::Uuid::new_v4());
                        meal["rev"] = json!(1);
                        write(c, &meal, false, None)?;
                        meal
                    } else {
                        let saved = change(c, &request, s(op, "action"), actor)?;
                        if op["action"] == "save" {
                            for (field, v) in op["value"].as_object().unwrap() {
                                if !v.is_null()
                                    && !v.as_str().is_some_and(|s| s.trim().is_empty())
                                    && saved.get(field).is_none()
                                    && !matches!(
                                        field.as_str(),
                                        "image"
                                            | "imagePath"
                                            | "clearImage"
                                            | "repeatOf"
                                            | "legacyRaw"
                                            | "legacyLine"
                                            | "legacyTotals"
                                    )
                                {
                                    return Err(format!("未识别 {kind} 字段 {field}").into());
                                }
                            }
                        }
                        saved
                    }
                }
                "restore" | "undo" => {
                    if op["action"] == "restore" && get(c, s(op, "id"))?.is_some() {
                        return Err("该记录尚未删除".into());
                    }
                    storage::undo(c, op, actor)?
                }
                "mergeFoods" => return merge_food(c, op, actor),
                _ => return meal_action(c, op, actor),
            };
            Ok(vec![result])
        };
        let changed = one().map_err(|e| format!("操作 {}：{e}", i + 1))?;
        for row in &changed {
            if row["kind"] == "meal" {
                dates.insert(s(row, "date").to_owned());
            }
        }
        output.push(json!({"action":op["action"],"records":changed}));
    }
    let data = rows(c)?;
    let days = dates
        .into_iter()
        .map(|date| summary::day(&data, &date))
        .collect::<Res<Vec<_>>>()?;
    let report = json!({"operations":operations.len(),"days":days.len()});
    imports::journal(c, &batch, "batch", start, &report)?;
    Ok(
        json!({"batch":batch,"version":revision(c)?,"results":output,"days":days,"backup":backup,"preview":!commit}),
    )
}
