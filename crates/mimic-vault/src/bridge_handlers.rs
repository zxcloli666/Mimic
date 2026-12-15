use crate::bridge_entries::{handle_entries, handle_match, handle_save};
use crate::generator::generate_password;
use crate::{VaultError, VaultManager};
use bytes::Bytes;
use http::header::{CONTENT_TYPE, HeaderName};
use http::{Method, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use url::form_urlencoded;

pub const VAULT_TOKEN_HEADER: &str = "x-mimic-vault-token";
const MAX_BODY_BYTES: usize = 64 * 1024;

#[derive(Serialize)]
struct StatusResponse {
    ok: bool,
    exists: bool,
    unlocked: bool,
    entry_count: usize,
}

#[derive(Deserialize)]
struct MasterPasswordRequest {
    #[serde(default)]
    master_password: String,
}

#[derive(Serialize)]
struct GenerateResponse {
    password: String,
}

#[derive(Serialize)]
pub(crate) struct ErrorResponse<'a> {
    pub(crate) ok: bool,
    pub(crate) error: &'a str,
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
        (Method::GET, "/v1/status") => status_ok(&vault),
        (Method::POST, "/v1/create") => handle_create(req, &vault).await,
        (Method::POST, "/v1/unlock") => handle_unlock(req, &vault).await,
        (Method::POST, "/v1/lock") => {
            vault.lock();
            status_ok(&vault)
        }
        (Method::GET, "/v1/entries") => handle_entries(&vault, &query),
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

fn status_ok(vault: &VaultManager) -> Response<Full<Bytes>> {
    let st = vault.status();
    json_response(
        StatusCode::OK,
        &StatusResponse {
            ok: true,
            exists: st.exists,
            unlocked: st.unlocked,
            entry_count: st.entry_count,
        },
    )
}

async fn handle_create(req: Request<Incoming>, vault: &VaultManager) -> Response<Full<Bytes>> {
    let payload: MasterPasswordRequest = match read_json_body(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    match vault.create_vault(&payload.master_password) {
        Ok(st) => json_response(
            StatusCode::OK,
            &StatusResponse {
                ok: true,
                exists: st.exists,
                unlocked: st.unlocked,
                entry_count: st.entry_count,
            },
        ),
        Err(VaultError::Validation(_)) => json_response(
            StatusCode::BAD_REQUEST,
            &ErrorResponse {
                ok: false,
                error: "empty_master_password",
            },
        ),
        Err(VaultError::AlreadyExists(_)) => json_response(
            StatusCode::CONFLICT,
            &ErrorResponse {
                ok: false,
                error: "vault_already_exists",
            },
        ),
        Err(_) => json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            &ErrorResponse {
                ok: false,
                error: "create_failed",
            },
        ),
    }
}

async fn handle_unlock(req: Request<Incoming>, vault: &VaultManager) -> Response<Full<Bytes>> {
    let payload: MasterPasswordRequest = match read_json_body(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    match vault.unlock(&payload.master_password) {
        Ok(st) => json_response(
            StatusCode::OK,
            &StatusResponse {
                ok: true,
                exists: st.exists,
                unlocked: st.unlocked,
                entry_count: st.entry_count,
            },
        ),
        Err(VaultError::InvalidPassword) => json_response(
            StatusCode::FORBIDDEN,
            &ErrorResponse {
                ok: false,
                error: "invalid_password",
            },
        ),
        Err(VaultError::NotFound(_)) => json_response(
            StatusCode::NOT_FOUND,
            &ErrorResponse {
                ok: false,
                error: "vault_not_found",
            },
        ),
        Err(_) => json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            &ErrorResponse {
                ok: false,
                error: "unlock_failed",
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

pub(crate) async fn read_json_body<T: DeserializeOwned>(
    req: Request<Incoming>,
) -> Result<T, Response<Full<Bytes>>> {
    let limited = Limited::new(req.into_body(), MAX_BODY_BYTES);
    let collected = limited.collect().await.map_err(|_| {
        json_response(
            StatusCode::BAD_REQUEST,
            &ErrorResponse {
                ok: false,
                error: "invalid_body",
            },
        )
    })?;
    serde_json::from_slice::<T>(&collected.to_bytes()).map_err(|_| {
        json_response(
            StatusCode::BAD_REQUEST,
            &ErrorResponse {
                ok: false,
                error: "invalid_json",
            },
        )
    })
}

pub(crate) fn json_response<T: Serialize>(
    status: StatusCode,
    payload: &T,
) -> Response<Full<Bytes>> {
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
