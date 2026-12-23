//! Local wall-clock check-ins. A reminder never writes a meal or a measurement.
use crate::{
    storage::{get, hash, history, now, s, write, Res},
    summary, validate,
};
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::BTreeSet;

const GRACE: i64 = 20;
const WINDOW: i64 = 120;

fn subject(v: &Value) -> Res<(&str, &str)> {
    let topic = s(v, "topic");
    let meal = s(v, "meal").trim();
    if !matches!(topic, "weight" | "meal" | "advice" | "review" | "steps") {
        return Err("请选择称重、记餐、饮食建议、当天复盘或步数".into());
    }
    if matches!(topic, "meal" | "advice") {
        if !(v["meal"].is_null() || v["meal"].is_string())
            || meal.chars().count() > 60
            || meal.chars().any(char::is_control)
        {
            return Err("餐次名称应为不超过 60 字的纯文字".into());
        }
        return Ok((topic, meal));
    }
    Ok((topic, ""))
}
pub fn rule(v: &Value) -> Res<Value> {
    let (topic, meal) = subject(v)?;
    let time = s(v, "clock");
    if time.len() != 5 || NaiveTime::parse_from_str(time, "%H:%M").is_err() {
        return Err("提醒时间应为 HH:mm".into());
    }
    let weekdays: BTreeSet<u64> = v["days"]
        .as_array()
        .ok_or("请选择重复日期")?
        .iter()
        .map(|n| n.as_u64().filter(|d| (1..=7).contains(d)).ok_or("星期无效"))
        .collect::<Result<_, _>>()?;
    if weekdays.is_empty() {
        return Err("至少选择一天".into());
    }
    let delivery = s(v, "delivery");
    if !matches!(delivery, "local" | "agent") {
        return Err("请选择提醒方式".into());
    }
    let enabled = v["enabled"].as_bool().ok_or("请选择是否启用提醒")?;
    Ok(
        json!({"topic":topic,"meal":meal,"days":weekdays,"clock":time,"delivery":delivery,"enabled":enabled,
    "startsAt":Local::now().format("%Y-%m-%dT%H:%M").to_string()}),
    )
}

pub(crate) fn business_date(topic: &str, at: NaiveDateTime) -> NaiveDate {
    if matches!(topic, "meal" | "advice" | "review") && at.hour() < 4 {
        at.date() - Duration::days(1)
    } else {
        at.date()
    }
}
fn context(c: &Connection, date: &str) -> Res<Vec<Value>> {
    // Context only needs this day's facts and its target. Never include photos, notes or profile data in a prompt.
    let mut q = c.prepare(
        "SELECT body FROM records WHERE deleted=0 AND
    ((day=?1 AND kind IN ('measure','meal','daily')) OR
     (kind='target' AND day<=?1))",
    )?;
    let mut data = vec![crate::default_target()];
    for v in q.query_map([date], |r| r.get::<_, String>(0))? {
        data.push(serde_json::from_str(&v?)?)
    }
    Ok(data)
}

fn matches_meal(row: &Value, meal: &str, at: NaiveTime) -> bool {
    let name = s(row, "name").trim();
    if !meal.is_empty() && !name.is_empty() {
        return name == meal;
    }
    // The diary day starts at 04:00, so 23:45 and 00:15 are only 30 minutes apart.
    let minute = |t: NaiveTime| (t - Duration::hours(4)).num_seconds_from_midnight() / 60;
    NaiveTime::parse_from_str(s(row, "time"), "%H:%M")
        .is_ok_and(|t| i64::from(minute(t).abs_diff(minute(at))) <= WINDOW)
}

