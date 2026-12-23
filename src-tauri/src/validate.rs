use crate::storage::{s, Res};
use base64::Engine;
use chrono::NaiveDate;
use serde_json::{json, Value};
pub fn date(day: &str) -> Res<NaiveDate> {
    if day.len() != 10 || !("1900-01-01"..="9998-12-31").contains(&day) {
        return Err("日期应为 YYYY-MM-DD".into());
    }
    Ok(NaiveDate::parse_from_str(day, "%Y-%m-%d").map_err(|_| "无效日期")?)
}
pub fn image(data: &str) -> Res<&str> {
    if data.len() > 4_200_000 {
        return Err("图片过大，请选择 3 MB 以内的照片".into());
    }
    let (header, raw) = data.split_once(',').ok_or("无效图片")?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(raw)?;
    if !match header {
        "data:image/jpeg;base64" => bytes.starts_with(&[255, 216, 255]),
        "data:image/png;base64" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "data:image/webp;base64" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
        _ => false,
    } {
        return Err("请选择 JPEG、PNG 或 WebP 格式的本地照片".into());
    }
    Ok(data)
}
pub fn other(v: &Value, k: &str) -> Res<Value> {
    type Fields<'a> = (&'a [(&'a str, f64, f64)], &'a [&'a str], &'a [&'a str]);
    let (numbers, texts, flags): Fields<'_> = match k {
        "daily" => (
            &[
                ("steps", 0., 500000.),
                ("trainingMinutes", 0., 1440.),
                ("cardioMinutes", 0., 1440.),
                ("resistance", 0., 10000.),
                ("cardioHr", 1., 300.),
                ("restHr", 1., 300.),
                ("sleep", 0., 24.),
                ("nap", 0., 24.),
                ("fatigue", 1., 5.),
                ("hunger", 1., 5.),
                ("recovery", 1., 5.),
            ],
            &["cardioName", "note"],
            &["training", "cardio", "complete"],
        ),
        "measure" => (
            &[
                ("weight", 0.1, 1500.),
                ("low", 0.1, 1500.),
                ("high", 0.1, 1500.),
                ("waist", 0.1, 500.),
                ("arm", 0.1, 500.),
                ("chest", 0.1, 500.),
                ("hip", 0.1, 500.),
                ("thigh", 0.1, 500.),
                ("bodyFat", 0., 100.),
                ("fatLow", 0., 100.),
                ("fatHigh", 0., 100.),
            ],
            &["method", "time", "note"],
            &["include", "morning"],
        ),
        "profile" => (
            &[
                ("height", 30., 300.),
                (
                    "birthYear",
                    1900.,
                    chrono::Local::now().format("%Y").to_string().parse()?,
                ),
            ],
            &[
                "name",
                "sex",
                "limits",
                "diet",
                "training",
                "note",
                "background",
                "baseline",
                "rules",
                "preferences",
            ],
            &[],
        ),
        "photo" => (&[], &["pose", "note"], &[]),
        _ => return Err("未知的记录类型".into()),
    };
    let mut out = json!({});
    for &(key, min, max) in numbers {
        if v[key].is_null() {
            continue;
        }
        let n = v[key].as_f64().ok_or_else(|| format!("{key} 需要数值"))?;
        if n < min
            || n > max
            || (matches!(
                key,
                "steps" | "birthYear" | "fatigue" | "hunger" | "recovery"
            ) && n.fract() != 0.)
        {
            return Err(format!("{key} 取值范围为 {min}–{max}").into());
        }
        out[key] = v[key].clone()
    }
    if k == "measure" && out == json!({}) {
        return Err("至少填写一项身体测量值".into());
    }
    for &key in texts {
        if v[key].is_null() {
            continue;
        }
        let txt = v[key].as_str().ok_or("需要文字信息")?.trim();
        if txt.chars().count() > if k == "profile" { 32000 } else { 5000 } {
            return Err("文本内容过长".into());
        }
        if !txt.is_empty() {
            out[key] = json!(txt);
        }
    }
    for &key in flags {
        if !v[key].is_null() {
            out[key] = json!(v[key].as_bool().ok_or("状态无效")?)
        }
    }
    if k == "measure" {
        if let (Some(low), Some(value), Some(high)) = (
            out["fatLow"].as_f64(),
            out["bodyFat"].as_f64(),
            out["fatHigh"].as_f64(),
        ) {
            if !(low..=high).contains(&value) {
                return Err("体脂率应在估算区间内".into());
            }
        }
        if let Some(t) = out["time"].as_str() {
            chrono::NaiveTime::parse_from_str(t, "%H:%M").map_err(|_| "时间格式请用 HH:mm")?;
        }
        if out["include"] == true && (out["morning"] != true || out["weight"].is_null()) {
            return Err("只有原始晨重可以参与晨重均值".into());
        }
        for (l, h) in [("low", "high"), ("fatLow", "fatHigh")] {
            if out[l].is_null() != out[h].is_null() || out[l].as_f64() > out[h].as_f64() {
                return Err("请同时填写有效的上下限".into());
            }
        }
    }
    if k == "profile" && s(&out, "name").is_empty() {
        return Err("请填写昵称".into());
    }
    if k == "daily"
        && ((out["training"] == false && !out["trainingMinutes"].is_null())
            || (out["cardio"] == false
                && ["cardioName", "cardioMinutes", "cardioHr", "resistance"]
                    .iter()
                    .any(|k| !out[*k].is_null())))
    {
        return Err("未运动时不能同时填写运动详情".into());
    }
    if k == "daily" && out["sleep"].as_f64().unwrap_or(0.) + out["nap"].as_f64().unwrap_or(0.) > 24.
    {
        return Err("一天睡眠合计不能超过 24 小时".into());
    }
    Ok(out)
}
