//! The local rev guards form edits. A separate, unique parent token identifies
//! forks, including when both devices independently increment rev 1 to rev 2.
use super::*;
use std::collections::{HashMap, HashSet};

const RECORD: &str = "id kind rev createdAt updatedAt origin date";
const FOOD:&str="name brand code alias flavor barcode package state note source unit basis archived favorite temporary kj density grams";
const NUTRITION: &str =
    "kcal protein fat carbs fiber sugar saturated sodium totalCarbs creatine minKcal maxKcal";
const LINE: &str = "qty foodId foodRev unit portion note source convertedQty";
const HIDDEN: &str = "[已隐藏本机内容]";

fn private_text(text: &str) -> bool {
    // Free-text notes may contain pasted local file references.
    static PRIVATE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)(data:image/|;base64,|content://|file:/{1,3}|(?:^|[^a-z0-9_])[a-z]:[\\/]|\\\\|/(?:storage|data/user|users|home|sdcard|mnt|private|tmp)/|sk-[a-z0-9_-]{16,}|[a-z0-9+/]{384})").unwrap()
    });
    PRIVATE.is_match(text)
}

fn select(v: &Value, fields: &[&str]) -> Value {
    let mut out = json!({});
    for name in fields
        .iter()
        .flat_map(|fields| fields.split_ascii_whitespace())
    {
        if let Some(value) = v.get(name) {
            if value.is_object() || value.is_array() {
                continue;
            }
            if value.as_str().is_some_and(private_text) {
                out[name] = json!(HIDDEN);
                continue;
            }
            out[name] = value.clone()
        }
    }
    out
}
pub(super) fn portable(r: &Value) -> Res<Value> {
    let fields=match s(r,"kind"){
        "food"=>return Ok(select(r,&[RECORD,FOOD,NUTRITION])),
        "meal"=>{
            let mut out=select(r,&[RECORD,"name time note kcal protein fat carbs"]);
            let mut items=Vec::new();
            for line in r["items"].as_array().ok_or("缺少饮食明细")?{
                let mut item=select(line,&[LINE,NUTRITION]);
                item["food"]=select(&line["food"],&[RECORD,FOOD,NUTRITION]);
                items.push(item);
            }
            out["items"]=Value::Array(items);
            return Ok(out)
        }
        "profile"=>"height birthYear name sex limits diet training note background baseline rules preferences",
        "target"=>"phase protein fat carbs pMin pMax fMin fMax kcal weekly rules flexMeals",
        "measure"=>"weight low high waist arm chest hip thigh bodyFat fatLow fatHigh method time note include morning",
        "daily"=>"steps trainingMinutes cardioMinutes resistance cardioHr restHr sleep nap fatigue hunger recovery cardioName note training cardio complete",
        "reminder"=>{
            let mut out=select(r,&[RECORD,"topic meal clock delivery enabled startsAt"]);
            out["days"]=json!(r["days"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect::<Vec<_>>());
            return Ok(out)
        }
        _=>return Err("该类别仅留本机".into())
    };
    Ok(select(r, &[RECORD, fields]))
}

fn head(c: &Connection, id: &str) -> Res<Option<String>> {
    Ok(
        c.query_row("SELECT token FROM sync_heads WHERE id=?", [id], |r| {
            r.get(0)
        })
        .optional()?,
    )
}
fn set_head(c: &Connection, id: &str, token: &str, local_seq: i64) -> Res<()> {
    c.execute(
        "INSERT OR REPLACE INTO sync_heads VALUES(?,?,?)",
        params![id, token, local_seq],
    )?;
    Ok(())
}
fn raw(c: &Connection, id: &str) -> Res<Option<(Value, bool)>> {
    let data: Option<(String, bool)> = c
        .query_row("SELECT body,deleted FROM records WHERE id=?", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    Ok(match data {
        Some((body, del)) => Some((serde_json::from_str(&body)?, del)),
        None => None,
    })
}

pub(super) fn queue(
    c: &Connection,
    state: &mut State,
    additional: HashMap<String, String>,
) -> Res<()> {
    let mut st=c.prepare("SELECT r.body,r.deleted FROM sync_dirty d JOIN records r ON r.id=d.id ORDER BY r.deleted DESC,d.rowid")?;
    let mut changes = Vec::new();
    let token = uuid();
    for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))? {
        let (body, deleted) = row?;
        let row = portable(&serde_json::from_str(&body)?)?;
        let id = s(&row, "id");
        let mut parents = head(c, id)?.into_iter().collect::<Vec<_>>();
        if let Some(tag) = additional.get(id) {
            parents.push(tag.clone())
        }
        set_head(c, id, &token, state.issued + 1)?;
        changes.push(Change {
            row,
            deleted,
            parents,
        })
    }
    c.execute("DELETE FROM sync_dirty", [])?;
    if changes.is_empty() && state.issued > 0 {
        return Ok(());
    }
    state.issued += 1;
    let delta = Delta {
        token,
        device: state.device.clone(),
        seq: state.issued,
        seen: state.received,
        changes,
    };
    c.execute(
        "INSERT INTO sync_outbox VALUES(?,?)",
        params![state.issued, serde_json::to_string(&delta)?],
    )?;
    state.save(c)
}

