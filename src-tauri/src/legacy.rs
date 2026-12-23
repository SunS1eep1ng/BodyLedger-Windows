//! Read-only parser for the v1 Markdown tables. The caller owns preview,
//! transactional insertion, idempotency and rollback. Never run legacy scripts.
use crate::nutrition;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

type Checked<T> = Result<T, String>;
const MACROS: [&str; 4] = ["kcal", "protein", "fat", "carbs"];

// Compile stable patterns once, including when importing several years.
macro_rules! re {
    ($pattern:literal) => {{
        static RE: std::sync::LazyLock<Regex> =
            std::sync::LazyLock::new(|| Regex::new($pattern).expect("static pattern"));
        &*RE
    }};
}

struct Row<'a> {
    line: usize,
    raw: &'a str,
    cols: Vec<&'a str>,
}

impl<'a> Row<'a> {
    fn read(i: usize, raw: &'a str) -> Option<Self> {
        let text = raw.trim().trim_start_matches('\u{feff}');
        let inner = text.strip_prefix('|')?;
        Some(Self {
            line: i + 1,
            raw,
            cols: inner
                .strip_suffix('|')
                .unwrap_or(inner)
                .split('|')
                .map(str::trim)
                .collect(),
        })
    }
    fn attach(&self, v: &mut Value) {
        v["legacyLine"] = json!(self.line);
        v["legacyRaw"] = json!(self.raw);
    }
}

fn number(s: &str) -> Option<f64> {
    s.trim()
        .trim_start_matches(['约', '~', '≈'])
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|n| (0.0..=100_000_000.0).contains(n))
}

fn first_number(s: &str) -> Option<f64> {
    re!(r"^\s*[约≈~]?\s*([0-9]+(?:\.[0-9]+)?)")
        .captures(s)
        .and_then(|c| number(&c[1]))
}

fn bounds(s: &str) -> Option<(f64, f64)> {
    let c = re!(r"([0-9]+(?:\.[0-9]+)?)\s*[-–—~至]\s*([0-9]+(?:\.[0-9]+)?)").captures(s)?;
    let (lo, hi) = (number(&c[1])?, number(&c[2])?);
    (lo <= hi).then_some((lo, hi))
}

fn valid_date(s: &str) -> bool {
    crate::validate::date(s).is_ok_and(|d| d.to_string() == s)
}

fn amount(s: &str) -> Option<(f64, &str)> {
    let c = re!(r"(?i)^(?:每(?:份)?\s*|约\s*|≈\s*)?([0-9]+(?:\.[0-9]+)?)\s*(ml|g|粒|个|袋|份)")
        .captures(s)?;
    let n = number(&c[1])?;
    let unit = match c.get(2)?.as_str() {
        "g" | "G" => "g",
        "mL" | "ml" | "ML" | "Ml" => "mL",
        other => other,
    };
    (n > 0.0 && n <= 100_000.0 && (unit != "粒" || n.fract() == 0.0)).then_some((n, unit))
}

