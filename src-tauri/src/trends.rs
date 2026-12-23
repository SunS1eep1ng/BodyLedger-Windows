//! Series for both charts and local clients. Every calendar day (or week)
//! gets a point; missing observations stay absent, including gaps before a mean.
use crate::{
    nutrition,
    storage::{s, Res},
    summary, validate,
};
use chrono::{Datelike, Duration, NaiveDate};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};

fn columns(metric: &str) -> Res<&'static [&'static str]> {
    Ok(match metric {
        "weight" => &["weight", "average"],
        "bodyFat" => &["bodyFat", "fatLow", "fatHigh"],
        "waist" => &["waist"],
        "chest" => &["chest", "arm", "thigh", "hip"],
        "kcal" => &["kcal"],
        "booked" => &["booked"],
        "protein" => &["protein", "fat", "carbs"],
        "steps" => &["steps"],
        "training" => &["training", "cardio"],
        "trainingMinutes" => &["trainingMinutes", "cardioMinutes"],
        "restHr" => &["restHr", "cardioHr"],
        "sleep" => &["sleep", "nap"],
        "fatigue" => &["fatigue", "hunger", "recovery"],
        _ => return Err("无法识别趋势指标，请核对 metric".into()),
    })
}

fn method_of(row: &Value) -> &str {
    match s(row, "method") {
        "" => "未注明",
        method => method,
    }
}

fn has_fat(row: &Value) -> bool {
    row["bodyFat"].is_number() || row["fatLow"].is_number()
}

fn sunday(day: NaiveDate) -> NaiveDate {
    day - Duration::days(day.weekday().num_days_from_sunday().into())
}

fn measurement(
    measures: &mut [&Value],
    keys: &[&str],
    method: &str,
    morning: &mut VecDeque<Option<f64>>,
) -> (Value, &'static str) {
    measures.sort_by_key(|&r| s(r, "time"));
    let mut values = json!({});
    let mut status = "";
    match keys[0] {
        "weight" => {
            let eligible = measures
                .iter()
                .find(|r| r["morning"] == true && r["include"] == true && r["weight"].is_number());
            if let Some(chosen) =
                eligible.or_else(|| measures.iter().rev().find(|r| r["weight"].is_number()))
            {
                values["weight"] = chosen["weight"].clone();
                status = if eligible.is_some() {
                    "有效晨重"
                } else {
                    "不计均值"
                };
            }
            morning.push_back(eligible.and_then(|r| r["weight"].as_f64()));
            if morning.len() > 7 {
                morning.pop_front();
            }
            if morning.len() == 7 {
                if let Some(total) = morning.iter().copied().sum::<Option<f64>>() {
                    values["average"] = json!(total / 7.);
                }
            }
        }
        "bodyFat" => {
            // Never combine an interval from one observation with another point estimate.
            if let Some(row) = measures
                .iter()
                .rev()
                .find(|r| method_of(r) == method && has_fat(r))
            {
                for &k in keys {
                    if row[k].is_number() {
                        values[k] = row[k].clone()
                    }
                }
            }
        }
        _ => {
            for &k in keys {
                if let Some(row) = measures.iter().rev().find(|r| r[k].is_number()) {
                    values[k] = row[k].clone();
                }
            }
        }
    }
    (values, status)
}

fn day_nutrition(
    rows: &[&Value],
    keys: &[&str],
    targets: &[Value],
    date: &str,
) -> (Value, &'static str) {
    let mut values = json!({});
    let meals: Vec<_> = rows
        .iter()
        .filter(|r| r["kind"] == "meal")
        .map(|r| {
            // Keep large historical snapshots out of the aggregation.
            json!({"kcal":r["kcal"],"protein":r["protein"],"fat":r["fat"],"carbs":r["carbs"]})
        })
        .collect();
    if meals.is_empty() {
        return (values, "");
    }
    if !rows
        .iter()
        .any(|r| r["kind"] == "daily" && r["complete"] == true)
    {
        return (values, "未记全");
    }
    let totals = nutrition::totals(&meals);
    for &key in keys {
        if totals[key].is_number() {
            values[key] = totals[key].clone()
        }
    }
    if values["kcal"].is_number() {
        values["goal"] = summary::target(targets, date)["kcal"].clone();
    }
    (values, "")
}

