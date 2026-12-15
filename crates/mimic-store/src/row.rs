use crate::error::StoreError;
use crate::fast_json::{parse_fingerprint_fast, parse_proxy_fast, parse_tags_fast};
use crate::query::{BuiltQuery, str_to_browser, str_to_engine, str_to_os, str_to_proxy_protocol};
use mimic_core::{
    EnginePreference, Profile, ProfileId, ProxyConfig, ProxyPreset, ProxyProtocol, TargetBrowser,
    TargetOs,
};
use rusqlite::{Connection, Row, Transaction, params, params_from_iter};

const PARALLEL_DECODE_THRESHOLD: usize = 256;

struct PendingRow {
    id: String,
    name: String,
    folder: Option<String>,
    notes: String,
    engine: EnginePreference,
    protocol: ProxyProtocol,
    browser: TargetBrowser,
    os: TargetOs,
    proxy_json: String,
    fingerprint_json: String,
    tags_json: String,
    created_at: i64,
    updated_at: i64,
    last_launched_at: Option<i64>,
}

impl PendingRow {
    fn from_row(row: &Row<'_>) -> Result<Self, StoreError> {
        let engine_raw = col_str(row, 4)?;
        let protocol_raw = col_str(row, 5)?;
        let browser_raw = col_str(row, 7)?;
        let os_raw = col_str(row, 8)?;

        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            folder: row.get(2)?,
            notes: row.get(3)?,
            engine: str_to_engine(engine_raw)
                .ok_or_else(|| StoreError::InvalidData(format!("unknown engine: {engine_raw}")))?,
            protocol: str_to_proxy_protocol(protocol_raw).ok_or_else(|| {
                StoreError::InvalidData(format!("unknown proxy protocol: {protocol_raw}"))
            })?,
            browser: str_to_browser(browser_raw).ok_or_else(|| {
                StoreError::InvalidData(format!("unknown target browser: {browser_raw}"))
            })?,
            os: str_to_os(os_raw)
                .ok_or_else(|| StoreError::InvalidData(format!("unknown target os: {os_raw}")))?,
            proxy_json: row.get(6)?,
            fingerprint_json: row.get(9)?,
            created_at: row.get(10)?,
            updated_at: row.get(11)?,
            last_launched_at: row.get(12)?,
            tags_json: row.get(13)?,
        })
    }

    fn into_profile(self) -> Result<Profile, StoreError> {
        let mut proxy = match parse_proxy_fast(&self.proxy_json) {
            Some(parsed) => parsed,
            None => serde_json::from_str(&self.proxy_json)?,
        };
        proxy.protocol = self.protocol;

        let mut fingerprint = match parse_fingerprint_fast(&self.fingerprint_json) {
            Some(parsed) => parsed,
            None => serde_json::from_str(&self.fingerprint_json)?,
        };
        fingerprint.target_browser = self.browser;
        fingerprint.target_os = self.os;

        let tags = match parse_tags_fast(&self.tags_json) {
            Some(parsed) => parsed,
            None => serde_json::from_str(&self.tags_json)?,
        };

        Ok(Profile {
            id: ProfileId(self.id),
            name: self.name,
            folder: self.folder,
            tags,
            notes: self.notes,
            engine: self.engine,
            proxy,
            fingerprint,
            created_at: self.created_at,
            updated_at: self.updated_at,
            last_launched_at: self.last_launched_at,
        })
    }
}

pub fn row_to_profile(row: &Row<'_>) -> Result<Profile, StoreError> {
    PendingRow::from_row(row)?.into_profile()
}

pub fn insert_tags(
    tx: &Transaction<'_>,
    profile_id: &str,
    tags: &[String],
) -> Result<(), StoreError> {
    if tags.is_empty() {
        return Ok(());
    }
    let mut stmt = tx.prepare("INSERT INTO profile_tags (profile_id, tag) VALUES (?1, ?2)")?;
    for tag in tags {
        stmt.execute(params![profile_id, tag])?;
    }
    Ok(())
}

pub fn query_profiles_with_tags(
    conn: &Connection,
    built: &BuiltQuery,
) -> Result<Vec<Profile>, StoreError> {
    let mut stmt = conn.prepare(&built.sql)?;
    let mut rows = stmt.query(params_from_iter(built.params.iter()))?;
    let mut pending = Vec::new();
    while let Some(row) = rows.next()? {
        pending.push(PendingRow::from_row(row)?);
    }
    if pending.is_empty() {
        return Ok(Vec::new());
    }

    let workers = std::thread::available_parallelism()
        .map(|n| n.get().min(8))
        .unwrap_or(1);
    if pending.len() < PARALLEL_DECODE_THRESHOLD || workers <= 1 {
        return pending.into_iter().map(PendingRow::into_profile).collect();
    }

    decode_parallel(pending, workers)
}

fn decode_parallel(mut pending: Vec<PendingRow>, workers: usize) -> Result<Vec<Profile>, StoreError> {
    let total = pending.len();
    let chunk_size = total.div_ceil(workers);
    let mut chunks: Vec<Vec<PendingRow>> = Vec::with_capacity(workers);
    while !pending.is_empty() {
        let split_at = pending.len().saturating_sub(chunk_size);
        chunks.push(pending.split_off(split_at));
    }
    chunks.reverse();

    std::thread::scope(|scope| {
        let handles: Vec<_> = chunks
            .into_iter()
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .into_iter()
                        .map(PendingRow::into_profile)
                        .collect::<Result<Vec<_>, _>>()
                })
            })
            .collect();

        let mut out = Vec::with_capacity(total);
        for handle in handles {
            let part = handle
                .join()
                .map_err(|_| StoreError::InvalidData("decode thread panicked".to_string()))??;
            out.extend(part);
        }
        Ok(out)
    })
}

pub fn read_proxy_presets(conn: &Connection) -> Result<Vec<ProxyPreset>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT id, name, proxy_json, created_at \
         FROM proxy_presets \
         ORDER BY created_at DESC, name COLLATE NOCASE ASC",
    )?;
    let mut rows = stmt.query([])?;
    let mut presets = Vec::new();
    while let Some(row) = rows.next()? {
        let config: ProxyConfig = serde_json::from_str(col_str(row, 2)?)?;
        presets.push(ProxyPreset {
            id: row.get(0)?,
            name: row.get(1)?,
            config,
            created_at: row.get(3)?,
        });
    }
    Ok(presets)
}

fn col_str<'a>(row: &'a Row<'_>, idx: usize) -> Result<&'a str, rusqlite::Error> {
    row.get_ref(idx)?.as_str().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(idx, rusqlite::types::Type::Text, Box::new(e))
    })
}
