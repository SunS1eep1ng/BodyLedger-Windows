use crate::{default_target, files, imports, management, nutrition, reminders, summary, validate};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, path::PathBuf, sync::LazyLock};
use uuid::Uuid;
pub type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
#[derive(Clone)]
pub struct Database {
    pub path: PathBuf,
}
static SEEDS: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let mut foods: Vec<Value> =
        serde_json::from_str(include_str!("../data/foods.json")).expect("public foods");
    let aliases: Value =
        serde_json::from_str(include_str!("../data/aliases.json")).expect("search names");
    for food in &mut foods {
        if let Some(alias) = aliases.get(s(food, "code")) {
            food["alias"] = alias.clone();
        }
    }
    foods
});
pub(crate) fn hash(b: &[u8]) -> String {
    format!("{:x}", Sha256::digest(b))
}
// 0.4.0 serialized two omitted management fields as explicit nulls. Preserve
// the receipt format without letting those fields change cross-client tickets.
pub(crate) fn request_digest(actor: &str, action: &str, p: &Value) -> String {
    if actor == "manager"
        && matches!(
            action,
            "import.commit" | "import.undo" | "restore" | "reminders.reply"
        )
    {
        let mut legacy = p.clone();
        legacy["operations"] = Value::Null;
        if let Some(choices) = legacy.get_mut("resolutions").and_then(Value::as_array_mut) {
            for choice in choices {
                if let Some(fields) = choice.as_object_mut() {
                    fields.entry("id").or_insert(Value::Null);
                }
            }
        }
        return hash(format!("{actor}:{action}:{legacy}").as_bytes());
    }
    hash(format!("{actor}:{action}:{p}").as_bytes())
}
pub(crate) fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}
pub(crate) fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
pub(crate) fn revision(c: &Connection) -> Res<String> {
    Ok(
        c.query_row("SELECT value FROM meta WHERE key='version'", [], |r| {
            r.get(0)
        })?,
    )
}
pub(crate) fn touch(c: &Connection) -> Res<()> {
    c.execute(
        "UPDATE meta SET value=? WHERE key='version'",
        [Uuid::new_v4().to_string()],
    )?;
    Ok(())
}
fn migrate(c: &mut Connection) -> Res<()> {
    let ver: i64 = c.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if ver > 2 {
        return Err("请先升级 BodyLedger 再打开较新版本的数据库".into());
    }
    if ver == 0 {
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(include_str!("schema.sql"))?;
        tx.commit()?;
    }
    Ok(())
}
pub(crate) fn get(c: &Connection, id: &str) -> Res<Option<Value>> {
    let row: Option<String> = c
        .query_row(
            "SELECT body FROM records WHERE id=? AND deleted=0",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(row.map(|b| serde_json::from_str(&b)).transpose()?)
}
pub(crate) fn rows(c: &Connection) -> Res<Vec<Value>> {
    let mut q = c.prepare("SELECT body FROM records WHERE deleted=0 ORDER BY updated,id")?;
    let mut list = vec![default_target()];
    for val in q.query_map([], |r| r.get::<_, String>(0))? {
        list.push(serde_json::from_str(&val?)?);
    }
    let codes: HashSet<_> = list
        .iter()
        .filter(|r| s(r, "kind") == "food" && s(r, "source") == "usda")
        .map(|r| s(r, "code").to_owned())
        .collect();
    let mut ids: HashSet<_> = list.iter().map(|r| s(r, "id").to_owned()).collect();
    for id in c
        .prepare("SELECT id FROM records WHERE deleted=1 AND id LIKE 'usda-%'")?
        .query_map([], |r| r.get::<_, String>(0))?
    {
        ids.insert(id?);
    }
    list.extend(
        SEEDS
            .iter()
            .filter(|f| !codes.contains(s(f, "code")) && !ids.contains(s(f, "id")))
            .cloned(),
    );
    Ok(list)
}
pub(crate) fn write(c: &Connection, r: &Value, deleted: bool, batch: Option<&str>) -> Res<()> {
    // All writers (including undo, import and restore) share the same transaction.
    // Other measurements may coexist, but only one can contribute to a day's mean.
    if !deleted
        && r["kind"] == "measure"
        && r["include"] == true
        && has_morning(c, s(r, "date"), s(r, "id"))?
    {
        return Err("已有同日有效晨重，请先取消原记录的 include 或将本次标为 include=false".into());
    }
    c.execute("INSERT INTO records(id,kind,day,rev,body,updated,deleted,batch) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET day=excluded.day,rev=excluded.rev,body=excluded.body,updated=excluded.updated,deleted=excluded.deleted",params![s(r,"id"),s(r,"kind"),s(r,"date"),r["rev"].as_i64(),r.to_string(),now(),deleted,batch])?;
    Ok(())
}
pub(crate) fn has_morning(c: &Connection, date: &str, except: &str) -> Res<bool> {
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM records WHERE kind='measure' AND day=? AND deleted=0 AND id<>? AND json_extract(body,'$.include')=1)",params![date,except],|row|row.get(0))?)
}
pub(crate) fn history(
    c: &Connection,
    kind: &str,
    actor: &str,
    before: Option<&Value>,
    after: &Value,
    deleted: bool,
) -> Res<()> {
    c.execute("INSERT INTO history(record_id,action,actor,at,prior,after_rev,was_delete) VALUES (?,?,?,?,?,?,?)",params![s(after,"id"),kind,actor,now(),before.map(Value::to_string),after["rev"].as_i64(),deleted])?;
    Ok(())
}
pub(crate) fn current(c: &Connection, value: &Value, kind: &str) -> Res<Option<Value>> {
    let id = s(value, "id");
    if id.is_empty() {
        return Ok(None);
    }
    if c.query_row(
        "SELECT EXISTS(SELECT 1 FROM records WHERE id=? AND deleted=1)",
        [id],
        |r| r.get::<_, bool>(0),
    )? {
        return Err("记录已删除，请先恢复".into());
    }
    let old = get(c, id)?
        .or_else(|| SEEDS.iter().find(|r| s(r, "id") == id).cloned())
        .ok_or("记录已不存在，刷新后重试")?;
    if old["rev"] != value["rev"] || old["kind"] != kind {
        return Err("记录已更新，请刷新核对版本后再试".into());
    }
    Ok(Some(old))
}
pub(crate) fn prepare(c: &Connection, v: &Value, kind: &str, old: Option<&Value>) -> Res<Value> {
    let mut row = validate_record(c, v, kind, old)?;
    // Only live entries default to the local clock. Imports use validate_record directly.
    if kind == "meal" && old.is_none() && row["time"].is_null() {
        row["time"] = json!(chrono::Local::now().format("%H:%M").to_string());
    }
    Ok(row)
}
pub(crate) fn validate_record(
    c: &Connection,
    v: &Value,
    kind: &str,
    old: Option<&Value>,
) -> Res<Value> {
    if matches!(kind, "measure" | "meal" | "target" | "daily" | "photo") {
        validate::date(s(v, "date"))?;
    }
    let mut row = match kind {
        "food" => nutrition::food(v)?,
        "target" => nutrition::target(v)?,
        "reminder" => reminders::rule(v)?,
        "meal" => {
            if s(v, "date") > chrono::Local::now().format("%Y-%m-%d").to_string().as_str()
                && v["previewOnly"] != true
            {
                return Err("未来餐食请先试算，实际食用后再记账".into());
            }
            let mut foods = rows(c)?;
            foods.retain(|r| r["kind"] == "food");
            nutrition::meal(v, &foods, old)?
        }
        _ => validate::other(v, kind)?,
    };
    row["kind"] = json!(kind);
    if matches!(kind, "meal" | "measure" | "daily" | "photo" | "target") && !s(v, "date").is_empty()
    {
        row["date"] = v["date"].clone();
    }
    if matches!(kind, "target" | "daily" | "profile") {
        let duplicate: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM records WHERE kind=? AND day=? AND id<>? AND deleted=0)",
            params![kind, s(&row, "date"), s(v, "id")],
            |r| r.get(0),
        )?;
        if duplicate {
            return Err("已有同日记录，请刷新后编辑该记录".into());
        }
    }
    Ok(row)
}
// A fresh request ID from another client is not a retry. Compare the actual
// portions, ignoring row order, notes, and client-generated temporary IDs.
pub(crate) fn portions(meal: &Value) -> Vec<(String, String, i64)> {
    let mut keys = Vec::new();
    for item in meal["items"].as_array().into_iter().flatten() {
        let id = s(item, "foodId");
        let key = if id.starts_with("temp-") {
            format!("temp:{}", s(&item["food"], "name"))
        } else {
            format!("{}@{}", id, item["foodRev"].as_u64().unwrap_or(0))
        };
        let (qty, unit) = if let Some(amount) = item["convertedQty"].as_f64() {
            (amount, s(&item["food"], "unit"))
        } else {
            (item["qty"].as_f64().unwrap_or_default(), s(item, "unit"))
        };
        keys.push((key, unit.to_owned(), (qty * 1e6).round() as i64));
    }
    keys.sort();
    keys
}
fn duplicate(c: &Connection, meal: &Value) -> Res<Option<String>> {
    let parts = portions(meal);
    let mut q=c.prepare("SELECT body FROM records WHERE deleted=0 AND kind='meal' AND day=? ORDER BY updated DESC,id")?;
    for raw in q.query_map([s(meal, "date")], |r| r.get::<_, String>(0))? {
        let prior: Value = serde_json::from_str(&raw?)?;
        let same_label = s(&prior, "name").is_empty()
            || s(meal, "name").is_empty()
            || prior["name"] == meal["name"];
        if same_label && portions(&prior) == parts {
            return Ok(Some(s(&prior, "id").to_owned()));
        }
    }
    Ok(None)
}
pub(crate) fn change(c: &Connection, p: &Value, action: &str, actor: &str) -> Res<Value> {
    let v = &p["value"];
    let k = s(p, "kind");
    let old = current(c, v, k)?;
    if actor == "agent" {
        if action != "save" || !matches!(k, "meal" | "food" | "daily" | "measure") {
            return Err("此操作仅允许在桌面端进行".into());
        }
        if old.is_some() && p["confirmed"] != true {
            return Err("更正已有记录需要明确指令 confirmed=true".into());
        }
        if v["archived"] == true || old.as_ref().is_some_and(|o| o["archived"] == true) {
            return Err("归档请在桌面完成".into());
        }
        if v.get("image").is_some() || v.get("clearImage").is_some() {
            return Err("图片仅在本机维护".into());
        }
    }
    let mut merged = old.clone().unwrap_or_else(|| json!({}));
    let v = if (actor == "agent" || p["patch"] == true) && k != "meal" {
        merged
            .as_object_mut()
            .unwrap()
            .extend(v.as_object().ok_or("无效记录")?.clone());
        // A previous raw kJ label must not silently override a correction in kcal.
        if k == "food" && v["kcal"].is_number() && v["kj"].is_null() {
            merged.as_object_mut().unwrap().remove("kj");
        }
        if k == "daily" {
            for (flag, fields) in [
                ("training", &["trainingMinutes"][..]),
                (
                    "cardio",
                    &["cardioName", "cardioMinutes", "cardioHr", "resistance"][..],
                ),
            ] {
                if v.get(flag).is_some() && (v[flag] == false || v[flag].is_null()) {
                    for field in fields {
                        if !v[field].is_null() {
                            return Err("未运动或清空运动状态时不能同时填写运动详情".into());
                        }
                        merged.as_object_mut().unwrap().remove(*field);
                    }
                }
            }
        }
        &merged
    } else {
        v
    };
    let del = action == "delete";
    let mut row = if del {
        if !matches!(
            k,
            "measure" | "daily" | "meal" | "photo" | "reminder" | "food" | "profile" | "target"
        ) {
            return Err("不支持删除此类记录".into());
        }
        old.clone().ok_or("无法删除不存在的记录")?
    } else {
        if v.get("previewOnly").is_some() {
            return Err("试算请求不可直接写入".into());
        }
        prepare(c, v, k, old.as_ref())?
    };
    if k == "meal" && old.is_none() {
        let existing = duplicate(c, &row)?;
        if existing.as_deref() != v["repeatOf"].as_str() {
            return Err("同一天相同食物和份量的记录已存在或已变化。请重新试算，只有明确又吃了一份才传入当前 duplicateId 作为 repeatOf".into());
        }
    }
    let id = old
        .as_ref()
        .map(|x| s(x, "id").to_owned())
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    row["id"] = json!(id);
    row["rev"] = json!(old.as_ref().and_then(|r| r["rev"].as_i64()).unwrap_or(0) + 1);
    row["createdAt"] = old
        .as_ref()
        .and_then(|o| o.get("createdAt"))
        .cloned()
        .unwrap_or_else(|| json!(now()));
    row["updatedAt"] = json!(now());
    row["origin"] = json!(actor);
    if !del && (k == "photo" || k == "food") && v["image"].is_string() {
        let media = validate::image(s(v, "image"))?;
        let key = hash(media.as_bytes());
        c.execute(
            "INSERT OR IGNORE INTO images(id,data) VALUES(?,?)",
            params![key, media],
        )?;
        row["media"] = json!(key);
    } else if !del
        && old.as_ref().is_some_and(|o| o["media"].is_string())
        && v["clearImage"] != true
    {
        row["media"] = old.as_ref().unwrap()["media"].clone();
    }
    if k == "photo" && !row["media"].is_string() {
        return Err("请先选择照片".into());
    }
    write(c, &row, del, None)?;
    history(c, action, actor, old.as_ref(), &row, del)?;
    Ok(row)
}
pub(crate) fn undo(c: &Connection, p: &Value, actor: &str) -> Res<Value> {
    let id = s(p, "id");
    let (prior,rev,deleted):(Option<String>,i64,bool)=c.query_row("SELECT prior,after_rev,was_delete FROM history WHERE record_id=? ORDER BY seq DESC LIMIT 1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or("没有可撤销的操作")?;
    if p["rev"].as_i64() != Some(rev) {
        return Err("记录已发生变化，不能直接撤销".into());
    }
    let b: String = c.query_row(
        "SELECT body FROM records WHERE id=? AND rev=?",
        params![id, rev],
        |r| r.get(0),
    )?;
    let after: Value = serde_json::from_str(&b)?;
    let mut restored = prior
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?
        .unwrap_or_else(|| after.clone());
    restored["rev"] = json!(rev + 1);
    restored["updatedAt"] = json!(now());
    write(c, &restored, prior.is_none(), None)?;
    history(
        c,
        "undo",
        actor,
        (!deleted).then_some(&after),
        &restored,
        prior.is_none(),
    )?;
    Ok(restored)
}
impl Database {
    /// Stable for this local directory. It is a routing check, not a secret.
    pub fn ledger_id(&self) -> Res<String> {
        let path = self.path.canonicalize()?.to_string_lossy().to_lowercase();
        Ok(hash(path.as_bytes())[..16].to_string())
    }
    pub fn clock_info(&self) -> Res<Value> {
        let clock = chrono::Local::now();
        Ok(
            json!({"ledgerId":self.ledger_id()?,"version":env!("CARGO_PKG_VERSION"),
            "localTime":clock.to_rfc3339(),"today":clock.date_naive(),
            "diaryDate":reminders::business_date("meal",clock.naive_local()),"dayStartsAt":"04:00"}),
        )
    }
    pub fn local() -> Res<Self> {
        Self::local_checked(None)
    }
    pub fn local_checked(expected: Option<&str>) -> Res<Self> {
        let path = if let Some(d) = std::env::var_os("BODYLEDGER_DATA_DIR") {
            PathBuf::from(d)
        } else {
            dirs::data_local_dir()
                .ok_or("未能定位用户数据目录")?
                .join(if cfg!(debug_assertions) {
                    "BodyLedger-Dev"
                } else {
                    "BodyLedger"
                })
        };
        if let Some(id) = expected {
            let db = Self {
                path: path.join("ledger.sqlite3"),
            };
            if !db.path.is_file() || db.ledger_id()? != id {
                return Err(
                    "账本标识不匹配或账本不存在，已停止。请在应用设置核对 Agent 接入信息".into(),
                );
            }
            return Self::new(db.path);
        }
        std::fs::create_dir_all(&path)?;
        Self::new(path.join("ledger.sqlite3"))
    }
    pub fn new(path: PathBuf) -> Res<Self> {
        let db = Database { path };
        let mut c = db.connect()?;
        migrate(&mut c)?;
        Ok(db)
    }
    pub(crate) fn connect(&self) -> Res<Connection> {
        let c = Connection::open(&self.path)?;
        c.busy_timeout(std::time::Duration::from_secs(5))?;
        c.execute_batch("PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;")?;
        Ok(c)
    }
    pub fn reserve_alerts(&self) -> Res<usize> {
        let mut conn = self.connect()?;
        let enabled:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM records WHERE kind='reminder' AND deleted=0 AND json_extract(body,'$.enabled')=1)",[],|r|r.get(0))?;
        if !enabled {
            return Ok(0);
        }
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let count = reminders::reserve(&tx, chrono::Local::now().naive_local())?;
        tx.commit()?;
        Ok(count)
    }
    pub fn call(&self, action: &str, p: Value, actor: &str) -> Res<Value> {
        let agent = actor == "agent";
        if agent && action == "food.search" && matches!(s(&p, "tab"), "archived" | "已归档") {
            return Err("Agent 无此权限".into());
        }
        if agent
            && !matches!(
                action,
                "food.search"
                    | "summary"
                    | "records"
                    | "preview"
                    | "save"
                    | "stats"
                    | "checkin"
                    | "reminders.due"
                    | "reminders.reply"
            )
        {
            return Err("Agent 无此权限".into());
        }
        let mut conn = self.connect()?;
        let manager = actor == "manager";
        if manager
            && matches!(
                action,
                "restore"
                    | "import.commit"
                    | "import.undo"
                    | "batch.commit"
                    | "undo"
                    | "desktop.update"
            )
            && (p["confirmed"] != true
                || s(&p, "version").is_empty()
                || s(&p, "requestId").len() < 8)
        {
            return Err("需要 confirmed=true、version 和唯一 requestId".into());
        }
        if matches!(action, "backup" | "restore" | "export" | "backup.list") {
            return files::file_op(self, &mut conn, action, &p, actor);
        }
        let writable = matches!(
            action,
            "save"
                | "delete"
                | "undo"
                | "import.commit"
                | "import.undo"
                | "reminders.reply"
                | "batch.commit"
                | "desktop.update"
        );
        let tx = conn.transaction_with_behavior(if writable {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        })?;
        let c = &*tx;
        let req = s(&p, "requestId");
        let digest = request_digest(actor, action, &p);
        if writable {
            if req.len() < 8 || req.len() > 128 {
                return Err("需要 8–128 字符的唯一 requestId，重试时保持不变".into());
            }
            if let Some((key, data)) = c
                .query_row(
                    "SELECT digest,result FROM receipts WHERE request_id=?",
                    [req],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?
            {
                if key != digest {
                    return Err("请求编号已被其他操作使用，请核对记录".into());
                }
                return Ok(serde_json::from_str(&data)?);
            }
        }
        if p["version"].is_string() && s(&p, "version") != revision(c)? {
            return Err("数据已更新，请重新预检并核对版本".into());
        }
        let last_restore = || -> rusqlite::Result<Option<String>> {
            c.query_row("SELECT value FROM meta WHERE key='lastRestore'", [], |r| {
                r.get(0)
            })
            .optional()
        };
        // After restoration even a matching row rev may belong to the discarded
        // timeline. A fresh read must precede an edit. Replays were handled above.
        if !p["version"].is_string()
            && ((agent && action == "save" && p["value"]["id"].is_string())
                || (manager
                    && action == "batch.preview"
                    && p["operations"].as_array().is_some_and(|ops| {
                        ops.iter()
                            .any(|op| op["id"].is_string() || op["value"]["id"].is_string())
                    })))
            && last_restore()?.is_some()
        {
            return Err(
                "此账本已恢复过备份，修改前请重新查记录，将查询结果的账本版本 version 传入请求"
                    .into(),
            );
        }
        let clock = chrono::Local::now().naive_local();
        let mut result = match action {
            "desktop.preferences" | "desktop.update" => {
                crate::desktop::run(self, c, action, &p, actor)?
            }
            "food.ids" => json!(summary::food_matches(&rows(c)?, &p)?
                .iter()
                .map(|item| s(item, "id"))
                .collect::<Vec<_>>()),
            "checkin" => reminders::check(c, &p, clock)?,
            "reminders.due" => json!({"due":reminders::due(c,agent,clock)?}),
            "reminders.reply" => reminders::respond(c, &p, actor, clock)?,
            "version" => json!(revision(c)?),
            "activity" => json!({"version":revision(c)?,"audit":imports::seq(c)?}),
            "food.check" => nutrition::food(&p["value"])?,
            "list" => {
                // An agent may commit concurrently. Read the rows, budgets and version together.
                let data = rows(c)?;
                let day = p["date"]
                    .as_str()
                    .map(|date| summary::day(&data, date))
                    .transpose()?;
                let batch: Option<String> = c
                    .query_row(
                        "SELECT id FROM imports WHERE COALESCE(json_extract(report,'$.status'),'active')='active' AND COALESCE(json_extract(report,'$.type'),'import')='import' ORDER BY rowid DESC LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .optional()?;
                #[allow(unused_mut)]
                let mut result = json!({
                    "rows":data, "summary":day, "version":revision(c)?,
                    "audit":imports::seq(c)?, "lastRestore":last_restore()?,
                    "platform": if cfg!(target_os="android") {"android"} else {"windows"},
                    "batch":batch
                });
                #[cfg(not(target_os = "android"))]
                {
                    result["path"] = json!(self.path);
                    result["mcpPath"] =
                        json!(std::env::current_exe()?.with_file_name("bodyledger-mcp.exe"));
                }
                result
            }
            "photo.get" => {
                let data: String = c.query_row(
                    "SELECT data FROM images JOIN records ON json_extract(body,'$.media')=images.id
                     WHERE records.id=? AND deleted=0",
                    [s(&p, "id")],
                    |r| r.get(0),
                )?;
                json!(data)
            }
            "history" => {
                let mut st = c.prepare(
                    "SELECT at,actor,action,record_id,after_rev,records.kind FROM history
                     LEFT JOIN records ON record_id=records.id ORDER BY seq DESC LIMIT ? OFFSET ?",
                )?;
                let h = st
                    .query_map(
                        params![
                            p["limit"].as_u64().unwrap_or(40).min(500) as i64,
                            p["offset"].as_i64().unwrap_or(0)
                        ],
                        |r| {
                            Ok(json!({
                                "at":r.get::<_,String>(0)?, "actor":r.get::<_,String>(1)?,
                                "action":r.get::<_,String>(2)?, "id":r.get::<_,String>(3)?,
                                "rev":r.get::<_,i64>(4)?, "kind":r.get::<_,Option<String>>(5)?
                            }))
                        },
                    )?
                    .collect::<Result<Vec<_>, _>>()?;
                json!(h)
            }
            "summary" | "food.search" | "records" | "stats" => {
                let mut out = summary::query(&rows(c)?, action, &p)?;
                if matches!(action, "records" | "food.search") {
                    out["version"] = json!(revision(c)?)
                }
                out
            }
            "preview" => {
                let mut v = p["value"].clone();
                let old = current(c, &v, "meal")?;
                v["previewOnly"] = json!(true);
                let meal = prepare(c, &v, "meal", old.as_ref())?;
                let duplicate_id = if old.is_none() {
                    duplicate(c, &meal)?
                } else {
                    None
                };
                let mut data = rows(c)?;
                if let Some(o) = old {
                    data.retain(|r| r["id"] != o["id"]);
                }
                data.push(meal.clone());
                json!({"meal":meal,"after":summary::day(&data,s(&v,"date"))?,"duplicateId":duplicate_id})
            }
            "save" | "delete" => {
                let record = change(c, &p, action, actor)?;
                if agent && s(&record, "kind") == "meal" {
                    json!({"record":record,"day":summary::day(&rows(c)?,s(&record,"date"))?})
                } else {
                    record
                }
            }
            "undo" => undo(c, &p, actor)?,
            "import.preview" | "import.commit" => imports::run(self, c, action, &p, actor)?,
            "import.undo" => imports::rollback(self, c, &p, actor)?,
            "import.history" => imports::history_list(c, &p)?,
            "manage.records" | "integrity" | "batch.preview" | "batch.commit" => {
                management::run(self, c, action, &p, actor)?
            }
            _ => return Err("未知操作".into()),
        };
        if matches!(action, "import.preview" | "batch.preview") {
            tx.rollback()?;
            return Ok(result);
        }
        if writable {
            crate::sync::capture(c)?;
            if result["unchanged"] != true {
                touch(c)?;
            }
            if matches!(action, "batch.commit" | "import.undo" | "desktop.update")
                || (manager && action == "import.commit")
            {
                result["version"] = json!(revision(c)?);
            }
            c.execute(
                "INSERT INTO receipts VALUES (?,?,?,?)",
                params![req, digest, result.to_string(), now()],
            )?;
        }
        tx.commit()?;
        if action == "desktop.update" {
            crate::desktop::after_commit(&conn, req, &digest, &mut result)?;
        }
        Ok(result)
    }
}
