CREATE TABLE IF NOT EXISTS records (
    id TEXT PRIMARY KEY, kind TEXT NOT NULL, day TEXT NOT NULL,
    rev INTEGER NOT NULL, body TEXT NOT NULL CHECK(json_valid(body)),
    updated TEXT NOT NULL, deleted INTEGER NOT NULL DEFAULT 0, batch TEXT
);
CREATE INDEX IF NOT EXISTS kind_day ON records(kind,day,deleted);
CREATE UNIQUE INDEX IF NOT EXISTS singletons ON records(kind,day) WHERE kind IN ('daily','profile','target') AND deleted=0;
CREATE TABLE IF NOT EXISTS history(seq INTEGER PRIMARY KEY, record_id TEXT NOT NULL, action TEXT, actor TEXT, at TEXT, prior TEXT, after_rev INTEGER, was_delete INTEGER);
CREATE TABLE IF NOT EXISTS receipts(request_id TEXT PRIMARY KEY, digest TEXT, result TEXT, at TEXT);
CREATE TABLE IF NOT EXISTS images(id TEXT PRIMARY KEY,data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS imports(id TEXT PRIMARY KEY, at TEXT, report TEXT);
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY,value TEXT);
INSERT OR IGNORE INTO meta VALUES('version','new');
PRAGMA application_id=1112294471;
PRAGMA user_version=1;