pub(super) fn baseline(c: &Connection, state: &mut State) -> Res<()> {
    c.execute_batch(include_str!("schema.sql"))?;
    c.execute("INSERT INTO sync_dirty SELECT id FROM records WHERE kind IN ('meal','food','profile','target','measure','daily','reminder') AND (deleted=0 OR id LIKE 'usda-%') ORDER BY updated,id",[])?;
    queue(c, state, HashMap::new())
}

// Business keys can collide even for independently allocated UUIDs. Previously
// observed repeats are intentional and are not matched against each other.
fn collision(c: &Connection, remote: &Value, seen: i64) -> Res<Option<(String, String)>> {
    let k = s(remote, "kind");
    if !matches!(
        k,
        "target" | "profile" | "daily" | "measure" | "meal" | "food"
    ) {
        return Ok(None);
    }
    let mut st=c.prepare("SELECT r.body,h.local_seq FROM records r LEFT JOIN sync_heads h ON h.id=r.id WHERE r.deleted=0 AND r.kind=? AND r.day=? AND r.id<>?")?;
    let mut cursor = st.query(params![k, s(remote, "date"), s(remote, "id")])?;
    while let Some(row) = cursor.next()? {
        let prior: Value = serde_json::from_str(&row.get::<_, String>(0)?)?;
        let concurrent = row.get::<_, Option<i64>>(1)?.unwrap_or_default() > seen;
        let reason = match k {
            "target" | "profile" | "daily" => "已有同一日期或类型的记录",
            "measure" if prior["include"] == true && remote["include"] == true => {
                "同一天有两份有效晨重"
            }
            "meal" if concurrent && storage::portions(remote) == storage::portions(&prior) => {
                "同日食物和份量相同，请核对是否重复"
            }
            "food"
                if concurrent
                    && ((!s(remote, "barcode").is_empty()
                        && prior["barcode"] == remote["barcode"])
                        || ["brand", "name", "flavor"]
                            .iter()
                            .all(|k| s(&prior, k) == s(remote, k))) =>
            {
                "食物条码或名称相同"
            }
            _ => continue,
        };
        return Ok(Some((s(&prior, "id").to_owned(), reason.to_owned())));
    }
    Ok(None)
}
fn retain_private(old: &Value, received: &mut Value) {
    if let Some(fields) = received.as_object_mut() {
        for (name, value) in fields {
            if value.as_str() == Some(HIDDEN)
                && old[name.as_str()].as_str().is_some_and(private_text)
            {
                *value = old[name.as_str()].clone();
            }
        }
    }
}

fn preserve_local(old: &Value, received: &mut Value) {
    retain_private(old, received);
    if old["media"].is_string() {
        received["media"] = old["media"].clone()
    }
    let (Some(before), Some(after)) = (
        old["items"].as_array(),
        received.get_mut("items").and_then(Value::as_array_mut),
    ) else {
        return;
    };
    let same_order = before.len() == after.len()
        && before
            .iter()
            .zip(after.iter())
            .all(|(a, b)| a["foodId"] == b["foodId"] && a["foodRev"] == b["foodRev"]);
    for (index, item) in after.iter_mut().enumerate() {
        // Match historical food snapshots by identity even if another line
        // was removed. Never attach a private note to a different food.
        let mut matches = before
            .iter()
            .filter(|v| v["foodId"] == item["foodId"] && v["foodRev"] == item["foodRev"]);
        let Some(mut prior) = matches.next() else {
            continue;
        };
        if matches.next().is_some() {
            if !same_order {
                continue;
            }
            prior = &before[index];
        }
        retain_private(prior, item);
        if let Some(food) = item.get_mut("food") {
            retain_private(&prior["food"], food);
            if prior["food"]["media"].is_string() {
                food["media"] = prior["food"]["media"].clone()
            }
        }
    }
}