fn weekly_points(
    by_date: &HashMap<&str, Vec<&Value>>,
    targets: &[Value],
    from: NaiveDate,
    to: NaiveDate,
) -> Vec<Value> {
    let mut points = vec![];
    let mut week = sunday(from);
    while week <= to {
        let date = week.to_string();
        let mut values = json!({"weekly":summary::target(targets,&date)["weekly"]});
        let mut count = 0;
        let mut kcal = 0.;
        for offset in 0..7 {
            let day = (week + Duration::days(offset)).to_string();
            let Some(meals) = by_date.get(day.as_str()) else {
                continue;
            };
            if meals.iter().any(|row| row["kcal"].is_number()) {
                kcal += meals.iter().filter_map(|r| r["kcal"].as_f64()).sum::<f64>();
                count += 1;
            }
        }
        if count > 0 {
            values["booked"] = json!((kcal * 100.).round() / 100.)
        }
        points.push(json!({"date":date,"values":values,"status":format!("已记 {count} 天"),"recordedDays":count}));
        week += Duration::days(7);
    }
    points
}

fn summarize(points: &[Value], keys: &[&str]) -> Value {
    let mut summary = json!({});
    for &key in keys {
        let values: Vec<_> = points
            .iter()
            .filter_map(|p| p["values"][key].as_f64())
            .collect();
        if values.is_empty() {
            continue;
        }
        let count = values.len();
        let first = values[0];
        let last = values[count - 1];
        let total = values.iter().sum::<f64>();
        summary[key] = json!({"count":count,"total":total,"mean":total/count as f64,
            "first":first,"last":last,"change":(count>1).then_some(last-first)});
    }
    summary
}

