use crate::{
    nutrition,
    storage::{s, Res},
    validate,
};
use chrono::{Datelike, Duration};
use serde_json::{json, Value};
pub(crate) fn target<'a>(data: &'a [Value], date: &str) -> &'a Value {
    data.iter()
        .filter(|v| s(v, "kind") == "target" && (s(v, "date") <= date || v["id"] == "default"))
        .max_by_key(|v| s(v, "date"))
        .expect("默认目标")
}
fn round(n: f64) -> f64 {
    (n * 100.).round() / 100.
}
pub fn day(data: &[Value], date: &str) -> Res<Value> {
    let dt = validate::date(date)?;
    let start = dt - Duration::days(dt.weekday().num_days_from_sunday().into());
    let end = (start + Duration::days(6)).to_string();
    let start = start.to_string();
    let goal = target(data, date);
    let weekly = target(data, &start)["weekly"].as_f64().unwrap_or(19250.);
    let mut meals = vec![];
    let mut week = 0.;
    let mut days = std::collections::HashSet::new();
    let mut gaps = 0;
    for v in data.iter().filter(|v| v["kind"] == "meal") {
        let d = s(v, "date");
        if d >= start.as_str() && d <= end.as_str() {
            if let Some(k) = v["kcal"].as_f64() {
                week += k;
            } else {
                gaps += 1;
            }
            days.insert(d);
        }
        if d == date {
            meals.push(v.clone());
        }
    }
    let total = nutrition::totals(&meals);
    let mut left = json!({});
    for key in ["kcal", "protein", "fat", "carbs"] {
        left[key] = json!(goal[key]
            .as_f64()
            .zip(total[key].as_f64())
            .map(|(g, t)| round(g - t)));
    }
    let daily = data
        .iter()
        .find(|r| r["kind"] == "daily" && r["date"] == date);
    let complete = daily.is_some_and(|v| v["complete"] == true) && !meals.is_empty();
    let mornings =
        crate::trends::series(data, &json!({"metric":"weight","start":date,"end":date}))?;
    let morning = &mornings["points"][0];
    let advice = match (left["kcal"].as_f64(), total["protein"].as_f64()) {
        (Some(k), Some(p)) if k > 0. => {
            let need = round((goal["pMin"].as_f64().unwrap_or(0.) - p).max(0.));
            if need * 4. > k {
                "热量余量较少，按实际饥饿感安排，不必强行补齐蛋白质。".to_string()
            } else if need > 0. {
                format!("距离蛋白质下限还有 {need} g，下一餐可搭配瘦肉、蛋奶或豆制品。")
            } else {
                "蛋白质已达建议下限，可按饥饿感和训练安排调整主食。".to_string()
            }
        }
        (Some(k), _) if k <= 0. => "已达到当日热量预算，聚餐可以结合本周总量安排。".to_string(),
        _ => "部分营养数据待补齐。".to_string(),
    };
    Ok(
        json!({"date":date,"goal":goal,"total":total,"left":left,"logged":!meals.is_empty(),"complete":complete,
            "morningAverage":morning["values"]["average"],"morningDays":morning["morningDays"],
            "week":{"start":start,"end":end,"budget":weekly,"used":round(week),"left":round(weekly-week),"days":days.len(),"unknown":gaps},"advice":advice}),
    )
}
fn small(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        for key in ["legacyRaw", "legacyLine", "media", "image", "batch"] {
            o.remove(key);
        }
        for val in o.values_mut() {
            if val.is_object() || val.is_array() {
                *val = small(val.take());
            }
        }
    }
    if let Some(a) = v.as_array_mut() {
        for val in a {
            *val = small(val.take());
        }
    }
    v
}
pub(crate) fn food_matches<'a>(data: &'a [Value], p: &Value) -> Res<Vec<&'a Value>> {
    use std::collections::HashMap;
    let tab = match s(p, "tab") {
        "" | "all" | "全部" => "all",
        "recent" | "最近" => "recent",
        "favorite" | "收藏" => "favorite",
        "custom" | "自建" => "custom",
        "archived" | "已归档" => "archived",
        _ => return Err("不支持的食物筛选 tab".into()),
    };
    let mut meals: Vec<_> = data.iter().filter(|r| r["kind"] == "meal").collect();
    meals.sort_by_key(|r| s(r, "date"));
    let recent: HashMap<_, _> = meals
        .into_iter()
        .flat_map(|r| r["items"].as_array().into_iter().flatten())
        .enumerate()
        .map(|(index, line)| (s(line, "foodId"), index + 1))
        .collect();
    let query = s(p, "query")
        .to_lowercase()
        .replace("中粒熟白米饭", "中粒 熟白米饭")
        .replace("中粒熟米饭", "中粒 熟米饭");
    let words: Vec<_> = query.split_whitespace().collect();
    let mut matches: Vec<_> = data
        .iter()
        .filter(|r| r["kind"] == "food" && (r["archived"] == true) == (tab == "archived"))
        .filter(|r| match tab {
            "recent" => recent.contains_key(s(r, "id")),
            "favorite" => r["favorite"] == true,
            "custom" => !s(r, "id").starts_with("usda-"),
            _ => true,
        })
        .filter(|r| {
            if words.is_empty() {
                return true;
            }
            let text = [
                "name", "brand", "alias", "flavor", "barcode", "code", "state", "package",
            ]
            .map(|k| s(r, k))
            .join(" ")
            .to_lowercase();
            words.iter().all(|k| text.contains(k))
        })
        .collect();
    matches.sort_by_key(|r| {
        let id = s(r, "id");
        (
            tab != "recent" && r["favorite"] != true,
            tab != "recent" && id.starts_with("usda-"),
            std::cmp::Reverse(recent.get(id).copied().unwrap_or_default()),
        )
    });
    Ok(matches)
}
pub fn query(data: &[Value], action: &str, p: &Value) -> Res<Value> {
    let date = s(p, "date");
    let limit = p["limit"].as_u64().unwrap_or(30).clamp(1, 200) as usize;
    if action == "food.search" {
        let found = food_matches(data, p)?;
        let offset = p["offset"].as_u64().unwrap_or(0) as usize;
        return Ok(small(
            json!({"count":found.len(),"foods":found.into_iter().skip(offset).take(limit).collect::<Vec<_>>()}),
        ));
    }
    if action == "stats" {
        if !s(p, "method").is_empty() && p["metric"] != "bodyFat" {
            return Err("体脂来源 method 仅用于 bodyFat 指标".into());
        }
        if p["metric"].is_string() {
            return crate::trends::series(data, p);
        }
    }
    if action == "summary" {
        return day(data, date);
    }
    let (start, end) = if date.is_empty() {
        (s(p, "start"), s(p, "end"))
    } else {
        (date, date)
    };
    let span = (validate::date(end)? - validate::date(start)?).num_days();
    if !(0..=366).contains(&span) {
        return Err("每次请查询不超过一年的日期范围".into());
    }
    let kind = s(p, "kind");
    let filtered: Vec<_> = data
        .iter()
        .filter(|v| {
            matches!(s(v, "kind"), "meal" | "daily" | "measure" | "target")
                && s(v, "date") >= start
                && s(v, "date") <= end
                && (kind.is_empty() || s(v, "kind") == kind)
        })
        .collect();
    if action == "records" {
        return Ok(small(
            json!({"count":filtered.len(),"records":filtered.into_iter().take(limit).collect::<Vec<_>>()}),
        ));
    }
    let mut totals = 0.;
    let mut full = 0;
    let mut days = vec![];
    for offset in 0..=span {
        let d = (validate::date(start)? + Duration::days(offset)).to_string();
        let meals: Vec<_> = filtered
            .iter()
            .filter(|v| v["kind"] == "meal" && v["date"] == d)
            .map(|v| (**v).clone())
            .collect();
        let daily = filtered
            .iter()
            .find(|v| v["kind"] == "daily" && v["date"] == d);
        let complete = daily.is_some_and(|v| v["complete"] == true) && !meals.is_empty();
        let nutrients = nutrition::totals(&meals);
        if complete {
            if let Some(n) = nutrients["kcal"].as_f64() {
                full += 1;
                totals += n;
            }
        }
        let measures: Vec<_> = filtered
            .iter()
            .filter(|v| v["kind"] == "measure" && v["date"] == d)
            .collect();
        if daily.is_some() || !meals.is_empty() || !measures.is_empty() {
            days.push(json!({"date":d,"complete":complete,"total":(!meals.is_empty()).then_some(nutrients),"daily":daily,"measurements":measures}));
        }
    }
    Ok(small(
        json!({"days":days,"completeDays":full,"meanKcal":(full>0).then(||round(totals/f64::from(full)))}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remaining_calories_with_missing_protein_are_not_over_budget() {
        let data = [
            crate::default_target(),
            json!({"kind":"meal","date":"2024-01-01","kcal":500}),
        ];
        let summary = day(&data, "2024-01-01").unwrap();
        assert!(summary["left"]["kcal"].as_f64().unwrap() > 0.);
        assert_eq!(summary["advice"], "部分营养数据待补齐。");
    }
}
