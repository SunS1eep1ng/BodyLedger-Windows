//! Deterministic calculations shared by the desktop and agent entry points.
//! All numbers for a new line come from a trusted food record. Edits can
//! reference a previous line in the stored meal, never a client snapshot.
use serde_json::{json, Value};
use std::collections::HashSet;

type Checked<T> = Result<T, String>;
const MACROS: [&str; 4] = ["kcal", "protein", "fat", "carbs"];
const EXTRAS: [&str; 8] = [
    "fiber",
    "sugar",
    "saturated",
    "sodium",
    "totalCarbs",
    "creatine",
    "minKcal",
    "maxKcal",
];
const UNITS: [&str; 6] = ["g", "mL", "份", "粒", "个", "袋"];

fn text<'a>(v: &'a Value, key: &str, max_len: usize) -> Checked<&'a str> {
    let s = v[key]
        .as_str()
        .ok_or_else(|| format!("请填写 {key}"))?
        .trim();
    if s.is_empty() {
        return Err(format!("请填写 {key}"));
    }
    if s.chars().count() > max_len || s.contains('\0') {
        return Err(format!("{key} 内容无效，最多 {max_len} 字"));
    }
    Ok(s)
}

fn optional_text(v: &Value, out: &mut Value, key: &str, max_len: usize) -> Checked<()> {
    if !v[key].is_null() && !v[key].as_str().is_some_and(|x| x.trim().is_empty()) {
        out[key] = json!(text(v, key, max_len)?);
    }
    Ok(())
}

fn number(v: &Value, key: &str, min: f64, max: f64) -> Checked<f64> {
    v[key]
        .as_f64()
        .filter(|x| (min..=max).contains(x))
        .ok_or_else(|| format!("{key} 应为 {min} 到 {max} 之间的数值"))
}

fn unit(v: &Value) -> Checked<&str> {
    v["unit"]
        .as_str()
        .filter(|u| UNITS.contains(u))
        .ok_or_else(|| "请指定计量单位（g、mL、份、粒、个或袋）".into())
}

// Keep the legacy convention: round each line, then add integer hundredths.
// A small epsilon protects values such as 1.005 from binary rounding error.
fn cents(x: f64) -> i64 {
    ((x + 1e-9) * 100.0).round() as i64
}

fn rounded(x: f64) -> f64 {
    cents(x) as f64 / 100.0
}

fn energy(food: &Value) -> Option<f64> {
    food["kj"]
        .as_f64()
        .map(|kj| kj / 4.184)
        .or_else(|| food["kcal"].as_f64())
}

pub fn food(v: &Value) -> Checked<Value> {
    let name = text(v, "name", 200)?;
    let source = text(v, "source", 16)?;
    if !matches!(source, "label" | "usda" | "measured" | "estimate") {
        return Err("请选择包装标签、USDA、实测或估算来源".into());
    }
    let unit = unit(v)?;
    let basis = number(v, "basis", 0.01, 100_000.0)?;
    if unit == "粒" && basis.fract() != 0.0 {
        return Err("每份粒数应为整数".into());
    }
    let mut out = json!({"name":name,"source":source,"unit":unit,"basis":basis});
    for key in [
        "brand", "code", "alias", "flavor", "barcode", "package", "state",
    ] {
        optional_text(v, &mut out, key, 256)?;
    }
    optional_text(v, &mut out, "note", 4096)?;
    for key in ["archived", "favorite"] {
        if !v[key].is_null() {
            out[key] = json!(v[key]
                .as_bool()
                .ok_or_else(|| format!("{key} 必须为布尔值"))?);
        }
    }
    for key in MACROS
        .into_iter()
        .chain(EXTRAS)
        .chain(["kj", "density", "grams"])
    {
        if !v[key].is_null() {
            let (min, max) = match key {
                "density" => (0.001, 100.0),
                "grams" => (0.001, 100_000.0),
                _ => (0.0, 100_000_000.0),
            };
            out[key] = json!(number(v, key, min, max)?);
        }
    }
    if let Some(kj) = out["kj"].as_f64() {
        out["kcal"] = json!(rounded(kj / 4.184));
    }
    match (out["minKcal"].as_f64(), out["maxKcal"].as_f64()) {
        (None, None) => (),
        (Some(low), Some(high)) if low <= high => {
            let point = out["kcal"].as_f64().unwrap_or((low + high) / 2.0);
            if !(low..=high).contains(&point) {
                return Err("记账热量应在估算区间内".into());
            }
            out["kcal"] = json!(point);
        }
        _ => return Err("请同时填写热量区间的上下限，并确认下限不高于上限".into()),
    }
    // US total carbohydrate includes fiber. A domestic packaging label
    // already supplies the value to book and must not be adjusted again.
    if source == "usda" {
        if let Some(total) = out["totalCarbs"].as_f64() {
            let fiber = out["fiber"].as_f64().unwrap_or(0.0);
            if fiber > total {
                return Err("USDA 膳食纤维不能高于总碳水".into());
            }
            out["carbs"] = json!(rounded(total - fiber));
        }
    }
    Ok(out)
}

