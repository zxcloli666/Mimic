use crate::error::StoreError;
use crate::migrations::init_connection;
use crate::query::{
    PROFILE_COLUMNS, build_count_query, build_list_query, engine_to_str, filter_profiles_unicode,
    needs_unicode_query_filter,
};
use crate::row::{insert_tags, query_profiles_with_tags, read_proxy_presets, row_to_profile};
use mimic_core::{
    Profile, ProfileFilter, ProfileId, ProfilePaths, ProxyPreset, normalize_profile,
    validate_profile, validate_proxy_config,
};
use rusqlite::{Connection, params, params_from_iter};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

pub struct ProfileStore {
    conn: Mutex<Connection>,
}

impl ProfileStore {
    pub fn open(db_path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = db_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        init_connection(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        init_connection(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn create_profile(&self, profile: &Profile) -> Result<(), StoreError> {
        let mut normalized = profile.clone();
        normalize_profile(&mut normalized);
        validate_profile(&normalized)?;

        let proxy_json = serde_json::to_string(&normalized.proxy)?;
        let fingerprint_json = serde_json::to_string(&normalized.fingerprint)?;

        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO profiles (
                id, name, folder, notes, engine, proxy_protocol, proxy_json,
                target_browser, target_os, fingerprint_json, created_at, updated_at, last_launched_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                normalized.id.as_str(),
                normalized.name,
                normalized.folder,
                normalized.notes,
                engine_to_str(normalized.engine),
                normalized.proxy.protocol.as_str(),
                proxy_json,
                normalized.fingerprint.target_browser.as_str(),
                normalized.fingerprint.target_os.as_str(),
                fingerprint_json,
                normalized.created_at,
                normalized.updated_at,
                normalized.last_launched_at,
            ],
        )?;
        insert_tags(&tx, normalized.id.as_str(), &normalized.tags)?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_profile(&self, profile: &Profile) -> Result<(), StoreError> {
        let mut normalized = profile.clone();
        normalize_profile(&mut normalized);
        validate_profile(&normalized)?;

        let proxy_json = serde_json::to_string(&normalized.proxy)?;
        let fingerprint_json = serde_json::to_string(&normalized.fingerprint)?;

        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE profiles
             SET name = ?1, folder = ?2, notes = ?3, engine = ?4, proxy_protocol = ?5,
                 proxy_json = ?6, target_browser = ?7, target_os = ?8, fingerprint_json = ?9,
                 updated_at = ?10, last_launched_at = ?11
             WHERE id = ?12",
            params![
                normalized.name,
                normalized.folder,
                normalized.notes,
                engine_to_str(normalized.engine),
                normalized.proxy.protocol.as_str(),
                proxy_json,
                normalized.fingerprint.target_browser.as_str(),
                normalized.fingerprint.target_os.as_str(),
                fingerprint_json,
                normalized.updated_at,
                normalized.last_launched_at,
                normalized.id.as_str(),
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(normalized.id.as_str().to_string()));
        }
        tx.execute(
            "DELETE FROM profile_tags WHERE profile_id = ?1",
            [normalized.id.as_str()],
        )?;
        insert_tags(&tx, normalized.id.as_str(), &normalized.tags)?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_profile(&self, id: &ProfileId) -> Result<bool, StoreError> {
        let conn = self.lock_conn()?;
        let changed = conn.execute("DELETE FROM profiles WHERE id = ?1", [id.as_str()])?;
        Ok(changed > 0)
    }

    pub fn delete_profile_with_data(
        &self,
        id: &ProfileId,
        paths: &ProfilePaths,
    ) -> Result<bool, StoreError> {
        let deleted = self.delete_profile(id)?;
        if deleted {
            paths.remove_all()?;
        }
        Ok(deleted)
    }

    pub fn get_profile(&self, id: &ProfileId) -> Result<Option<Profile>, StoreError> {
        let conn = self.lock_conn()?;
        let sql = format!("SELECT {PROFILE_COLUMNS} FROM profiles p WHERE p.id = ?1");
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query([id.as_str()])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        Ok(Some(row_to_profile(row)?))
    }

    pub fn list_profiles(&self, filter: &ProfileFilter) -> Result<Vec<Profile>, StoreError> {
        let unicode_mode = needs_unicode_query_filter(filter);
        let built = build_list_query(filter, !unicode_mode);
        let conn = self.lock_conn()?;
        let profiles = query_profiles_with_tags(&conn, &built)?;
        if unicode_mode {
            return Ok(filter_profiles_unicode(profiles, filter, true));
        }
        Ok(profiles)
    }

    pub fn count_profiles(&self, filter: &ProfileFilter) -> Result<usize, StoreError> {
        if needs_unicode_query_filter(filter) {
            let built = build_list_query(filter, false);
            let conn = self.lock_conn()?;
            let profiles = query_profiles_with_tags(&conn, &built)?;
            return Ok(filter_profiles_unicode(profiles, filter, false).len());
        }
        let built = build_count_query(filter);
        let conn = self.lock_conn()?;
        let count: i64 =
            conn.query_row(&built.sql, params_from_iter(built.params.iter()), |row| {
                row.get(0)
            })?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    pub fn total_profiles_count(&self) -> Result<usize, StoreError> {
        let conn = self.lock_conn()?;
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM profiles", [], |row| row.get(0))?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    pub fn list_folders(&self) -> Result<Vec<String>, StoreError> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT DISTINCT folder FROM profiles \
             WHERE folder IS NOT NULL AND folder != '' \
             ORDER BY folder COLLATE NOCASE ASC",
        )?;
        let folders = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(folders)
    }

    pub fn list_tags(&self) -> Result<Vec<String>, StoreError> {
        let conn = self.lock_conn()?;
        let mut stmt = conn.prepare(
            "SELECT DISTINCT tag FROM profile_tags ORDER BY tag COLLATE NOCASE ASC",
        )?;
        let tags = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(tags)
    }

    pub fn mark_launched(&self, id: &ProfileId, ts: i64) -> Result<(), StoreError> {
        let conn = self.lock_conn()?;
        let changed = conn.execute(
            "UPDATE profiles SET last_launched_at = ?1 WHERE id = ?2",
            params![ts, id.as_str()],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(id.as_str().to_string()));
        }
        Ok(())
    }

    pub fn save_proxy_preset(&self, preset: &ProxyPreset) -> Result<(), StoreError> {
        let id = preset.id.trim();
        let name = preset.name.trim();
        if id.is_empty() {
            return Err(StoreError::InvalidData(
                "proxy preset id cannot be empty".to_string(),
            ));
        }
        if name.is_empty() {
            return Err(StoreError::InvalidData(
                "proxy preset name cannot be empty".to_string(),
            ));
        }
        let mut config = preset.config.clone();
        config.host = config.host.trim().to_string();
        validate_proxy_config(&config)?;

        let proxy_json = serde_json::to_string(&config)?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO proxy_presets (id, name, proxy_json, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, proxy_json = excluded.proxy_json",
            params![id, name, proxy_json, preset.created_at],
        )?;
        Ok(())
    }

    pub fn list_proxy_presets(&self) -> Result<Vec<ProxyPreset>, StoreError> {
        let conn = self.lock_conn()?;
        read_proxy_presets(&conn)
    }

    pub fn delete_proxy_preset(&self, id: &str) -> Result<bool, StoreError> {
        let conn = self.lock_conn()?;
        let changed = conn.execute("DELETE FROM proxy_presets WHERE id = ?1", [id])?;
        Ok(changed > 0)
    }

    fn lock_conn(&self) -> Result<MutexGuard<'_, Connection>, StoreError> {
        self.conn
            .lock()
            .map_err(|_| StoreError::InvalidData("store mutex poisoned".to_string()))
    }
}
