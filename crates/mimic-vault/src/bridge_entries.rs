use crate::bridge_handlers::{ErrorResponse, json_response, read_json_body};
use crate::{VaultEntry, VaultError, VaultManager};
use bytes::Bytes;
use chrono::Utc;
use http::{Request, Response, StatusCode};
use http_body_util::Full;
use hyper::body::Incoming;
use serde::{Deserialize, Serialize};
use url::form_urlencoded;

#[derive(Serialize)]
struct EntriesResponse {
    exists: bool,
    unlocked: bool,
    entries: Vec<EntryDto>,
}

#[derive(Serialize)]
struct EntryDto {
    id: String,
    title: String,
    username: String,
    password: String,
    url: String,
    profile_id: Option<String>,
}

#[derive(Deserialize)]
struct SaveRequest {
    #[serde(default)]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    profile_id: Option<String>,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Serialize)]
struct SaveResponse {
    ok: bool,
    id: String,
    updated: bool,
}

pub(crate) fn handle_match(vault: &VaultManager, query: &str) -> Response<Full<Bytes>> {
    let mut target_url = String::new();
    let mut profile_id: Option<String> = None;
    for (k, v) in form_urlencoded::parse(query.as_bytes()) {
        if k == "url" {
            target_url = v.into_owned();
        } else if k == "profile_id" && !v.trim().is_empty() {
            profile_id = Some(v.into_owned());
        }
    }

    let exists = vault.status().exists;
    match vault.match_url(&target_url, profile_id.as_deref()) {
        Ok(entries) => entries_ok(exists, entries),
        Err(VaultError::Locked) => entries_locked(exists),
        Err(_) => vault_err("vault_error"),
    }
}

pub(crate) fn handle_entries(vault: &VaultManager, query: &str) -> Response<Full<Bytes>> {
    let mut search: Option<String> = None;
    let mut profile_id: Option<String> = None;
    for (k, v) in form_urlencoded::parse(query.as_bytes()) {
        if k == "query" && !v.trim().is_empty() {
            search = Some(v.into_owned());
        } else if k == "profile_id" && !v.trim().is_empty() {
            profile_id = Some(v.into_owned());
        }
    }

    let exists = vault.status().exists;
    match vault.search_entries(search.as_deref(), profile_id.as_deref()) {
        Ok(entries) => entries_ok(exists, entries),
        Err(VaultError::Locked) => entries_locked(exists),
        Err(_) => vault_err("vault_error"),
    }
}

pub(crate) async fn handle_save(
    req: Request<Incoming>,
    vault: &VaultManager,
) -> Response<Full<Bytes>> {
    let payload: SaveRequest = match read_json_body(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };

    let effective_profile = match payload.scope.as_deref().map(str::trim) {
        Some("global" | "all") => None,
        _ => payload.profile_id.filter(|s| !s.trim().is_empty()),
    };

    let entry = VaultEntry {
        id: payload.id,
        title: payload.title,
        url: payload.url,
        username: payload.username,
        password: payload.password,
        notes: String::new(),
        profile_id: effective_profile,
        updated_at: Utc::now(),
    };

    match vault.upsert_entry(entry) {
        Ok((saved, updated)) => json_response(
            StatusCode::OK,
            &SaveResponse {
                ok: true,
                id: saved.id,
                updated,
            },
        ),
        Err(VaultError::Locked) => json_response(
            StatusCode::LOCKED,
            &ErrorResponse {
                ok: false,
                error: "vault_locked",
            },
        ),
        Err(_) => vault_err("save_failed"),
    }
}

fn entries_ok(exists: bool, entries: Vec<VaultEntry>) -> Response<Full<Bytes>> {
    let dtos = entries
        .into_iter()
        .map(|e| EntryDto {
            id: e.id,
            title: e.title,
            username: e.username,
            password: e.password,
            url: e.url,
            profile_id: e.profile_id,
        })
        .collect();
    json_response(
        StatusCode::OK,
        &EntriesResponse {
            exists,
            unlocked: true,
            entries: dtos,
        },
    )
}

fn entries_locked(exists: bool) -> Response<Full<Bytes>> {
    json_response(
        StatusCode::OK,
        &EntriesResponse {
            exists,
            unlocked: false,
            entries: Vec::new(),
        },
    )
}

fn vault_err(code: &'static str) -> Response<Full<Bytes>> {
    json_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        &ErrorResponse {
            ok: false,
            error: code,
        },
    )
}
