use crate::error::StoreError;
use rusqlite::Connection;

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS profiles (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    folder TEXT,
    notes TEXT NOT NULL,
    engine TEXT NOT NULL,
    proxy_protocol TEXT NOT NULL,
    proxy_json TEXT NOT NULL,
    target_browser TEXT NOT NULL,
    target_os TEXT NOT NULL,
    fingerprint_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    last_launched_at INTEGER
);

CREATE TABLE IF NOT EXISTS profile_tags (
    profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    tag TEXT NOT NULL,
    PRIMARY KEY (profile_id, tag)
);

CREATE TABLE IF NOT EXISTS proxy_presets (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    proxy_json TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_profiles_folder ON profiles(folder);
CREATE INDEX IF NOT EXISTS idx_profiles_browser_os ON profiles(target_browser, target_os);
CREATE INDEX IF NOT EXISTS idx_profiles_proxy_protocol ON profiles(proxy_protocol);
CREATE INDEX IF NOT EXISTS idx_profiles_updated_at ON profiles(updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_profiles_recent ON profiles(COALESCE(last_launched_at, updated_at) DESC, updated_at DESC, name ASC);
CREATE INDEX IF NOT EXISTS idx_profile_tags_tag ON profile_tags(tag);
"#;

pub fn init_connection(conn: &Connection) -> Result<(), StoreError> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;
         PRAGMA cache_size = -16384;
         PRAGMA mmap_size = 67108864;",
    )?;
    conn.execute_batch(SCHEMA_SQL)?;
    Ok(())
}