pub(crate) fn series(data: &[Value], p: &Value) -> Res<Value> {
    let metric = s(p, "metric");
    let keys = columns(metric)?;
    let from = validate::date(s(p, "start"))?;
    let to = validate::date(s(p, "end"))?;
    if !(0..3660).contains(&(to - from).num_days()) {
        return Err("趋势起止日期应按时间顺序排列，最多查询 3660 天".into());
    }
    let weekly = metric == "booked";
    let start = match metric {
        "booked" => sunday(from),
        "weight" => from - Duration::days(6),
        _ => from,
    };
    let start_key = start.to_string();
    let end_key = if weekly {
        sunday(to) + Duration::days(6)
    } else {
        to
    };
    let end_key = end_key.to_string();
    let body = matches!(metric, "weight" | "bodyFat" | "waist" | "chest");
    let nutrition = matches!(metric, "kcal" | "protein");
    let mut by_date: HashMap<&str, Vec<&Value>> = HashMap::new();
    let mut methods = vec![];
    let mut seen = HashSet::new();
    let mut targets = vec![];
    for row in data {
        let kind = s(row, "kind");
        if kind == "target" && (weekly || metric == "kcal") {
            targets.push(row.clone());
            continue;
        }
        if metric == "bodyFat" && kind == "measure" && has_fat(row) {
            let method = method_of(row);
            if seen.insert(method) {
                methods.push(method);
            }
        }
        let day = s(row, "date");
        if day < start_key.as_str() || day > end_key.as_str() {
            continue;
        }
        if (body && kind == "measure")
            || ((weekly || nutrition) && kind == "meal")
            || (!weekly && !body && kind == "daily")
        {
            by_date.entry(day).or_default().push(row);
        }
    }
    let method = match s(p, "method") {
        "" => methods.first().copied().unwrap_or("未注明"),
        selected => selected,
    };
    let mut points = vec![];
    if weekly {
        points = weekly_points(&by_date, &targets, from, to);
    } else {
        let mut morning = VecDeque::new();
        for day in start.iter_days().take_while(|d| *d <= to) {
            let date = day.to_string();
            let mut records = by_date.remove(date.as_str()).unwrap_or_default();
            let (values, status) = if body {
                measurement(&mut records, keys, method, &mut morning)
            } else if nutrition {
                day_nutrition(&records, keys, &targets, &date)
            } else {
                let mut values = json!({});
                if let Some(row) = records.first() {
                    for &key in keys {
                        if let Some(flag) = row[key].as_bool() {
                            values[key] = json!(u8::from(flag))
                        } else if row[key].is_number() {
                            values[key] = row[key].clone()
                        }
                    }
                }
                (values, "")
            };
            if day >= from {
                let mut point = json!({"date":date,"values":values,"status":status});
                if metric == "weight" {
                    point["morningDays"] = json!(morning.iter().flatten().count());
                }
                points.push(point);
            }
        }
    }
    let observed = points
        .iter()
        .filter(|p| keys.iter().any(|k| p["values"][*k].is_number()))
        .count();
    let summary = summarize(&points, keys);
    let mut result = json!({"metric":metric,"start":from,"end":to,"observed":observed,"summary":summary,"points":points});
    if metric == "bodyFat" {
        result["methods"] = json!(methods);
        result["method"] = json!(method);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(rows: &[Value], metric: &str, start: &str, end: &str) -> Value {
        series(rows, &json!({"metric":metric,"start":start,"end":end})).unwrap()
    }

    #[test]
    fn weight_looks_back_six_days_and_never_imputes_a_gap() {
        let mut data: Vec<_> = (1..=7)
            .map(|i| {
                json!({"date":format!("2024-01-0{i}"),"kind":"measure",
            "weight":70+i,"morning":true,"include":true,"time":"07:30"})
            })
            .collect();
        data.push(json!({"date":"2024-01-07","kind":"measure","weight":77.9,"time":"21:30"}));
        data.push(json!({"date":"2024-01-08","kind":"measure","weight":79,"morning":true,"include":false}));
        let r = read(&data, "weight", "2024-01-07", "2024-01-09");
        assert_eq!(r["observed"], 2);
        assert_eq!(
            r["points"][0]["values"],
            json!({"weight":77,"average":74.0})
        );
        assert_eq!(r["points"][1]["values"], json!({"weight":79}));
        assert_eq!(r["points"][1]["status"], "不计均值");
        assert_eq!(r["points"][2]["values"], json!({}));
        assert_eq!(r["summary"]["weight"]["change"], 2.);
        assert_eq!(r["summary"]["average"]["count"], 1);
        data.remove(2);
        assert!(
            read(&data, "weight", "2024-01-07", "2024-01-07")["points"][0]["values"]["average"]
                .is_null()
        );
    }

    #[test]
    fn body_fat_method_and_latest_independent_measurements() {
        let date = "2024-01-01";
        let rows = [
            json!({"kind":"measure","date":date,"time":"11:00","method":"B","bodyFat":21,"waist":83,"arm":31}),
            json!({"kind":"measure","date":date,"time":"10:00","method":"A","fatLow":18,"fatHigh":20}),
            json!({"kind":"measure","date":date,"time":"08:00","method":"A","bodyFat":18,"waist":82,"chest":96,"arm":32}),
        ];
        let r = read(&rows, "bodyFat", date, date);
        assert_eq!(r["methods"], json!(["B", "A"]));
        assert_eq!(r["points"][0]["values"], json!({"bodyFat":21}));
        let a = series(
            &rows,
            &json!({"start":date,"end":date,"metric":"bodyFat","method":"A"}),
        )
        .unwrap();
        assert_eq!(a["points"][0]["values"], json!({"fatLow":18,"fatHigh":20}));
        assert_eq!(
            read(&rows, "waist", date, date)["points"][0]["values"]["waist"],
            83
        );
        assert_eq!(
            read(&rows, "chest", date, date)["points"][0]["values"],
            json!({"arm":31,"chest":96})
        );
    }

    #[test]
    fn weekly_includes_partial_nutrition_and_keeps_sunday_budget() {
        let rows = [
            crate::default_target(),
            json!({"kind":"target","date":"2024-01-07","kcal":2000,"weekly":14000}),
            json!({"kind":"target","date":"2024-01-09","kcal":2200,"weekly":15400}),
            json!({"kind":"meal","date":"2024-01-07","kcal":120,"protein":5,"fat":12}),
            json!({"kind":"meal","date":"2024-01-09","kcal":100.05,"protein":10,"carbs":2}),
            json!({"kind":"meal","date":"2024-01-09","kcal":50.1,"protein":5,"fat":1,"carbs":4}),
            json!({"kind":"daily","date":"2024-01-09","complete":true}),
            json!({"kind":"meal","date":"2024-01-13","kcal":15}),
        ];
        let r = read(&rows, "booked", "2024-01-09", "2024-01-14");
        assert_eq!(r["points"][0]["date"], "2024-01-07");
        assert_eq!(
            r["points"][0]["values"],
            json!({"booked":285.15,"weekly":14000})
        );
        assert_eq!(r["points"][0]["recordedDays"], 3);
        assert_eq!(r["points"][1]["values"], json!({"weekly":15400}));
        assert_eq!(r["observed"], 1);
        let calories = read(&rows, "kcal", "2024-01-07", "2024-01-09");
        assert_eq!(calories["points"][0]["status"], "未记全");
        assert_eq!(
            calories["points"][2]["values"],
            json!({"kcal":150.15,"goal":2200})
        );
        assert_eq!(calories["summary"]["kcal"]["mean"], 150.15);
        let macros = read(&rows, "protein", "2024-01-09", "2024-01-09");
        assert_eq!(
            macros["points"][0]["values"],
            json!({"protein":15.0,"carbs":6.0})
        );
    }

    #[test]
    fn activity_and_sleep_groups_keep_false_and_zero_but_omit_unknowns() {
        let rows = [
            json!({"kind":"daily","date":"2024-01-01","training":false,"cardio":true,"steps":0,"restHr":64,
                "sleep":6.5,"nap":1,"fatigue":2,"hunger":3,"recovery":4,"cardioMinutes":35}),
            json!({"kind":"daily","date":"2024-01-03","training":true,"steps":2000,"sleep":7.5}),
        ];
        let trend = |key| read(&rows, key, "2024-01-01", "2024-01-03");
        assert_eq!(trend("steps")["summary"]["steps"]["mean"], 1000.);
        assert_eq!(
            trend("training")["points"][0]["values"],
            json!({"training":0,"cardio":1})
        );
        assert_eq!(trend("training")["summary"]["training"]["total"], 1.);
        assert_eq!(
            trend("trainingMinutes")["points"][0]["values"]["cardioMinutes"],
            35
        );
        assert_eq!(trend("restHr")["points"][0]["values"], json!({"restHr":64}));
        assert_eq!(trend("sleep")["summary"]["sleep"]["mean"], 7.);
        assert_eq!(trend("sleep")["summary"]["nap"]["count"], 1);
        assert_eq!(
            trend("fatigue")["points"][0]["values"],
            json!({"fatigue":2,"hunger":3,"recovery":4})
        );
    }

    #[test]
    fn bounds_apply_only_to_requested_days() {
        let ten_years = read(&[], "weight", "2014-01-01", "2023-12-31");
        assert_eq!(ten_years["points"].as_array().unwrap().len(), 3652);
        for (key, start, end) in [
            ("steps", "2020-01-01", "2031-01-01"),
            ("bodyFat", "2021-01-02", "2021-01-01"),
            ("invalid", "2021-01-01", "2021-01-02"),
        ] {
            assert!(series(&[], &json!({"metric":key,"start":start,"end":end})).is_err());
        }
    }
}