pub fn check(c: &Connection, v: &Value, clock: NaiveDateTime) -> Res<Value> {
    let (topic, meal) = subject(v)?;
    let date = if s(v, "date").is_empty() {
        business_date(topic, clock).to_string()
    } else {
        validate::date(s(v, "date"))?.to_string()
    };
    let data = context(c, &date)?;
    let daily = data.iter().find(|r| r["kind"] == "daily");
    let has_meal = data
        .iter()
        .any(|r| r["kind"] == "meal" && matches_meal(r, meal, clock.time()));
    let complete =
        daily.is_some_and(|d| d["complete"] == true) && data.iter().any(|r| r["kind"] == "meal");
    let has_weight = data
        .iter()
        .any(|r| r["kind"] == "measure" && r["morning"] == true && r["weight"].is_number());
    let has_steps = daily.is_some_and(|d| d["steps"].is_number());
    let (title, question, done) = match topic {
        "weight" => (
            "晨起称重".to_string(),
            "今天称过体重了吗？可以记下原始读数和称重条件。".to_string(),
            has_weight,
        ),
        "steps" => (
            "记录步数".to_string(),
            "手机今天显示多少步？".to_string(),
            has_steps,
        ),
        "review" => (
            "一天回顾".to_string(),
            "今天的正餐、零食和饮料都记齐了吗？".to_string(),
            complete,
        ),
        "advice" => {
            let label = if meal.is_empty() { "这餐" } else { meal };
            (
                format!("{label}怎么吃"),
                format!("想先试算一下{label}吗？"),
                has_meal || complete,
            )
        }
        _ => {
            let label = if meal.is_empty() { "饮食" } else { meal };
            (
                format!("记录{label}"),
                if meal.is_empty() {
                    "刚才吃了些什么？".to_string()
                } else {
                    format!("还没有{meal}记录。吃过了吗？")
                },
                has_meal || complete,
            )
        }
    };
    let mut out = json!({"date":date,"topic":topic,"meal":meal,"title":title,"shouldAsk":!done});
    if done {
        return Ok(out);
    }
    out["question"] = json!(question);
    if matches!(topic, "advice" | "review") {
        let summary = summary::day(&data, &date)?;
        out["nutrition"] = json!({"logged":summary["logged"],"total":summary["total"],"left":summary["left"],
      "proteinMin":summary["goal"]["pMin"],"proteinMax":summary["goal"]["pMax"]});
        out["hint"] = json!(if !summary["logged"].as_bool().unwrap_or(false) {
            "当天还没有记餐，先核对已经吃过的食物。".to_string()
        } else if let Some(left) = summary["left"]["kcal"].as_f64() {
            let balance = if left < 0. { "超出参考" } else { "剩余" };
            format!(
                "按已记餐食，{balance}约 {:.0} kcal。{}",
                left.abs(),
                s(&summary, "advice")
            )
        } else {
            "当日还有缺失的营养值，先核对份量和标签。".to_string()
        });
    }
    Ok(out)
}
fn as_time(t: NaiveDateTime) -> String {
    t.format("%Y-%m-%dT%H:%M").to_string()
}