pub fn target(v: &Value) -> Checked<Value> {
    let mut out = json!({"date":v["date"],"phase":text(v,"phase",100)?});
    for key in ["protein", "fat", "carbs", "pMin", "pMax", "fMin", "fMax"] {
        out[key] = json!(number(v, key, 0.0, 10_000.0)?);
    }
    out["kcal"] = json!(number(v, "kcal", 1.0, 100_000.0)?);
    out["weekly"] = json!(number(v, "weekly", 1.0, 700_000.0)?);
    optional_text(v, &mut out, "rules", 16000)?;
    if !v["flexMeals"].is_null() {
        let n = number(v, "flexMeals", 0., 7.)?;
        if n.fract() != 0. {
            return Err("弹性聚餐次数应为整数".into());
        }
        out["flexMeals"] = json!(n as u8);
    }
    for (key, low, high, label) in [
        ("protein", "pMin", "pMax", "蛋白质"),
        ("fat", "fMin", "fMax", "脂肪"),
    ] {
        let range = out[low].as_f64().unwrap()..=out[high].as_f64().unwrap();
        if !range.contains(&out[key].as_f64().unwrap()) {
            return Err(format!("{label}目标应在上下限之间"));
        }
    }
    Ok(out)
}

/// Convert only when the corresponding food-specific factor is known.
/// Keep full precision until the final nutrient amount for the line.
fn convert(f: &Value, qty: f64, from: &str) -> Checked<f64> {
    let to = unit(f)?;
    if from == to {
        return Ok(qty);
    }
    let density = || number(f, "density", 0.001, 100.0).map_err(|_| "请先在食物库填写密度（g/mL）");
    let grams = || number(f, "grams", 0.001, 100_000.0).map_err(|_| "请先在食物库填写每单位克重");
    match (from, to) {
        ("mL", "g") => Ok(qty * density()?),
        ("g", "mL") => Ok(qty / density()?),
        ("份", "g") => Ok(qty * grams()?),
        ("个", "g") if f["source"] == "usda" && f["code"] == "173424" => Ok(qty * grams()?),
        ("g", "份" | "粒" | "个" | "袋") => Ok(qty / grams()?),
        _ => Err(format!("无法从 {from} 换算到 {to}，请核对食物单位")),
    }
}

fn calculate_line(
    item: &Value,
    food_id: &str,
    f: &Value,
    qty: f64,
    input_unit: &str,
) -> Checked<Value> {
    let converted = convert(f, qty, input_unit)?;
    let ratio = converted / number(f, "basis", 0.01, 100_000.0)?;
    let mut line = json!({
        "foodId": food_id, "qty": qty, "unit": input_unit,
        "food": f, "convertedQty": converted, "source":f["source"],
    });
    if !f["rev"].is_null() {
        line["foodRev"] = f["rev"].clone();
    }
    optional_text(item, &mut line, "note", 2048)?;
    for key in MACROS.into_iter().chain(EXTRAS) {
        let base = if key == "kcal" {
            energy(f)
        } else {
            f[key].as_f64()
        };
        if let Some(base) = base {
            let amount = base * ratio;
            if !(0.0..=10_000_000_000.0).contains(&amount) {
                return Err("营养换算结果异常，请核对基准、单位和份量".into());
            }
            line[key] = json!(rounded(amount));
        } else if MACROS.contains(&key) {
            return Err(format!(
                "{} 缺少 {key}，请先补齐热量和三大营养素",
                f["name"].as_str().unwrap_or("该食物")
            ));
        }
    }
    Ok(line)
}