fn label(v: &mut Value, r: &[&str]) -> Checked<()> {
    let (count, unit) = if let Some(c) = re!(r"[（(]\s*([0-9]+)\s*粒\s*[）)]").captures(r[3]) {
        (number(&c[1]).ok_or("每份粒数无效")?, "粒")
    } else if let Some(a) = amount(r[3]) {
        a
    } else if matches!(r[3], "每份" | "每粒" | "每个" | "每袋") {
        (1.0, r[3].trim_start_matches('每'))
    } else {
        return Err("无法确认包装标签基准".into());
    };
    v["unit"] = json!(unit);
    v["basis"] = json!(count);
    v["state"] = json!(r[3]);
    v["package"] = json!(r[2]);
    v["note"] = json!(r[11]);
    v["alias"] = json!(r[0].split_once(char::is_whitespace).map(|(_, a)| a.trim()));
    if let Some((brand, name)) = r[1].split_once(' ') {
        v["brand"] = json!(brand);
        v["name"] = json!(name.trim());
    }
    if let Some(m) = re!(r#"别名[“"]([^”"]+)"#).captures(r[11]) {
        v["alias"] = json!(format!(
            "{} {}",
            v["alias"].as_str().unwrap_or_default(),
            &m[1]
        ));
    }
    if r[4].to_ascii_lowercase().ends_with("kj") {
        v["kj"] = json!(first_number(r[4]));
    }
    for (field, cell) in ["kcal", "protein", "fat", "carbs", "fiber", "sodium"]
        .iter()
        .zip(&r[5..11])
    {
        v[*field] = json!(number(cell));
    }
    // Only the explicit nutrition label can populate these fields. Do not
    // treat e.g. lactose, trans fat or a % reference intake as total sugar.
    if let Some(c) = re!(r"(?:^|[\s，。、])糖\s*([0-9.]+)\s*g").captures(r[11]) {
        v["sugar"] = json!(number(&c[1]));
    }
    if let Some(c) = re!(r"饱和脂肪(?:酸)?\s*([0-9.]+)\s*g").captures(r[11]) {
        v["saturated"] = json!(number(&c[1]));
    }
    if let Some(c) = re!(r"(?i)([0-9.]+)\s*g\s*/\s*ml").captures(r[11]) {
        v["density"] = json!(number(&c[1]));
    }
    if unit == "粒" {
        if let Some(c) = re!(r"每粒\s*([0-9.]+)\s*g").captures(r[2]) {
            v["grams"] = json!(number(&c[1]));
        }
        if let Some(c) = re!(r"(?:标示)?肌酸(?:（一水肌酸）)?\s*([0-9.]+)\s*g/份").captures(r[2])
        {
            v["creatine"] = json!(number(&c[1]));
        }
    }
    Ok(())
}

fn food(row: &Row<'_>, code: &str) -> Checked<Value> {
    let r = &row.cols;
    let source = match (code.as_bytes()[0], r.len()) {
        (b'P', 12) => "label",
        (b'E', 7) => "estimate",
        (b'0'..=b'9', 8) => "usda",
        _ => return Err("编号与食物表格列数不符".into()),
    };
    let mut v = json!({"code":code, "name":r[1], "source":source,"unit":"g","basis":100});
    match source {
        "label" => label(&mut v, r)?,
        "usda" => {
            for (field, cell) in ["kcal", "protein", "fat", "totalCarbs", "fiber", "carbs"]
                .iter()
                .zip(&r[2..])
            {
                v[*field] = json!(number(cell));
            }
            v["note"] = json!(format!(
                "USDA SR Legacy · FDC {code} · 旧食物库每 100 g 可食部"
            ));
        }
        _ => {
            v["note"] = json!(r[6]);
            for (field, cell) in MACROS.iter().zip(&r[2..6]) {
                v[*field] =
                    json!(number(cell).or_else(|| bounds(cell).map(|(lo, hi)| (lo + hi) / 2.0)));
            }
            if let Some((lo, hi)) = bounds(r[2]) {
                v["minKcal"] = json!(lo);
                v["maxKcal"] = json!(hi);
                if let Some(c) = re!(r"(?:暂)?按\s*([0-9.]+)\s*kcal").captures(r[6]) {
                    v["kcal"] = json!(number(&c[1]));
                }
            }
        }
    }
    let mut out = nutrition::food(&v)?;
    out["id"] = json!(format!("legacy-{code}"));
    out["kind"] = json!("food");
    out["rev"] = json!(1);
    row.attach(&mut out);
    Ok(out)
}

fn target(row: &Row<'_>, date: &str) -> Checked<Value> {
    let r = &row.cols;
    let (p0, p1) = bounds(r[2]).ok_or("缺少蛋白质范围")?;
    let (f0, f1) = bounds(r[3]).ok_or("缺少脂肪范围")?;
    let mut out = nutrition::target(&json!({
        "date":date, "phase":r[0], "kcal":first_number(r[1]), "protein":first_number(r[2]),
        "fat":first_number(r[3]), "carbs":first_number(r[4]), "pMin":p0,"pMax":p1,
        "fMin":f0, "fMax":f1, "weekly":first_number(r[5]),
    }))?;
    out["kind"] = json!("target");
    out["id"] = json!(format!("legacy-target-{date}"));
    row.attach(&mut out);
    Ok(out)
}

