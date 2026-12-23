use crate::storage::{hash, now, revision, s, touch, Database, Res};
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
pub(crate) fn filepath(v: &Value, k: &str, ext: &[&str]) -> Res<PathBuf> {
    let p = PathBuf::from(s(v, k));
    if !p.is_absolute()
        || !ext
            .iter()
            .any(|x| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(x)))
        || s(v, k).starts_with(r"\\")
        || s(v, k).starts_with("//")
        || s(v, k).chars().skip(2).any(|x| x == ':' || x.is_control())
    {
        return Err("请选择有效的本地文件与正确扩展名".into());
    }
    Ok(p)
}
pub(crate) fn read_text(p: PathBuf) -> Res<String> {
    let meta = fs::metadata(&p)?;
    if !meta.is_file() || meta.len() > 32_000_000 {
        return Err("仅支持不超过 32 MB 的本地数据文件".into());
    }
    Ok(fs::read_to_string(p)?
        .trim_start_matches('\u{feff}')
        .to_owned())
}

/// Resolve explicitly selected local images once per preview/commit. The source
/// fingerprint protects against a file being replaced after review. Re-encoding
/// strips metadata and avoids sending a local path to the ledger or a model.
pub(crate) fn image_from_path(value: &Value) -> Res<(String, String)> {
    use base64::Engine;
    use image::{codecs::jpeg::JpegEncoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader};
    use std::io::{Cursor, Read};
    const MAX: u64 = 30 * 1024 * 1024;
    let path = filepath(value, "imagePath", &["png", "jpg", "jpeg", "webp"])?;
    let f = File::open(&path)?;
    let meta = f.metadata()?;
    if !meta.is_file() || meta.len() > MAX {
        return Err("请选择 30 MiB 以内的图片文件".into());
    }
    let mut bytes = Vec::new();
    f.take(MAX + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX {
        return Err("图片文件过大".into());
    }
    let fingerprint = hash(&bytes);
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    if !matches!(
        reader.format(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
    ) {
        return Err("图片文件须为 JPEG、PNG 或 WebP".into());
    }
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    if w == 0
        || h == 0
        || u64::from(w) * u64::from(h) > 64_000_000
        || decoder.total_bytes() > 256 * 1024 * 1024
    {
        return Err("图片文件像素过大，请先缩小".into());
    }
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    for size in [1920, 1440, 1024] {
        if img.width() > size || img.height() > size {
            img = img.thumbnail(size, size)
        }
        let mut encoded = Vec::new();
        JpegEncoder::new_with_quality(&mut encoded, 86).encode_image(&img.to_rgb8())?;
        if encoded.len() <= 3_000_000 {
            return Ok((
                format!(
                    "data:image/jpeg;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(encoded)
                ),
                fingerprint,
            ));
        }
    }
    Err("图片压缩失败".into())
}
pub(crate) fn snapshot(db: &Database) -> Res<PathBuf> {
    // A separate reader observes the exact committed state while the calling
    // IMMEDIATE transaction excludes writers. Never back up a half-applied batch.
    let c = Connection::open_with_flags(&db.path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let path = db
        .path
        .with_file_name(format!("before-{}.sqlite3", uuid::Uuid::new_v4()));
    backup(&c, &path)?;
    Ok(path)
}
fn backups(db: &Database, c: &Connection) -> Res<Value> {
    let mut paths = std::collections::BTreeSet::new();
    for file in fs::read_dir(db.path.parent().ok_or("目录无效")?)? {
        let entry = file?;
        let name = entry.file_name().to_string_lossy().to_string();
        if (name.starts_with("before-") || name.starts_with("backup-"))
            && name.ends_with(".sqlite3")
        {
            paths.insert(entry.path());
        }
    }
    for path in c
        .prepare("SELECT value FROM meta WHERE key LIKE 'backup:%'")?
        .query_map([], |r| r.get::<_, String>(0))?
    {
        paths.insert(PathBuf::from(path?));
    }
    let mut entries = Vec::new();
    for path in paths {
        if let Ok(m) = fs::metadata(&path) {
            let modified = m
                .modified()?
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            entries.push(json!({"path":path,"bytes":m.len(),"modifiedMs":modified}))
        }
    }
    entries.sort_by_key(|v| std::cmp::Reverse(v["modifiedMs"].as_u64()));
    Ok(json!({"backups":entries}))
}
fn backup(c: &Connection, path: &Path) -> Res<()> {
    File::create_new(path).map_err(|e| format!("无法创建备份，请选用新文件名。{e}"))?;
    c.backup(
        rusqlite::MAIN_DB,
        path,
        None::<fn(rusqlite::backup::Progress)>,
    )?;
    let check = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    verify(&check)
}
fn verify(c: &Connection) -> Res<()> {
    c.execute_batch("PRAGMA trusted_schema=OFF;")?;
    let id: i64 = c.pragma_query_value(None, "application_id", |r| r.get(0))?;
    let version: i64 = c.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let status: String = c.pragma_query_value(None, "integrity_check", |r| r.get(0))?;
    if id != 1112294471 || !matches!(version, 1 | 2) || status != "ok" {
        return Err("该文件不是完整的兼容备份".into());
    }
    let _: String = revision(c)?;
    Ok(())
}
fn audit(c: &Connection, action: &str, actor: &str) -> Res<()> {
    c.execute("INSERT INTO history(record_id,action,actor,at,after_rev,was_delete) VALUES('ledger',?,?,?,0,0)",params![action,actor,now()])?;
    Ok(())
}
fn restore(db: &Database, c: &mut Connection, path: &Path, p: &Value, actor: &str) -> Res<Value> {
    if fs::canonicalize(path)? == fs::canonicalize(&db.path)? {
        return Err("请选择独立备份文件".into());
    }
    let src = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    verify(&src)?;
    let req = s(p, "requestId");
    let digest = crate::storage::request_digest(actor, "restore", p);
    if !req.is_empty() {
        use rusqlite::OptionalExtension;
        if let Some((key, result)) = c
            .query_row(
                "SELECT digest,result FROM receipts WHERE request_id=?",
                [req],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?
        {
            if digest != key {
                return Err("请求编号已被使用".into());
            }
            return Ok(serde_json::from_str(&result)?);
        }
    }
    let base = revision(c)?;
    if base != s(p, "version") {
        return Err("数据已更新，请刷新后重新确认".into());
    }
    let safety = db
        .path
        .with_file_name(format!("before-{}.sqlite3", uuid::Uuid::new_v4()));
    backup(c, &safety)?;
    // Only copy rows into the installed schema. Never install executable schema from another file.
    let uri = tauri::Url::from_file_path(path).map_err(|_| "无效文件路径")?;
    c.execute("ATTACH DATABASE ? AS incoming", [format!("{uri}?mode=ro")])?;
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if revision(&tx)? != base {
        return Err("另一个窗口刚刚更新了数据，请重试".into());
    }
    let incoming: i64 = tx.query_row("PRAGMA incoming.application_id", [], |r| r.get(0))?;
    let incoming_rev: String = tx.query_row(
        "SELECT value FROM incoming.meta WHERE key='version'",
        [],
        |r| r.get(0),
    )?;
    if incoming != 1112294471 || incoming_rev != revision(&src)? {
        return Err("备份已变化，请重新核对".into());
    }
    for table in ["records", "images", "history", "receipts", "imports"] {
        tx.execute_batch(&format!(
            "DELETE FROM main.{table}; INSERT INTO main.{table} SELECT * FROM incoming.{table};"
        ))?;
    }
    crate::management::verify_restored(&tx)?;
    crate::sync::pause_after_restore(&tx)?;
    touch(&tx)?;
    // A restored record can have the very same id and rev as a different
    // pre-restore edit. Keep a device-local boundary for open editors.
    tx.execute(
        "INSERT OR REPLACE INTO meta(key,value) VALUES('lastRestore',?)",
        [revision(&tx)?],
    )?;
    let result = json!({"safety":safety,"version":revision(&tx)?});
    if !req.is_empty() {
        tx.execute(
            "INSERT INTO receipts VALUES(?,?,?,?)",
            params![req, digest, result.to_string(), now()],
        )?;
    }
    audit(&tx, "restore", actor)?;
    tx.commit()?;
    Ok(result)
}
fn export(c: &Connection, path: &Path) -> Res<Value> {
    let mut st = c.prepare("SELECT body FROM records WHERE deleted=0 AND kind NOT IN ('promptState','photo') ORDER BY day,id")?;
    let rows = st
        .query_map([], |r| r.get::<_, String>(0))?
        .map(|r| Ok(serde_json::from_str::<Value>(&r?)?))
        .collect::<Res<Vec<_>>>()?;
    let f = File::create_new(path).map_err(|e| format!("请为导出选择新文件名。{e}"))?;
    if path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("json"))
    {
        serde_json::to_writer_pretty(f, &json!({"version":1,"records":rows}))?;
    } else {
        let mut f = f;
        f.write_all(&[239, 187, 191])?;
        let mut w = csv::Writer::from_writer(f);
        let keys = [
            "date", "kind", "id", "name", "kcal", "protein", "fat", "carbs", "weight", "bodyFat",
            "waist", "steps", "sleep", "note", "time",
        ];
        w.write_record(keys.iter().copied().chain(["details_json"]))?;
        for v in &rows {
            let fields = keys.iter().map(|k| match &v[*k] {
                Value::Null => String::new(),
                Value::String(t) if t.trim_start().starts_with(['=', '+', '-', '@']) => {
                    format!("'{t}")
                }
                Value::String(t) => t.clone(),
                x => x.to_string(),
            });
            w.write_record(fields.chain([v.to_string()]))?;
        }
        w.flush()?;
    }
    Ok(json!({"count":rows.len()}))
}
pub fn file_op(
    db: &Database,
    c: &mut Connection,
    action: &str,
    p: &Value,
    actor: &str,
) -> Res<Value> {
    if action == "backup.list" {
        return backups(db, c);
    }
    if action == "export" {
        let result = export(c, &filepath(p, "path", &["csv", "json"])?)?;
        audit(c, "export", actor)?;
        return Ok(result);
    }
    let path = if action == "backup" && p["path"].is_null() {
        db.path
            .with_file_name(format!("backup-{}.sqlite3", uuid::Uuid::new_v4()))
    } else {
        filepath(p, "path", &["sqlite3", "backup"])?
    };
    if action == "backup" {
        backup(c, &path)?;
        c.execute(
            "INSERT OR REPLACE INTO meta VALUES(?,?)",
            params![
                format!("backup:{}", hash(path.to_string_lossy().as_bytes())),
                path.to_string_lossy()
            ],
        )?;
        let check = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        audit(c, "backup", actor)?;
        Ok(json!({"path":path,"version":revision(&check)?}))
    } else {
        restore(db, c, &path, p, actor)
    }
}