fn line(
    item: &Value,
    foods: &[Value],
    old: Option<&Value>,
    used_indices: &mut HashSet<usize>,
) -> Checked<Value> {
    let food_id = text(item, "foodId", 200)?;
    let input_unit = unit(item)?;
    let qty = number(item, "qty", 0.01, 100_000.0)?;
    if (qty * 100.0 - (qty * 100.0).round()).abs() > 1e-6 {
        return Err("食用量最多保留两位小数".into());
    }
    if input_unit == "粒" && qty.fract() != 0.0 {
        return Err("请填写整数粒数".into());
    }
    let previous = if item["index"].is_null() {
        None
    } else {
        let index = item["index"]
            .as_u64()
            .and_then(|i| usize::try_from(i).ok())
            .ok_or("原餐食行号无效")?;
        let row = old
            .and_then(|m| m["items"].get(index))
            .ok_or("原餐食行已不存在，请刷新")?;
        if !used_indices.insert(index) || row["foodId"] != food_id {
            return Err("原餐食行号重复或与食物不匹配，替换食物时请作为新行添加".into());
        }
        Some(row)
    };
    let mut temporary;
    let f = if let Some(row) = previous {
        &row["food"]
    } else if food_id.starts_with("temp-") {
        temporary = food(&item["temporary"])?;
        temporary["id"] = json!(food_id);
        temporary["rev"] = json!(0);
        temporary["temporary"] = json!(true);
        &temporary
    } else {
        foods
            .iter()
            .find(|f| f["id"] == food_id && f["archived"] != true)
            .ok_or("食物不存在或已归档，请重新选择")?
    };
    if !item["foodRev"].is_null()
        && (item["foodRev"].as_u64().is_none() || item["foodRev"] != f["rev"])
    {
        return Err("食物版本已变化，请刷新后重新试算".into());
    }
    if let Some(row) = previous {
        if row["qty"].as_f64() == Some(qty) && row["unit"] == input_unit {
            // Legacy values may reflect historical rounding or a one-off
            // adjustment. A metadata-only edit must leave them untouched.
            let mut saved = row.clone();
            if item.get("note").is_some() {
                saved.as_object_mut().unwrap().remove("note");
                optional_text(item, &mut saved, "note", 2048)?;
            }
            return Ok(saved);
        }
    }
    let mut saved = calculate_line(item, food_id, f, qty, input_unit)?;
    if item.get("note").is_none() {
        if let Some(row) = previous {
            optional_text(row, &mut saved, "note", 2048)?;
        }
    }
    Ok(saved)
}

// Old clients may still send a meal label. Neither edits nor historical imports
// should invent a label or replace a missing observation time with today's clock.
pub(crate) fn meal_fields(v: &Value, old: Option<&Value>, out: &mut Value) -> Checked<()> {
    let source = |key: &str| {
        if v[key].is_null() {
            old.unwrap_or(v)
        } else {
            v
        }
    };
    optional_text(source("name"), out, "name", 60)?;
    let time = &source("time")["time"];
    if !time.is_null() {
        let t = time.as_str().ok_or("时间格式请用 HH:mm")?;
        if t.len() != 5
            || t.contains(char::is_whitespace)
            || chrono::NaiveTime::parse_from_str(t, "%H:%M").is_err()
        {
            return Err("时间格式请用 HH:mm".into());
        }
        out["time"] = time.clone();
    }
    Ok(())
}

pub fn meal(v: &Value, foods: &[Value], old: Option<&Value>) -> Checked<Value> {
    let rows = v["items"]
        .as_array()
        .filter(|rows| (1..=100).contains(&rows.len()))
        .ok_or("每餐请选择 1 至 100 项食物")?;
    let mut used = HashSet::new();
    let items = rows
        .iter()
        .enumerate()
        .map(|(i, item)| {
            line(item, foods, old, &mut used).map_err(|e| format!("第 {} 项：{e}", i + 1))
        })
        .collect::<Checked<Vec<_>>>()?;
    let mut out = totals(&items);
    out["date"] = v["date"].clone();
    meal_fields(v, old, &mut out)?;
    out["items"] = Value::Array(items);
    optional_text(v, &mut out, "note", 4096)?;
    Ok(out)
}