fn item(
    row: &Row<'_>,
    foods: &HashMap<String, Value>,
    warnings: &mut Vec<String>,
) -> Checked<Value> {
    let r = &row.cols;
    let code = r[2].split_whitespace().next().ok_or("食物栏为空")?;
    let (qty, unit) = amount(r[3]).ok_or("请先核对餐食实食量及单位")?;
    let mut line = json!({"qty":qty,"unit":unit,"portion":r[3],"note":r[8]});
    for (field, cell) in MACROS.iter().zip(&r[4..8]) {
        line[*field] = json!(number(cell));
    }
    if MACROS.iter().any(|k| line[*k].is_null()) {
        warnings.push(format!(
            "追踪第 {} 行的餐食有缺失数值，保留原文且不按零处理",
            row.line
        ));
    }
    let mut snapshot = if let Some(f) = foods.get(code) {
        f.clone()
    } else {
        warnings.push(format!(
            "追踪第 {} 行未匹配现有食物，保留当餐份量与数值作为临时快照",
            row.line
        ));
        let mut f = json!({"id":format!("legacy-unlinked-{}",row.line),"rev":1,"kind":"food",
            "source":"estimate","name":r[2],"basis":qty,"unit":unit,"note":"历史记录，未确认食物来源"});
        for field in MACROS {
            f[field] = line[field].clone();
        }
        f
    };
    snapshot.as_object_mut().unwrap().remove("legacyRaw");
    line["foodId"] = snapshot["id"].clone();
    line["foodRev"] = snapshot["rev"].clone();
    line["source"] = snapshot["source"].clone();
    line["food"] = snapshot;
    if let Some(c) = re!(r"([0-9.]+\s*[-–—~至]\s*[0-9.]+)\s*kcal").captures(r[8]) {
        if let Some((lo, hi)) = bounds(&c[1]) {
            line["minKcal"] = json!(lo);
            line["maxKcal"] = json!(hi);
        }
    }
    if let Some(c) = re!(r"肌酸(?:约)?\s*([0-9.]+)\s*g").captures(r[3]) {
        line["creatine"] = json!(number(&c[1]));
    }
    row.attach(&mut line);
    Ok(line)
}
fn daily(row: &Row<'_>, warnings: &mut Vec<String>) -> Checked<(Value, Option<Value>)> {
    let r = &row.cols;
    let date = r[0];
    let mut d = json!({
        "steps":number(r[7]), "sleep":number(r[10]), "note":r[13],
        "complete":match r[12] {"完整"=>Some(true),"部分"=>Some(false),_=>None}
    });
    for (index, key, desc) in [(7, "steps", "步数"), (10, "sleep", "睡眠")] {
        if d[key].is_null() && !matches!(r[index], "" | "—" | "-") {
            warnings.push(format!("追踪第 {} 行{desc}未识别，保留原文", row.line));
        }
    }
    if let Some(c) = re!(r"(?:补觉|午睡|小睡)\s*([0-9.]+)\s*(?:小时|h)").captures(r[13]) {
        d["nap"] = json!(number(&c[1]));
    }
    if let Some((fatigue, hunger)) = r[11].split_once('/') {
        d["fatigue"] = json!(number(fatigue));
        d["hunger"] = json!(number(hunger));
    }
    if matches!(r[8], "无" | "未做" | "未进行" | "未做有氧" | "0") {
        d["cardio"] = json!(false);
    } else if let Some(c) =
        re!(r"^([0-9.]+)\s*(?:分钟|min)?\s*(?:/\s*([0-9.]+)\s*档?)?$").captures(r[8])
    {
        if let Some(n) = number(&c[1]) {
            d["cardio"] = json!(n > 0.0);
            if n > 0. {
                d["cardioName"] = json!("椭圆机");
                d["cardioMinutes"] = json!(n);
                d["resistance"] = json!(c.get(2).and_then(|s| number(s.as_str())));
            }
        }
    }
    if matches!(
        r[9],
        "无力量训练" | "未做力量训练" | "未练" | "未进行力量训练" | "休息"
    ) {
        d["training"] = json!(false);
    } else if re!(r"(?i)([0-9]\s*(?:kg)?\s*[x×*]\s*[0-9])|已训练|已完成").is_match(r[9]) {
        d["training"] = json!(true);
    }
    for (key, index, label) in [("cardio", 8, "有氧"), ("training", 9, "力量训练")] {
        if d[key].is_null() && !matches!(r[index], "" | "—" | "-" | "待确认" | "未记录") {
            warnings.push(format!(
                "追踪第 {} 行{label}状态需手动核实，保留原文",
                row.line
            ));
        }
    }
    let mut d = crate::validate::other(&d, "daily").map_err(|e| e.to_string())?;
    d["date"] = json!(date);
    d["kind"] = json!("daily");
    d["id"] = json!(format!("legacy-daily-{date}"));
    row.attach(&mut d);
    for (key, cell) in MACROS.iter().zip(&r[3..7]) {
        d["legacyTotals"][*key] = json!(number(cell));
    }
    let weight = number(r[1]);
    let waist = number(r[2]);
    for (idx, n, desc) in [(1, weight, "晨重"), (2, waist, "腰围")] {
        if n.is_none() && !matches!(r[idx], "" | "—" | "-") {
            warnings.push(format!("追踪第 {} 行{desc}未识别，保留原文", row.line));
        }
    }
    if weight.is_none() && waist.is_none() {
        return Ok((d, None));
    }
    let corrected = re!(r"折算约?\s*([0-9.]+\s*[-–—~至]\s*[0-9.]+)\s*kg")
        .captures(r[13])
        .and_then(|c| bounds(&c[1]));
    let include = weight.is_some()
        && !r[13].contains("未确认是否空腹")
        && !re!(r"不(?:计入|纳入)(?:晨重|体重)?(?:均值|平均|统计|趋势)").is_match(r[13]);
    let mut measure = crate::validate::other(
        &json!({
            "weight":weight,"waist":waist,"morning":weight.is_some(),"include":include,
            "low":corrected.map(|p|p.0),"high":corrected.map(|p|p.1),"note":r[13],
            "time":re!(r"^([0-2]\d:\d\d)\s").captures(r[13]).and_then(|x|x.get(1)).map(|v|v.as_str()),
        }),
        "measure",
    )
    .map_err(|e| e.to_string())?;
    measure["date"] = json!(date);
    measure["kind"] = json!("measure");
    measure["id"] = json!(format!("legacy-measure-{date}"));
    row.attach(&mut measure);
    Ok((d, Some(measure)))
}

