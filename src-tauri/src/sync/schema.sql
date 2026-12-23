-- A paired ledger may no longer be opened by 0.4.x, which lacks an outbox.
PRAGMA user_version=2;
CREATE TABLE IF NOT EXISTS sync_dirty(id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS sync_outbox(seq INTEGER PRIMARY KEY, body TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sync_heads(id TEXT PRIMARY KEY, token TEXT NOT NULL, local_seq INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS sync_conflicts(id TEXT PRIMARY KEY, other TEXT NOT NULL, token TEXT NOT NULL, reason TEXT NOT NULL, body TEXT NOT NULL);
CREATE TRIGGER IF NOT EXISTS sync_insert AFTER INSERT ON records
WHEN NEW.kind IN ('meal','food','profile','target','measure','daily','reminder') AND EXISTS (SELECT 1 FROM meta WHERE key='sync')
BEGIN INSERT INTO sync_dirty VALUES(NEW.id) ON CONFLICT DO NOTHING; END;
CREATE TRIGGER IF NOT EXISTS sync_update AFTER UPDATE ON records
WHEN NEW.kind IN ('meal','food','profile','target','measure','daily','reminder') AND EXISTS (SELECT 1 FROM meta WHERE key='sync')
BEGIN INSERT INTO sync_dirty VALUES(NEW.id) ON CONFLICT DO NOTHING; END;