pub fn due(c: &Connection, agent: bool, clock: NaiveDateTime) -> Res<Vec<Value>> {
    let mut q = c.prepare("SELECT body FROM records WHERE kind='reminder' AND deleted=0")?;
    let mut items = Vec::new();
    for raw in q.query_map([], |r| r.get::<_, String>(0))? {
        let rule: Value = serde_json::from_str(&raw?)?;
        if rule["enabled"] != true {
            continue;
        }
        let via_agent = rule["delivery"] == "agent";
        if agent && !via_agent {
            continue;
        }
        let time = NaiveTime::parse_from_str(s(&rule, "clock"), "%H:%M")?;
        for date in [clock.date() - Duration::days(1), clock.date()] {
            let at = date.and_time(time);
            let age = (clock - at).num_minutes();
            if at > clock || as_time(at).as_str() < s(&rule, "startsAt") {
                continue;
            }
            if !rule["days"]
                .as_array()
                .is_some_and(|a| a.contains(&json!(date.weekday().number_from_monday())))
            {
                continue;
            }
            let key = format!("event-{}-{}-{}", s(&rule, "id"), rule["rev"], date);
            let state = get(c, &key)?.unwrap_or(Value::Null);
            let status = s(&state, "status");
            if matches!(status, "skip" | "delivered") {
                continue;
            }
            let until = state["until"]
                .as_str()
                .and_then(|t| NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M").ok());
            if until.is_some_and(|t| t > clock) {
                continue;
            }
            let end = (at + Duration::minutes(WINDOW))
                .max(until.map(|t| t + Duration::minutes(15)).unwrap_or(at));
            if clock >= end {
                continue;
            }
            // Agent gets an exclusive window. Without a reply, desktop takes over, including after a restart.
            let external = via_agent && age < GRACE && state.is_null();
            if agent != external {
                continue;
            }
            let mut item = check(c, &rule, at)?;
            if item["shouldAsk"] != true {
                continue;
            }
            let basis = hash(item.to_string().as_bytes());
            let rev = state["rev"].as_i64().unwrap_or(0);
            item["key"] = json!(key);
            item["token"] = json!(hash(format!("{key}:{rev}:{basis}").as_bytes()));
            item["scheduledAt"] = json!(as_time(at));
            item["expiresAt"] = json!(as_time(if external {
                at + Duration::minutes(GRACE)
            } else {
                end
            }));
            item["delivery"] = rule["delivery"].clone();
            if state["basis"] == basis && state["message"].is_string() {
                item["message"] = state["message"].clone();
            }
            items.push(item);
        }
    }
    items.sort_by(|a, b| s(a, "scheduledAt").cmp(s(b, "scheduledAt")));
    Ok(items)
}

pub fn respond(c: &Connection, p: &Value, actor: &str, clock: NaiveDateTime) -> Res<Value> {
    let agent = actor == "agent";
    let action = s(p, "action");
    if !(if agent {
        matches!(action, "publish" | "delivered")
    } else {
        matches!(action, "snooze" | "skip")
    }) {
        return Err("此入口不允许该提醒操作".into());
    }
    let item = due(c, agent, clock)?
        .into_iter()
        .find(|r| r["token"] == p["token"])
        .ok_or("提醒已过期、已处理或记录有变化，请重新查询")?;
    let key = s(&item, "key");
    let prior = get(c, key)?;
    let rev = prior
        .as_ref()
        .and_then(|row| row["rev"].as_i64())
        .unwrap_or(0)
        + 1;
    let mut event = json!({"id":key,"kind":"promptState","rev":rev,"date":item["date"],"status":action,
    "origin":actor,"updatedAt":now()});
    if action == "snooze" {
        event["until"] = json!(as_time(clock + Duration::minutes(15)));
        if item["message"].is_string() {
            event["message"] = item["message"].clone();
            event["basis"] = prior.as_ref().unwrap()["basis"].clone();
        }
    }
    if action == "publish" {
        let message = s(p, "message").trim();
        if message.is_empty()
            || message.chars().count() > 500
            || message.chars().any(|x| x.is_control() && x != '\n')
        {
            return Err("请提供不超过 500 字的纯文字提醒".into());
        }
        let at = NaiveDateTime::parse_from_str(s(&item, "scheduledAt"), "%Y-%m-%dT%H:%M")?;
        let facts = check(c, &item, at)?;
        event["basis"] = json!(hash(facts.to_string().as_bytes()));
        event["message"] = json!(message);
    }
    write(c, &event, false, None)?;
    history(c, action, actor, prior.as_ref(), &event, false)?;
    Ok(json!({"ok":true,"status":action,"date":item["date"]}))
}

/// Claim each local toast once across windows/restarts. In-app questions remain actionable.
pub fn reserve(c: &Connection, clock: NaiveDateTime) -> Res<usize> {
    let mut count = 0;
    for item in due(c, false, clock)? {
        let key = s(&item, "key");
        let rev = get(c, key)?.and_then(|v| v["rev"].as_i64()).unwrap_or(0);
        let id = format!("toast:{key}:{rev}");
        count += c.execute(
            "INSERT OR IGNORE INTO receipts VALUES(?, 'system', '{}', ?)",
            params![id, now()],
        )?;
    }
    Ok(count)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn clock(t: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(&format!("2026-01-{t}"), "%Y-%m-%d %H:%M").unwrap()
    }
    fn conn(topic: &str, delivery: &str, time: &str) -> Connection {
        with_rule(
            json!({"topic":topic,"delivery":delivery,"meal":"晚餐","days":[1],"clock":time,"enabled":true}),
        )
    }
    fn with_rule(value: Value) -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("schema.sql")).unwrap();
        let mut r = rule(&value).unwrap();
        r["id"] = json!("r");
        r["rev"] = json!(1);
        r["kind"] = json!("reminder");
        r["startsAt"] = json!("2026-01-01T00:00");
        write(&c, &r, false, None).unwrap();
        c
    }
    fn one(c: &Connection, agent: bool, t: &str) -> Value {
        let mut items = due(c, agent, clock(t)).unwrap();
        assert_eq!(items.len(), 1);
        items.remove(0)
    }
    #[test]
    fn unnamed_rules_use_scheduled_time_and_legacy_rules_accept_timed_entries() {
        for (topic, delivery) in [("meal", "local"), ("advice", "agent")] {
            let c = with_rule(
                json!({"topic":topic,"delivery":delivery,"days":[1],"clock":"18:00","enabled":true}),
            );
            let agent = delivery == "agent";
            let mut meal =
                json!({"kind":"meal","id":"m","rev":1,"date":"2026-01-05","time":"15:59"});
            write(&c, &meal, false, None).unwrap();
            assert_eq!(one(&c, agent, "05 18:10")["meal"], "");
            meal["time"] = json!("16:00");
            write(&c, &meal, false, None).unwrap();
            assert!(due(&c, agent, clock("05 18:10")).unwrap().is_empty());
            let prompt = json!({"topic":topic});
            assert_eq!(
                check(&c, &prompt, clock("05 18:00")).unwrap()["shouldAsk"],
                false
            );
            assert_eq!(
                check(&c, &prompt, clock("05 18:01")).unwrap()["shouldAsk"],
                true
            );
        }
        let c = conn("meal", "local", "23:45");
        write(
            &c,
            &json!({"kind":"meal","id":"m","rev":1,"date":"2026-01-05","time":"00:15"}),
            false,
            None,
        )
        .unwrap();
        assert!(due(&c, false, clock("06 00:16")).unwrap().is_empty());
        assert!(!matches_meal(
            &json!({"time":"03:55"}),
            "",
            clock("05 04:01").time()
        ));
        assert!(!matches_meal(
            &json!({"name":"午餐"}),
            "",
            clock("05 12:00").time()
        ));
    }
    #[test]
    fn selected_weekdays_cross_midnight_and_autosuppression() {
        let c = conn("meal", "local", "23:40");
        assert!(due(&c, false, clock("05 23:39")).unwrap().is_empty());
        assert!(due(&c, false, clock("04 23:45")).unwrap().is_empty());
        assert!(due(&c, false, clock("06 01:40")).unwrap().is_empty());
        let item = one(&c, false, "06 00:04");
        assert_eq!(item["date"], "2026-01-05");
        assert!(due(&c, true, clock("06 00:04")).unwrap().is_empty());
        write(
            &c,
            &json!({"kind":"meal","id":"m","name":"晚餐","rev":1,"date":"2026-01-05"}),
            false,
            None,
        )
        .unwrap();
        assert!(due(&c, false, clock("06 00:05")).unwrap().is_empty());
        assert!(respond(
            &c,
            &json!({"token":item["token"],"action":"skip"}),
            "desktop",
            clock("06 00:05")
        )
        .is_err());
        let night = conn("review", "local", "01:30");
        assert_eq!(one(&night, false, "05 01:31")["date"], "2026-01-04");
        let weight = conn("weight", "local", "01:30");
        assert_eq!(one(&weight, false, "05 01:31")["date"], "2026-01-05");
    }
    #[test]
    fn toast_claim_once_snooze_skip_and_expire() {
        let c = conn("weight", "local", "10:00");
        let task = one(&c, false, "05 10:00");
        assert_eq!(reserve(&c, clock("05 10:00")).unwrap(), 1);
        assert_eq!(reserve(&c, clock("05 10:02")).unwrap(), 0);
        let p = json!({"token":task["token"],"action":"snooze"});
        respond(&c, &p, "desktop", clock("05 10:03")).unwrap();
        assert!(due(&c, false, clock("05 10:17")).unwrap().is_empty());
        let again = one(&c, false, "05 10:18");
        assert_ne!(task["token"], again["token"]);
        assert!(respond(&c, &p, "desktop", clock("05 10:18")).is_err());
        assert_eq!(reserve(&c, clock("05 10:18")).unwrap(), 1);
        respond(
            &c,
            &json!({"token":again["token"],"action":"skip"}),
            "desktop",
            clock("05 10:20"),
        )
        .unwrap();
        assert!(due(&c, false, clock("05 10:22")).unwrap().is_empty());
        assert_ne!(one(&c, false, "12 10:00")["token"], again["token"]);
    }
    #[test]
    fn agent_lease_reply_is_exclusive_and_no_double_delivery() {
        let c = conn("advice", "agent", "18:00");
        let t = clock("05 18:06");
        assert!(due(&c, false, t).unwrap().is_empty());
        let task = one(&c, true, "05 18:06");
        assert_eq!(task["nutrition"]["logged"], false);
        let p = json!({"token":task["token"],"action":"publish","message":"先核对已吃的份量。"});
        assert!(respond(&c, &p, "desktop", t).is_err());
        respond(&c, &p, "agent", t).unwrap();
        assert!(respond(&c, &p, "agent", t).is_err());
        assert!(due(&c, true, t).unwrap().is_empty());
        let published = one(&c, false, "05 18:07");
        assert_eq!(published["message"], p["message"]);
        write(&c,&json!({"kind":"meal","id":"m","name":"午餐","rev":1,"date":"2026-01-05","kcal":500,"protein":30,"carbs":70,"fat":10,"note":"private"}),false,None).unwrap();
        let changed = one(&c, false, "05 18:08");
        assert!(changed["message"].is_null());
        assert!(!changed.to_string().contains("private"));
        assert_eq!(changed["nutrition"]["left"]["kcal"], 2250.);
        let next = one(&c, true, "12 18:01");
        respond(
            &c,
            &json!({"token":next["token"],"action":"delivered"}),
            "agent",
            clock("12 18:02"),
        )
        .unwrap();
        assert!(due(&c, false, clock("12 18:22")).unwrap().is_empty());
        assert!(due(&c, true, clock("12 18:03")).unwrap().is_empty());
    }
    #[test]
    fn fallback_rejects_late_reply_and_accepts_zero_steps() {
        let c = conn("steps", "agent", "20:00");
        let task = one(&c, true, "05 20:19");
        let t = clock("05 20:20");
        assert!(due(&c, true, t).unwrap().is_empty());
        assert_eq!(due(&c, false, t).unwrap().len(), 1);
        assert!(respond(
            &c,
            &json!({"token":task["token"],"action":"delivered"}),
            "agent",
            t
        )
        .is_err());
        write(
            &c,
            &json!({"kind":"daily","id":"d","rev":1,"date":"2026-01-05","steps":0}),
            false,
            None,
        )
        .unwrap();
        assert!(due(&c, false, t).unwrap().is_empty());
    }
    #[test]
    fn validates_rules_and_disallows_agent_schedule_changes() {
        let temp = tempfile::tempdir().unwrap();
        let db = crate::Database::new(temp.path().join("test.sqlite3")).unwrap();
        let clock = Local::now().format("%H:%M").to_string();
        let mut p = json!({"kind":"reminder","requestId":"rules-id-1","value":{"topic":"steps","clock":clock,"days":[],"delivery":"agent","enabled":true}});
        assert!(db.call("save", p.clone(), "desktop").is_err());
        p["value"]["days"] = json!([1, 2, 3, 4, 5, 6, 7]);
        assert!(db.call("save", p.clone(), "agent").is_err());
        db.call("save", p, "desktop").unwrap();
        let item = db.call("reminders.due", json!({}), "agent").unwrap()["due"][0].clone();
        let p = json!({"token":item["token"],"action":"publish","message":"今天记步数了吗？","requestId":"agent-reply-1"});
        let result = db.call("reminders.reply", p.clone(), "agent").unwrap();
        assert_eq!(result, db.call("reminders.reply", p, "agent").unwrap());
        assert_eq!(
            db.call("reminders.due", json!({}), "desktop").unwrap()["due"][0]["message"],
            "今天记步数了吗？"
        );
        assert_eq!(db.reserve_alerts().unwrap(), 1);
        assert_eq!(db.reserve_alerts().unwrap(), 0);
        assert!(db.call("list", json!({}), "desktop").unwrap()["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| !matches!(s(r, "kind"), "meal" | "measure" | "daily")));
    }
}