// Compare each historical daily total to the stored *lines*. A mismatch is
// surfaced, never silently "fixed" by recalculating with today's labels.
fn reconcile(
    date: &str,
    meals: &[Value],
    daily: Option<&Value>,
    warnings: &mut Vec<String>,
) -> bool {
    let Some(d) = daily else {
        warnings.push(format!("{date} 有逐餐明细但无每日汇总，完整度待核实"));
        return false;
    };
    let old = &d["legacyTotals"];
    if meals.is_empty() {
        if MACROS.iter().any(|key| !old[*key].is_null()) || d["complete"] == true {
            warnings.push(format!("{date} 缺少逐餐明细，原汇总保留待复核"));
        }
        return false;
    }
    let sum = nutrition::totals(meals);
    let mut matched = true;
    for (key, unit) in MACROS.into_iter().zip(["热量", "蛋白质", "脂肪", "碳水"]) {
        let a = old[key].as_f64();
        let b = sum[key].as_f64();
        let (Some(a), Some(b)) = (a, b) else {
            matched = false;
            warnings.push(format!("{date} 缺少{unit}数据，无法完整核对"));
            continue;
        };
        if (a - b).abs() > 0.000_001 {
            matched = false;
            warnings.push(format!(
                "{date} {unit}原汇总 {}，明细合计 {}，按明细统计",
                old[key], sum[key]
            ));
        }
    }
    matched
}

