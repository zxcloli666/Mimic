use crate::generator::generate_password;
use crate::{VaultEntry, VaultError, VaultManager};
use bytes::Bytes;
use chrono::Utc;
use http::header::{CONTENT_TYPE, HeaderName};
use http::{Method, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use serde::{Deserialize, Serialize};
use url::form_urlencoded;

pub const VAULT_TOKEN_HEADER: &str = "x-mimic-vault-token";
const MAX_BODY_BYTES: usize = 64 * 1024;

#[derive(Serialize)]
struct StatusResponse {
    unlocked: bool,
    entry_count: usize,
}

#[derive(Serialize)]
struct MatchResponse {
    unlocked: bool,
    entries: Vec<MatchEntryDto>,
}

#[derive(Serialize)]
struct MatchEntryDto {
    id: String,
    title: String,
    username: String,
    password: String,
    url: String,
}

#[derive(Deserialize)]
struct SaveRequest {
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
}

#[derive(Serialize)]
struct SaveResponse {
    ok: bool,
    id: String,
}

#[derive(Serialize)]
struct GenerateResponse {
    password: String,
}

#[derive(Serialize)]
struct ErrorResponse<'a> {
    ok: bool,
    error: &'a str,
}

pub async fn handle_request(
    req: Request<Incoming>,
    vault: VaultManager,
    expected_token: String,
) -> Result<Response<Full<Bytes>>, std::convert::Infallible> {
    let header_name = HeaderName::from_static(VAULT_TOKEN_HEADER);
    let provided = req
        .headers()
        .get(&header_name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !constant_time_eq(provided.as_bytes(), expected_token.as_bytes()) {
        return Ok(json_response(
            StatusCode::UNAUTHORIZED,
            &ErrorResponse {
                ok: false,
                error: "unauthorized",
            },
        ));
    }

    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let query = req.uri().query().unwrap_or("").to_string();

    let resp = match (method, path.as_str()) {
        (Method::GET, "/v1/status") => {
            let st = vault.status();
            json_response(
                StatusCode::OK,
                &StatusResponse {
                    unlocked: st.unlocked,
                    entry_count: st.entry_count,
                },
            )
        }
        (Method::GET, "/v1/match") => handle_match(&vault, &query),
        (Method::GET, "/v1/generate") => handle_generate(&query),
        (Method::POST, "/v1/save") => handle_save(req, &vault).await,
        _ => json_response(
            StatusCode::NOT_FOUND,
            &ErrorResponse {
                ok: false,
                error: "not_found",
            },
        ),
    };
    Ok(resp)
}

fn handle_match(vault: &VaultManager, query: &str) -> Response<Full<Bytes>> {
    let mut target_url = String::new();
    let mut profile_id: Option<String> = None;
    for (k, v) in form_urlencoded::parse(query.as_bytes()) {
        if k == "url" {
            target_url = v.into_owned();
        } else if k == "profile_id" && !v.trim().is_empty() {
            profile_id = Some(v.into_owned());
        }
    }

    match vault.match_url(&target_url, profile_id.as_deref()) {
        Ok(entries) => {
            let dtos = entries
                .into_iter()
                .map(|e| MatchEntryDto {
                    id: e.id,
                    title: e.title,
                    username: e.username,
                    password: e.password,
                    url: e.url,
                })
                .collect();
            json_response(
                StatusCode::OK,
                &MatchResponse {
                    unlocked: true,
                    entries: dtos,
                },
            )
        }
        Err(VaultError::Locked) => json_response(
            StatusCode::OK,
            &MatchResponse {
                unlocked: false,
                entries: Vec::new(),
            },
        ),
        Err(_) => json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            &ErrorResponse {
                ok: false,
                error: "vault_error",
            },
        ),
    }
}

fn handle_generate(query: &str) -> Response<Full<Bytes>> {
    let mut length = 20usize;
    let mut symbols = true;
    for (k, v) in form_urlencoded::parse(query.as_bytes()) {
        if k == "length"
            && let Ok(parsed) = v.parse::<usize>()
        {
            length = parsed;
        } else if k == "symbols" {
            symbols = v != "false" && v != "0";
        }
    }
    json_response(
        StatusCode::OK,
        &GenerateResponse {
            password: generate_password(length, symbols),
        },
    )
}

async fn handle_save(req: Request<Incoming>, vault: &VaultManager) -> Response<Full<Bytes>> {
    let limited = Limited::new(req.into_body(), MAX_BODY_BYTES);
    let Ok(collected) = limited.collect().await else {
        return json_response(
            StatusCode::BAD_REQUEST,
            &ErrorResponse {
                ok: false,
                error: "invalid_body",
            },
        );
    };
    let Ok(payload) = serde_json::from_slice::<SaveRequest>(&collected.to_bytes()) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            &ErrorResponse {
                ok: false,
                error: "invalid_json",
            },
        );
    };

    let entry = VaultEntry {
        id: String::new(),
        title: payload.title,
        url: payload.url,
        username: payload.username,
        password: payload.password,
        notes: String::new(),
        profile_id: payload.profile_id,
        updated_at: Utc::now(),
    };

    match vault.save_entry(entry) {
        Ok(saved) => json_response(
            StatusCode::OK,
            &SaveResponse {
                ok: true,
                id: saved.id,
            },
        ),
        Err(VaultError::Locked) => json_response(
            StatusCode::LOCKED,
            &ErrorResponse {
                ok: false,
                error: "vault_locked",
            },
        ),
        Err(_) => json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            &ErrorResponse {
                ok: false,
                error: "save_failed",
            },
        ),
    }
}

fn json_response<T: Serialize>(status: StatusCode, payload: &T) -> Response<Full<Bytes>> {
    let body = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/json")
        .body(Full::new(Bytes::from(body)))
        .unwrap_or_else(|_| Response::new(Full::new(Bytes::new())))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