fn apply(c: &Connection, change: &Change) -> Res<()> {
    let mut row = change.row.clone();
    let id = s(&row, "id");
    let old = raw(c, id)?;
    if let Some((prev, _)) = &old {
        if row["kind"] != prev["kind"] {
            return Err("两端记录类别不一致".into());
        }
        preserve_local(prev, &mut row);
        let next = prev["rev"]
            .as_i64()
            .ok_or("无效修订号")?
            .checked_add(1)
            .ok_or("修订号超出范围")?;
        row["rev"] = json!(next.max(row["rev"].as_i64().ok_or("无效修订号")?));
    }
    let prior = old.as_ref().filter(|(_, del)| !*del).map(|(v, _)| v);
    storage::write(c, &row, change.deleted, None)?;
    storage::history(c, "sync", "sync", prior, &row, change.deleted)
}
fn validate(c: &Connection, row: &Value) -> Res<()> {
    if s(row, "id").is_empty()
        || s(row, "id") == "default"
        || row["rev"].as_i64().unwrap_or(0) < 1
        || &portable(row)? != row
    {
        return Err("不支持的同步字段或修订号".into());
    }
    let checked = crate::imports::normalized(c, row, &HashMap::new())?;
    if row["kind"] == "meal"
        && ["kcal", "fat", "protein", "carbs"]
            .iter()
            .any(|k| checked[*k].as_f64() != row[*k].as_f64())
    {
        return Err("同步记录的营养总计与明细不符".into());
    }
    Ok(())
}
pub(super) fn receive(c: &Connection, state: &mut State, delta: &Delta) -> Res<(usize, usize)> {
    if state.paused
        || state.device == delta.device
        || state
            .peer
            .as_ref()
            .is_some_and(|peer| peer != &delta.device)
        || delta.token.is_empty()
        || delta.device.is_empty()
        || delta.seen > state.issued
        || delta.seen < 0
    {
        return Err("同步来源或代次不匹配，请重新核对配对".into());
    }
    if delta.seq <= state.received {
        return Ok((0, 0));
    }
    if delta.seq != state.received + 1 {
        return Err("同步批次顺序不连续，请重试".into());
    }
    // Splits insert the new meal before editing the original. Check both
    // branches first, or the new portion may be counted alongside its old copy.
    let mut linked_fork = false;
    if delta.seq > 1 && delta.changes.len() > 1 {
        for change in delta.changes.iter().filter(|ch| ch.row["kind"] == "meal") {
            if head(c, s(&change.row, "id"))?.is_some_and(|t| !change.parents.contains(&t)) {
                linked_fork = true;
                break;
            }
        }
    }
    let mut ids = HashSet::new();
    let mut applied = 0;
    let mut held = 0;
    for change in &delta.changes {
        let row = &change.row;
        let id = s(row, "id");
        if !ids.insert(id) {
            return Err("同一同步批次包含重复 ID".into());
        }
        validate(c, row)?;
        let local = head(c, id)?;
        let fork = local.as_ref().is_some_and(|t| !change.parents.contains(t));
        let pending_new = local.is_none()
            && !change.deleted
            && !change.parents.is_empty()
            && c.query_row(
                "SELECT EXISTS(SELECT 1 FROM sync_conflicts WHERE id=? AND id=other)",
                [id],
                |r| r.get::<_, bool>(0),
            )?;
        let conflict = if fork {
            Some((id.to_owned(), "两台设备分别更改了这条记录".to_owned()))
        } else if (linked_fork && row["kind"] == "meal") || pending_new {
            Some((
                id.to_owned(),
                "同批饮食更改有冲突，请与原条目一起核对，避免重复计入".to_owned(),
            ))
        } else if !change.deleted {
            collision(c, row, delta.seen)?
        } else {
            None
        };
        if let Some((other, reason)) = conflict {
            c.execute(
                "INSERT OR REPLACE INTO sync_conflicts VALUES(?,?,?,?,?)",
                params![
                    id,
                    other,
                    delta.token,
                    reason,
                    serde_json::to_string(change)?
                ],
            )?;
            held += 1;
            continue;
        }
        c.execute("DELETE FROM sync_conflicts WHERE id=?", [id])?;
        apply(c, change)?;
        set_head(c, id, &delta.token, 0)?;
        applied += 1;
    }
    c.execute("DELETE FROM sync_dirty", [])?;
    state.received = delta.seq;
    state.peer = Some(delta.device.clone());
    state.save(c)?;
    if !delta.changes.is_empty() {
        storage::touch(c)?
    }
    Ok((applied, held))
}
pub(super) fn conflicts(c: &Connection) -> Res<Vec<Value>> {
    let mut results = Vec::new();
    let mut st =
        c.prepare("SELECT id,other,token,reason,body FROM sync_conflicts ORDER BY rowid LIMIT 50")?;
    let mut cursor = st.query([])?;
    while let Some(row) = cursor.next()? {
        let other: String = row.get(1)?;
        let remote: Change = serde_json::from_str(&row.get::<_, String>(4)?)?;
        let (local, deleted) = match raw(c, &other)? {
            Some((v, d)) => (portable(&v)?, d),
            None if other == s(&remote.row, "id") => {
                (json!({"id":other,"name":"本机暂无这一条"}), false)
            }
            _ => return Err("请重新核对记录".into()),
        };
        results.push(json!({"id":row.get::<_,String>(0)?,"token":row.get::<_,String>(2)?,"reason":row.get::<_,String>(3)?,"local":local,"localDeleted":deleted,"remote":remote.row,"remoteDeleted":remote.deleted}));
    }
    Ok(results)
}
pub(super) fn resolve(c: &Connection, state: &mut State, p: &Value) -> Res<()> {
    let remote_id = s(p, "id");
    let (other, body): (String, String) = c
        .query_row(
            "SELECT other,body FROM sync_conflicts WHERE id=? AND token=?",
            params![remote_id, s(p, "token")],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or("冲突已变化，请重新核对")?;
    let mut remote: Change = serde_json::from_str(&body)?;
    let same = other == remote_id;
    let (local, deleted) = match raw(c, &other)? {
        Some(v) => v,
        None if same => (remote.row.clone(), true),
        None => return Err("本机记录不存在".into()),
    };
    let mut local = Change {
        row: local,
        deleted,
        parents: vec![],
    };
    if same {
        // Both peers can advance an unequal number of times while offline.
        // The resolution must supersede both local optimistic-lock counters.
        let latest = local.row["rev"]
            .as_i64()
            .ok_or("无效修订号")?
            .max(remote.row["rev"].as_i64().ok_or("无效修订号")?);
        let next = latest.checked_add(1).ok_or("修订号超出范围")?;
        local.row["rev"] = json!(next);
        remote.row["rev"] = json!(next);
    } else {
        let next = remote.row["rev"]
            .as_i64()
            .and_then(|n| n.checked_add(1))
            .ok_or("无效修订号")?;
        remote.row["rev"] = json!(next);
    }
    match s(p, "choice") {
        "local" => {
            if !same {
                let mut discard = remote.clone();
                discard.deleted = true;
                apply(c, &discard)?;
            }
            apply(c, &local)?;
        }
        "remote" => {
            if !same {
                local.deleted = true;
                apply(c, &local)?;
            }
            apply(c, &remote)?;
        }
        "both" if !same && matches!(s(&remote.row, "kind"), "meal" | "food") => {
            apply(c, &local)?;
            apply(c, &remote)?;
        }
        _ => return Err("请选择保留的版本".into()),
    }
    c.execute("DELETE FROM sync_conflicts WHERE id=?", [remote_id])?;
    queue(
        c,
        state,
        HashMap::from([(remote_id.to_owned(), s(p, "token").to_owned())]),
    )?;
    storage::touch(c)
}