/// Empty selection has a zero contribution to a budget. Unknown values on
/// populated rows propagate to the corresponding total, never to zero.
pub fn totals(meals: &[Value]) -> Value {
    let mut out = json!({});
    for key in MACROS {
        let sum = meals
            .iter()
            .try_fold(0_i64, |sum, row| sum.checked_add(cents(row[key].as_f64()?)));
        out[key] = json!(sum.map(|n| n as f64 / 100.0));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({"id":"f","rev":2,"name":"测试样本","source":"label","unit":"g","basis":100,
            "kcal":110,"protein":6,"fat":0,"carbs":18,"fiber":2})
    }
    fn serving(qty: f64, unit: &str) -> Value {
        json!({"foodId":"f","qty":qty,"unit":unit})
    }
    fn draft(items: Vec<Value>) -> Value {
        json!({"date":"2020-05-02","name":"测试餐","items":items})
    }
    fn book(f: Value, item: Value) -> Checked<Value> {
        meal(&draft(vec![item]), &[f], None)
    }

    #[test]
    fn original_kj_and_density_are_applied_before_rounding() {
        let mut label = sample();
        label["unit"] = json!("mL");
        label["kj"] = json!(419);
        label["density"] = json!(1.25);
        let mut clean = food(&label).unwrap();
        assert_eq!(clean["kcal"], 100.14);
        assert_eq!(clean["kj"], 419.0);
        clean["id"] = json!("f");
        let m = book(clean, serving(250.0, "g")).unwrap();
        assert_eq!(m["kcal"], 200.29);
        assert_eq!(m["items"][0]["qty"], 250.0);
        assert_eq!(m["items"][0]["convertedQty"], 200.0);
        assert_eq!(m["protein"], 12.0);
        assert_eq!(m["carbs"], 36.0);
        assert_eq!(m["items"][0]["fiber"], 4.0);
        assert!(m["items"][0]["sodium"].is_null());
    }

    #[test]
    fn alternative_units_must_be_defined_per_food() {
        assert!(book(sample(), serving(60.0, "mL")).is_err());
        assert!(book(sample(), serving(1.0, "份")).is_err());
        let mut f = sample();
        f["density"] = json!(0.85);
        f["grams"] = json!(50);
        let ml = book(f.clone(), serving(100.0, "mL")).unwrap();
        assert_eq!(ml["kcal"], 93.5);
        assert_eq!(book(f, serving(2.0, "份")).unwrap()["kcal"], 110.0);
    }

    #[test]
    fn countable_supplements_keep_active_ingredients_separate() {
        let mut f = sample();
        f["unit"] = json!("粒");
        f["basis"] = json!(4);
        f["grams"] = json!(5);
        f["creatine"] = json!(2);
        f["protein"] = json!(0);
        assert!(book(f.clone(), serving(0.5, "粒")).is_err());
        for item in [serving(2.0, "粒"), serving(10.0, "g")] {
            let m = book(f.clone(), item).unwrap();
            assert_eq!(m["items"][0]["creatine"], 1.0);
            assert_eq!(m["protein"], 0.0);
            assert_eq!(m["carbs"], 9.0);
        }
    }

    #[test]
    fn only_usda_deducts_known_fiber_from_total_carbs() {
        let mut f = sample();
        f["totalCarbs"] = json!(18);
        assert_eq!(food(&f).unwrap()["carbs"], 18.0);
        f["source"] = json!("usda");
        let usda = food(&f).unwrap();
        assert_eq!(usda["carbs"], 16.0);
        assert_eq!(food(&usda).unwrap()["carbs"], 16.0);
        f["fiber"] = Value::Null;
        let missing = food(&f).unwrap();
        assert_eq!(missing["carbs"], 18.0);
        assert!(missing["fiber"].is_null());
        f["fiber"] = json!(19);
        assert!(food(&f).is_err());
    }

    #[test]
    fn estimates_retain_intervals_and_prefer_explicit_point() {
        let mut f = sample();
        f["source"] = json!("estimate");
        f["minKcal"] = json!(80);
        assert!(food(&f).is_err());
        f["maxKcal"] = json!(120);
        let mut clean = food(&f).unwrap();
        clean["id"] = json!("f");
        let m = book(clean, serving(25.0, "g")).unwrap();
        assert_eq!(m["kcal"], 27.5);
        assert_eq!(m["items"][0]["minKcal"], 20.0);
        assert_eq!(m["items"][0]["maxKcal"], 30.0);
        f["kcal"] = json!(150);
        assert!(food(&f).is_err());
        f["kcal"] = Value::Null;
        assert_eq!(food(&f).unwrap()["kcal"], 100.0);
    }

    #[test]
    fn history_uses_previous_snapshot_and_preserves_manual_values() {
        let mut old = book(sample(), serving(100.0, "g")).unwrap();
        old["items"][0]["kcal"] = json!(109.99);
        old["items"][0]["note"] = json!("特殊修正");
        let mut current = sample();
        current["rev"] = json!(3);
        current["kcal"] = json!(150);
        let mut row = serving(100.0, "g");
        row["index"] = json!(0);
        row["foodRev"] = json!(2);
        let edit = |items| meal(&draft(items), std::slice::from_ref(&current), Some(&old));
        assert_eq!(edit(vec![row.clone()]).unwrap()["kcal"], 109.99);
        row["qty"] = json!(50);
        let updated = edit(vec![row.clone()]).unwrap();
        assert_eq!(updated["kcal"], 55.0);
        assert_eq!(updated["items"][0]["note"], "特殊修正");
        assert!(edit(vec![row.clone(), row.clone()]).is_err());
        row["foodId"] = json!("another");
        assert!(edit(vec![row]).is_err());
        assert_eq!(edit(vec![serving(50.0, "g")]).unwrap()["kcal"], 75.0);
    }

    #[test]
    fn ignores_forged_values_and_rejects_stale_or_archived_food() {
        let mut row = serving(100.0, "g");
        row["food"] = json!({"kcal":25});
        row["kcal"] = json!(5);
        assert_eq!(book(sample(), row.clone()).unwrap()["kcal"], 110.0);
        row["foodRev"] = json!(1);
        assert!(book(sample(), row.clone()).is_err());
        row["foodRev"] = json!(2);
        let mut f = sample();
        f["archived"] = json!(true);
        assert!(book(f, row).is_err());
    }

    #[test]
    fn missing_values_are_not_recorded_as_zeros() {
        let mut f = sample();
        f["protein"] = Value::Null;
        assert!(food(&f).is_ok());
        assert!(book(f.clone(), serving(100.0, "g")).is_err());
        let sum = totals(&[f, sample()]);
        assert!(sum["protein"].is_null());
        assert_eq!(sum["fat"], 0.0);
        assert_eq!(sum["kcal"], 220.0);
    }

    #[test]
    fn rounding_happens_once_per_line_before_aggregation() {
        let mut f = sample();
        f["protein"] = json!(2.01);
        let items = vec![serving(50.0, "g"); 3];
        let m = meal(&draft(items), &[f], None).unwrap();
        assert_eq!(m["items"][0]["protein"], 1.01);
        assert_eq!(m["protein"], 3.03);
    }

    #[test]
    fn invalid_records_return_actionable_errors() {
        for (key, val) in [
            ("name", json!("  ")),
            ("source", json!("?")),
            ("basis", json!(0)),
            ("kcal", json!(-1)),
            ("density", json!(0)),
            ("favorite", json!("no")),
        ] {
            let mut f = sample();
            f[key] = val;
            assert!(food(&f).is_err(), "{key}");
        }
        for qty in [0.0, -1.0, 1.234, 100_001.0] {
            assert!(book(sample(), serving(qty, "g")).is_err());
        }
        let mut request = draft(vec![serving(1.0, "g"), serving(1.0, "kg")]);
        assert!(meal(&request, &[sample()], None)
            .unwrap_err()
            .contains("第 2 项"));
        request["items"] = json!([]);
        assert!(meal(&request, &[sample()], None).is_err());
    }

    #[test]
    fn target_ranges_are_checked_independently_from_weekly_budget() {
        let mut t = json!({"date":"2000-05-01","phase":"示例","kcal":2100,
           "protein":100,"fat":50,"carbs":220,"weekly":15000,
           "pMin":95,"pMax":120,"fMin":35,"fMax":60});
        assert_eq!(target(&t).unwrap()["weekly"], 15000.0);
        for (key, invalid) in [("pMin", 101), ("fMax", 49), ("carbs", -1), ("weekly", 0)] {
            let previous = t[key].take();
            t[key] = json!(invalid);
            assert!(target(&t).is_err(), "{key}");
            t[key] = previous;
        }
    }
}