// Keep unstructured guidance separate from observations. Never infer a meal,
// a fasting measurement, or an exact height from an example or a range.
fn context(log: &str, records: &mut Vec<Value>) -> Checked<()> {
    let Some((_, rest)) = log.split_once("## 目标与基线") else {
        return Ok(());
    };
    let background = rest.split("\n## ").next().unwrap_or_default().trim();
    let mut profile = json!({"name":"我","background":background});
    let mut training = vec![];
    for (i, line) in background.lines().enumerate() {
        let Some(row) = Row::read(i, line) else {
            continue;
        };
        let [key, value] = row.cols.as_slice() else {
            continue;
        };
        match *key {
            "开始前晨重" => {
                profile["baseline"] = json!(value);
                if let Some(c) =
                    re!(r"^(\d{4}-\d\d-\d\d)\s*(?:早上|晨起)?\s*([\d.]+)\s*kg").captures(value)
                {
                    if valid_date(&c[1]) && number(&c[2]).is_some() {
                        let mut r=crate::validate::other(&json!({"weight":number(&c[2]),"morning":true,"include":false,"note":value}),"measure").map_err(|e|e.to_string())?;
                        r["kind"] = json!("measure");
                        r["date"] = json!(&c[1]);
                        r["id"] = json!(format!("legacy-baseline-{}", &c[1]));
                        records.push(r)
                    }
                }
            }
            "基本信息" => {
                if let Some(c) = re!(r"(\d{4})\s*年出生").captures(value) {
                    profile["birthYear"] = json!(number(&c[1]));
                }
                if let Some(c) = re!(r"([男女])性").captures(value) {
                    profile["sex"] = json!(&c[1]);
                }
            }
            "力量训练" | "有氧" | "作息与训练体感" => {
                training.push(format!("{key} · {value}"))
            }
            _ => (),
        }
    }
    if let Some((_, text)) = background.split_once("### 饮食习惯") {
        profile["diet"] = json!(text.trim())
    }
    profile["training"] = json!(training.join("\n"));
    let mut rules = vec![];
    let mut active = false;
    for line in log.lines() {
        if line.starts_with("## ") {
            active = line.contains("营养方案")
                || line.contains("日常记录")
                || line.contains("周度判断")
                || line.contains("椭圆机参考")
        }
        if line.starts_with("### 第") {
            active = false
        }
        if active && !line.trim_start().starts_with('|') {
            rules.push(line)
        }
    }
    profile["rules"] = json!(rules.join("\n"));
    let mut r = crate::validate::other(&profile, "profile").map_err(|e| e.to_string())?;
    r["kind"] = json!("profile");
    r["id"] = json!("legacy-profile");
    records.push(r);
    Ok(())
}

