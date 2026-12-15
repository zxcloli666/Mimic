use crate::error::LaunchError;
use bytes::Bytes;
use http::{Request, StatusCode, header};
use http_body_util::{BodyExt, Empty};
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use rustls::ClientConfig;
use rustls_pki_types::ServerName;
use serde::de::DeserializeOwned;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::fs::File;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use url::Url;

const MAX_REDIRECTS: usize = 8;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
const CHUNK_TIMEOUT: Duration = Duration::from_secs(45);
const USER_AGENT: &str = "Mimic/1.0";

pub(crate) async fn fetch_json<T: DeserializeOwned>(url: &str) -> Result<T, LaunchError> {
    let mut response = open_get_response(url, Some("application/vnd.github+json")).await?;
    let mut body = Vec::new();
    while let Some(frame) = timeout(CHUNK_TIMEOUT, response.body_mut().frame())
        .await
        .map_err(|_| LaunchError::RuntimeDownload("metadata read timed out".to_string()))?
    {
        let frame = frame
            .map_err(|err| LaunchError::RuntimeDownload(format!("metadata body error: {err}")))?;
        if let Some(chunk) = frame.data_ref() {
            body.extend_from_slice(chunk);
        }
    }
    serde_json::from_slice(&body)
        .map_err(|err| LaunchError::RuntimeDownload(format!("invalid metadata json: {err}")))
}

pub(crate) async fn download_to_file<F>(
    url: &str,
    dest: &Path,
    mut on_chunk: F,
) -> Result<u64, LaunchError>
where
    F: FnMut(u64, Option<u64>),
{
    let mut response = open_get_response(url, None).await?;
    let total_bytes = response
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());

    let mut file = File::create(dest).await?;
    let mut downloaded: u64 = 0;
    on_chunk(0, total_bytes);

    while let Some(frame) = timeout(CHUNK_TIMEOUT, response.body_mut().frame())
        .await
        .map_err(|_| LaunchError::RuntimeDownload("download stream timed out".to_string()))?
    {
        let frame = frame
            .map_err(|err| LaunchError::RuntimeDownload(format!("download stream error: {err}")))?;
        if let Some(chunk) = frame.data_ref() {
            file.write_all(chunk).await?;
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            on_chunk(downloaded, total_bytes);
        }
    }

    file.flush().await?;
    if let Some(expected) = total_bytes
        && downloaded != expected
    {
        return Err(LaunchError::RuntimeDownload(format!(
            "incomplete download: got {downloaded} bytes, expected {expected}"
        )));
    }
    Ok(downloaded)
}

async fn open_get_response(
    initial_url: &str,
    accept: Option<&str>,
) -> Result<http::Response<Incoming>, LaunchError> {
    let mut current = Url::parse(initial_url)
        .map_err(|err| LaunchError::RuntimeDownload(format!("invalid url: {err}")))?;

    for _ in 0..=MAX_REDIRECTS {
        let response = send_single_get(&current, accept).await?;
        let status = response.status();
        if is_redirect(status) {
            let location = response
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    LaunchError::RuntimeDownload("redirect missing Location header".to_string())
                })?;
            current = current.join(location).map_err(|err| {
                LaunchError::RuntimeDownload(format!("invalid redirect url: {err}"))
            })?;
            continue;
        }
        if !status.is_success() {
            return Err(LaunchError::RuntimeDownload(format!(
                "http status {} for {}",
                status.as_u16(),
                current
            )));
        }
        return Ok(response);
    }

    Err(LaunchError::RuntimeDownload(
        "too many http redirects".to_string(),
    ))
}

async fn send_single_get(
    url: &Url,
    accept: Option<&str>,
) -> Result<http::Response<Incoming>, LaunchError> {
    let scheme = url.scheme();
    if scheme != "https" && scheme != "http" {
        return Err(LaunchError::RuntimeDownload(format!(
            "unsupported url scheme: {scheme}"
        )));
    }
    let host = url
        .host_str()
        .ok_or_else(|| LaunchError::RuntimeDownload("url missing host".to_string()))?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| LaunchError::RuntimeDownload("url missing port".to_string()))?;

    let tcp = timeout(CONNECT_TIMEOUT, TcpStream::connect((host, port)))
        .await
        .map_err(|_| LaunchError::RuntimeDownload(format!("connection timed out: {host}:{port}")))?
        .map_err(|err| {
            LaunchError::RuntimeDownload(format!("connection failed to {host}:{port}: {err}"))
        })?;

    let path_and_query = match url.query() {
        Some(q) => format!("{}?{q}", url.path()),
        None => url.path().to_string(),
    };
    let host_header = match url.port() {
        Some(custom_port) => format!("{host}:{custom_port}"),
        None => host.to_string(),
    };

    let mut req_builder = Request::builder()
        .method("GET")
        .uri(path_and_query)
        .header(header::HOST, host_header)
        .header(header::USER_AGENT, USER_AGENT)
        .header(header::ACCEPT_ENCODING, "identity");
    if let Some(accept_val) = accept {
        req_builder = req_builder.header(header::ACCEPT, accept_val);
    }
    let req = req_builder
        .body(Empty::<Bytes>::new())
        .map_err(|err| LaunchError::RuntimeDownload(format!("request build error: {err}")))?;

    if scheme == "https" {
        let connector = build_tls_connector()?;
        let server_name = ServerName::try_from(host.to_string()).map_err(|err| {
            LaunchError::RuntimeDownload(format!("invalid tls server name {host}: {err}"))
        })?;
        let tls = timeout(CONNECT_TIMEOUT, connector.connect(server_name, tcp))
            .await
            .map_err(|_| LaunchError::RuntimeDownload("tls handshake timed out".to_string()))?
            .map_err(|err| LaunchError::RuntimeDownload(format!("tls handshake failed: {err}")))?;
        let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls))
            .await
            .map_err(|err| LaunchError::RuntimeDownload(format!("http handshake failed: {err}")))?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        timeout(RESPONSE_TIMEOUT, sender.send_request(req))
            .await
            .map_err(|_| LaunchError::RuntimeDownload("http response timed out".to_string()))?
            .map_err(|err| LaunchError::RuntimeDownload(format!("http request failed: {err}")))
    } else {
        let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tcp))
            .await
            .map_err(|err| LaunchError::RuntimeDownload(format!("http handshake failed: {err}")))?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        timeout(RESPONSE_TIMEOUT, sender.send_request(req))
            .await
            .map_err(|_| LaunchError::RuntimeDownload("http response timed out".to_string()))?
            .map_err(|err| LaunchError::RuntimeDownload(format!("http request failed: {err}")))
    }
}

#[allow(deprecated)]
fn build_tls_connector() -> Result<TlsConnector, LaunchError> {
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|err| LaunchError::RuntimeDownload(format!("tls config failed: {err}")))?
            .with_root_certificates(roots)
            .with_no_client_auth();
    Ok(TlsConnector::from(Arc::new(config)))
}

fn is_redirect(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    )
}