pub fn parse(log: &str, library: &str) -> Checked<Value> {
    let mut warnings = Vec::new();
    let mut foods = HashMap::<String, Value>::new();
    let mut records = Vec::new();
    let mut incomplete = 0;
    for (i, line) in library.lines().enumerate() {
        let Some(row) = Row::read(i, line) else {
            continue;
        };
        let code = row.cols[0].split_whitespace().next().unwrap_or_default();
        if !re!(r"^(?:[PE][0-9]+|[0-9]{6})$").is_match(code) {
            if re!(r"^[0-9]|^[PE][0-9]").is_match(code) {
                return Err(format!("食物库第 {} 行编号无法识别", row.line));
            }
            continue;
        }
        let v = food(&row, code).map_err(|e| format!("食物库第 {} 行：{e}", row.line))?;
        if MACROS.iter().any(|key| v[*key].is_null()) {
            incomplete += 1;
            warnings.push(format!(
                "食物库第 {} 行 {code} 营养值不完整，保留条目，补齐后可完整试算",
                row.line
            ));
        }
        if foods.insert(code.to_owned(), v.clone()).is_some() {
            return Err(format!("食物库第 {} 行编号重复：{code}", row.line));
        }
        records.push(v);
    }
    if foods.is_empty() {
        return Err("未识别到食物，请选择原食物库 Markdown 文件".into());
    }

    let mut dates = BTreeMap::<&str, Value>::new();
    let mut grouped = BTreeMap::<&str, Vec<Value>>::new();
    let mut plan_dates = HashSet::new();
    let mut plan_date = None;
    let (mut lines, mut meal_count) = (0, 0);
    for (i, line) in log.lines().enumerate() {
        if line.trim_start().starts_with("## ") {
            plan_date = re!(r"([0-9]{4}-[0-9]{2}-[0-9]{2})\s*起")
                .captures(line)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str())
                .filter(|d| valid_date(d));
        }
        let Some(row) = Row::read(i, line) else {
            continue;
        };
        let r = &row.cols;
        let date = r[0];
        if r.len() == 6 && r[1].contains("kcal") && first_number(r[1]).is_some() {
            if let Some(start) = plan_date {
                if !plan_dates.insert(start) {
                    return Err(format!("{start} 营养目标重复，请核对原表"));
                }
                records
                    .push(target(&row, start).map_err(|e| format!("追踪第 {} 行：{e}", row.line))?);
            } else {
                warnings.push(format!(
                    "追踪第 {} 行目标无明确生效日期，未自动导入",
                    row.line
                ));
            }
            continue;
        }
        if !re!(r"^[0-9]").is_match(date) {
            continue;
        }
        if !valid_date(date) {
            return Err(format!("追踪第 {} 行日期无效", row.line));
        }
        match r.len() {
            9 => {
                if r[1].is_empty() {
                    return Err(format!("追踪第 {} 行缺少餐次", row.line));
                }
                let v = item(&row, &foods, &mut warnings)
                    .map_err(|e| format!("追踪第 {} 行：{e}", row.line))?;
                let meals = grouped.entry(date).or_default();
                let pos = meals
                    .iter()
                    .position(|meal| meal["name"] == r[1])
                    .unwrap_or_else(|| {
                        let n = meals.len();
                        meals.push(json!({"id":format!("legacy-meal-{date}-{n}"),"kind":"meal",
                        "date":date,"name":r[1],"items":[]}));
                        n
                    });
                meals[pos]["items"].as_array_mut().unwrap().push(v);
                lines += 1;
            }
            14 => {
                let (d, m) = daily(&row, &mut warnings)
                    .map_err(|e| format!("追踪第 {} 行：{e}", row.line))?;
                if dates.insert(date, d).is_some() {
                    return Err(format!("{date} 每日汇总重复，请核对原表"));
                }
                if let Some(measure) = m {
                    records.push(measure);
                }
                grouped.entry(date).or_default();
            }
            n => {
                return Err(format!(
                    "追踪第 {} 行共有 {n} 列，预期逐餐明细 9 列或每日汇总 14 列",
                    row.line
                ))
            }
        }
    }
    if grouped.is_empty() {
        return Err("未识别到饮食或身体记录，请选择原追踪 Markdown 文件".into());
    }
    context(log, &mut records)?;
    let measures = records.iter().filter(|v| v["kind"] == "measure").count();
    if let Some((_, section)) = log.split_once("## 均衡型营养方案") {
        let rules = section
            .split("\n## ")
            .next()
            .unwrap_or_default()
            .lines()
            .skip(1)
            .filter(|l| !l.trim_start().starts_with('|'))
            .collect::<Vec<_>>()
            .join("\n");
        for r in records
            .iter_mut()
            .filter(|r| r["kind"] == "target" && r["phase"] == "均衡型")
        {
            if rules.contains("每周可安排一次弹性聚餐") {
                r["flexMeals"] = json!(1)
            }
            r["rules"] = json!(rules.trim());
        }
    }
    let days = grouped.len();
    let mut matched = 0;
    for (date, mut meals) in grouped {
        for m in &mut meals {
            let totals = nutrition::totals(m["items"].as_array().unwrap());
            for k in MACROS {
                m[k] = totals[k].clone();
            }
        }
        if reconcile(date, &meals, dates.get(date), &mut warnings) {
            matched += 1;
        }
        meal_count += meals.len();
        records.extend(meals);
    }
    records.extend(dates.into_values());
    Ok(
        json!({"records":records,"report":{"foods":foods.len(),"incompleteFoods":incomplete,
        "meals":meal_count,"items":lines,"days":days,"matchedDays":matched,"targets":plan_dates.len(),
        "measures":measures,"profiles":records.iter().filter(|v|v["kind"]=="profile").count(),"warnings":warnings}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_FOODS:&str = "\
| P090 测试饮品 | 范例牌 饮料 | 1 L | 每 100 mL | 418.4 kJ | 100 | 3 | 2 | 10 | 1 | 3 | 约 1.05 g/mL，乳糖 3 g，饱和脂肪 0.5 g |
| P091 测试软糖 | 范例糖 | 每粒 4 g，每份 2 粒，标示肌酸（一水肌酸）1.0 g/份 | 每份 8 g（2 粒）| 25 kJ | 5.98 | 0 | 0 | 1.5 |  | 0 | 糖 0 g |
| 123456 | 样本麦片 | 200 | 12 | 2 | 31 | 2 | 29 |
| E070 | 样本小食 | 100–140 | 1–2 | 2–4 | 10–22 | 暂按 114 kcal 记账 |
| E071 | 待核实 | — | — | — | 约 15 | 部分数据 |";
    const SAMPLE_LOG:&str = "\
## 示例方案（2020-02-01 起）
| 示例 | 2200 kcal | 140 g（130–160 g） | 60 g（55–70 g） | 220 g | 15400 kcal |
| 2020-02-04 | 第一餐 | P090 饮料 | 105 g，约 100 mL | 102 | 3 | 2 | 10 | 按当时版本 |
| 2020-02-04 | 第一餐 | E070 小食 | 30 g | 34.2 | 0.45 | 0.9 | 4.8 | 估计 30–42 kcal |
| 2020-02-04 | 第二餐 | P091 软糖 | 2 粒，肌酸约 1 g | 5.98 | 0 | 0 | 1.5 | 已确认 |
| 2020-02-04 | 81.3 |  | 约142.18 | 3.45 | 2.90 | 16.30 | 0 |  | 未做力量训练 | 6 | 3/1 | 完整 | 折算约 80.1–80.2 kg，不计入晨重均值。午睡 1.5 h |";

    #[test]
    fn preview_records_snapshots_and_absence() {
        let p = parse(SAMPLE_LOG, SAMPLE_FOODS).unwrap();
        let records = p["records"].as_array().unwrap();
        let get = |id: &str| records.iter().find(|v| v["id"] == id).unwrap();
        let report = &p["report"];
        assert_eq!(report["foods"], 5);
        assert_eq!(report["incompleteFoods"], 1);
        assert_eq!(report["matchedDays"], 1);
        assert_eq!(report["items"], 3);
        assert_eq!(report["meals"], 2);
        assert_eq!(report["targets"], 1);
        assert_eq!(report["warnings"].as_array().unwrap().len(), 1);
        let drink = get("legacy-P090");
        assert_eq!(drink["density"], 1.05);
        assert!(drink["sugar"].is_null());
        assert_eq!(drink["saturated"], 0.5);
        assert_eq!(get("legacy-P091")["grams"], 4.0);
        assert_eq!(get("legacy-P091")["creatine"], 1.0);
        assert_eq!(get("legacy-123456")["carbs"], 29.0);
        assert_eq!(get("legacy-E070")["kcal"], 114.0);
        assert!(get("legacy-E071")["protein"].is_null());
        let meal = get("legacy-meal-2020-02-04-0");
        assert_eq!(meal["items"][0]["food"]["kcal"], 100.0);
        assert_eq!(meal["items"][0]["kcal"], 102.0);
        assert_eq!(meal["items"][1]["maxKcal"], 42.0);
        assert_eq!(meal["kcal"], 136.2);
        let day = get("legacy-daily-2020-02-04");
        assert_eq!(day["steps"], 0.0);
        assert_eq!(day["training"], false);
        assert!(day["cardio"].is_null());
        assert_eq!(day["nap"], 1.5);
        assert_eq!(day["sleep"], 6.0);
        let m = get("legacy-measure-2020-02-04");
        assert_eq!(m["include"], false);
        assert_eq!(m["low"], 80.1);
        assert_eq!(m["weight"], 81.3);
        assert_eq!(parse(SAMPLE_LOG, SAMPLE_FOODS).unwrap(), p);
    }

    #[test]
    fn daily_discrepancy_is_visible() {
        let r = parse(&SAMPLE_LOG.replace("142.18", "145.01"), SAMPLE_FOODS).unwrap();
        assert_eq!(r["report"]["matchedDays"], 0);
        assert!(r["report"]["warnings"].to_string().contains("145.01"));
    }

    #[test]
    fn invalid_date_or_ambiguous_table_is_rejected() {
        assert!(parse(&SAMPLE_LOG.replace("02-04", "02-30"), SAMPLE_FOODS).is_err());
        assert!(parse(SAMPLE_LOG, &SAMPLE_FOODS.replace("E071", "E070")).is_err());
        assert!(parse(&SAMPLE_LOG.replace("第一餐 |", "第一 | 餐 |"), SAMPLE_FOODS).is_err());
        assert!(parse(SAMPLE_FOODS, SAMPLE_LOG).is_err());
    }

    #[test]
    fn all_public_entries_are_usable() {
        let seeds: Vec<Value> = serde_json::from_str(include_str!("../data/foods.json")).unwrap();
        assert!(seeds.len() >= 200);
        let mut ids = HashSet::new();
        for v in seeds {
            assert!(ids.insert(v["id"].as_str().unwrap().to_owned()));
            let f = nutrition::food(&v).unwrap();
            for k in MACROS {
                assert_eq!(v[k], f[k]);
            }
        }
    }
}
