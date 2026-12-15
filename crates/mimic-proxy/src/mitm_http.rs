use crate::error::{ProxyError, sanitize_secret};
use crate::plain_http::{ProxyBody, empty_body, error_response};
use crate::tasks::{BridgeTasks, copy_bidirectional_until_shutdown, wait_shutdown};
use crate::tls::server_name_from_host;
use crate::upstream::connect_tunnel;
use http::header::{CONNECTION, HeaderMap, HeaderName, HeaderValue, PROXY_AUTHORIZATION, UPGRADE};
use http::{Method, Request, Response, StatusCode, Uri, Version};
use http_body_util::BodyExt;
use hyper::body::{Body, Incoming};
use hyper::client::conn::http1::SendRequest;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use mimic_core::{HttpHeaderNormalizer, ProxyConfig};
use rustls::ClientConfig;
use rustls_pki_types::CertificateDer;
use std::sync::Arc;
use tokio::sync::Mutex;
use tokio_rustls::TlsConnector;
use tokio_rustls::server::TlsStream;

#[allow(clippy::too_many_arguments)]
pub(crate) async fn serve_mitm_http1(
    client_tls: TlsStream<crate::upstream::BoxedStream>,
    host: String,
    port: u16,
    config: Arc<ProxyConfig>,
    normalizer: Arc<dyn HttpHeaderNormalizer>,
    upstream_tls: Arc<ClientConfig>,
    extra_roots: Arc<Vec<CertificateDer<'static>>>,
    tasks: BridgeTasks,
) -> Result<(), ProxyError> {
    let initial_sender =
        open_upstream_http1(&config, &host, port, &upstream_tls, &extra_roots, &tasks).await?;
    let upstream_slot = Arc::new(Mutex::new(Some(initial_sender)));

    let host = Arc::new(host);
    let server_tasks = tasks.clone();
    let service = service_fn(move |req: Request<Incoming>| {
        let config = Arc::clone(&config);
        let normalizer = Arc::clone(&normalizer);
        let upstream_tls = Arc::clone(&upstream_tls);
        let extra_roots = Arc::clone(&extra_roots);
        let upstream_slot = Arc::clone(&upstream_slot);
        let host = Arc::clone(&host);
        let tasks = server_tasks.clone();
        async move {
            let res = forward_mitm_request(
                req,
                &host,
                port,
                &config,
                normalizer.as_ref(),
                &upstream_tls,
                &extra_roots,
                &upstream_slot,
                &tasks,
            )
            .await;
            Ok::<_, std::convert::Infallible>(match res {
                Ok(resp) => resp,
                Err(err) => {
                    let msg =
                        sanitize_secret(&format!("mitm error: {err}"), config.password.as_deref());
                    error_response(StatusCode::BAD_GATEWAY, &msg)
                }
            })
        }
    });

    let mut shutdown = tasks.shutdown_rx();
    let server_fut = hyper::server::conn::http1::Builder::new()
        .serve_connection(TokioIo::new(client_tls), service)
        .with_upgrades();

    tokio::select! {
        _ = wait_shutdown(&mut shutdown) => Ok(()),
        res = server_fut => res.map_err(|err| ProxyError::Http(format!("mitm http1 server failed: {err}"))),
    }
}

#[allow(clippy::too_many_arguments)]
async fn forward_mitm_request(
    mut req: Request<Incoming>,
    host: &str,
    port: u16,
    config: &ProxyConfig,
    normalizer: &dyn HttpHeaderNormalizer,
    upstream_tls: &Arc<ClientConfig>,
    extra_roots: &[CertificateDer<'static>],
    upstream_slot: &Mutex<Option<SendRequest<ProxyBody>>>,
    tasks: &BridgeTasks,
) -> Result<Response<ProxyBody>, ProxyError> {
    normalizer.normalize(req.headers_mut());
    req.headers_mut()
        .remove(HeaderName::from_static("proxy-connection"));
    req.headers_mut().remove(PROXY_AUTHORIZATION);

    let client_on_upgrade = req
        .headers()
        .contains_key(UPGRADE)
        .then(|| hyper::upgrade::on(&mut req));

    let retry_head = (client_on_upgrade.is_none() && req.body().is_end_stream()).then(|| {
        (
            req.method().clone(),
            req.uri().clone(),
            req.version(),
            req.headers().clone(),
        )
    });
    let boxed_req = req.map(|b| b.boxed());

    let (mut sender, reused) = take_or_reconnect(
        upstream_slot,
        config,
        host,
        port,
        upstream_tls,
        extra_roots,
        tasks,
    )
    .await?;

    let mut resp = match sender.send_request(boxed_req).await {
        Ok(resp) => resp,
        Err(err)
            if reused
                && (err.is_closed() || err.is_canceled())
                && let Some((method, uri, version, headers)) = retry_head =>
        {
            sender =
                open_ready_upstream(config, host, port, upstream_tls, extra_roots, tasks).await?;
            let retry_req = rebuild_empty_request(method, uri, version, headers)?;
            sender.send_request(retry_req).await.map_err(|retry_err| {
                ProxyError::Http(format!("upstream https request failed: {retry_err}"))
            })?
        }
        Err(err) => {
            return Err(ProxyError::Http(format!(
                "upstream https request failed: {err}"
            )));
        }
    };

    let closes_upstream = response_forces_close(&resp);
    if resp.status() == StatusCode::SWITCHING_PROTOCOLS
        && let Some(client_upgrade) = client_on_upgrade
    {
        let server_upgrade = hyper::upgrade::on(&mut resp);
        let upgrade_shutdown = tasks.shutdown_rx();
        tasks.spawn(async move {
            if let Ok((client_io, server_io)) = tokio::try_join!(client_upgrade, server_upgrade) {
                let mut c = TokioIo::new(client_io);
                let mut s = TokioIo::new(server_io);
                let _ = copy_bidirectional_until_shutdown(&mut c, &mut s, upgrade_shutdown).await;
            }
        });
    } else if !closes_upstream && !sender.is_closed() {
        let mut slot = upstream_slot.lock().await;
        *slot = Some(sender);
    }

    if closes_upstream && resp.status() != StatusCode::SWITCHING_PROTOCOLS {
        strip_connection_close(resp.headers_mut());
        if resp.version() == Version::HTTP_10 {
            *resp.version_mut() = Version::HTTP_11;
        }
    }

    Ok(resp.map(|b| b.boxed()))
}

fn rebuild_empty_request(
    method: Method,
    uri: Uri,
    version: Version,
    headers: HeaderMap,
) -> Result<Request<ProxyBody>, ProxyError> {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .version(version)
        .body(empty_body())
        .map_err(|err| ProxyError::Http(format!("failed to rebuild request: {err}")))?;
    *req.headers_mut() = headers;
    Ok(req)
}

fn response_forces_close<B>(resp: &Response<B>) -> bool {
    let mut has_keep_alive = false;
    for val in resp.headers().get_all(CONNECTION) {
        if let Ok(text) = val.to_str() {
            for token in text.split(',').map(|s| s.trim()) {
                if token.eq_ignore_ascii_case("close") {
                    return true;
                }
                if token.eq_ignore_ascii_case("keep-alive") {
                    has_keep_alive = true;
                }
            }
        }
    }
    resp.version() == Version::HTTP_10 && !has_keep_alive
}

fn strip_connection_close(headers: &mut HeaderMap) {
    let remaining: Vec<String> = headers
        .get_all(CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(','))
        .map(str::trim)
        .filter(|tok| !tok.is_empty() && !tok.eq_ignore_ascii_case("close"))
        .map(str::to_string)
        .collect();
    headers.remove(CONNECTION);
    if !remaining.is_empty()
        && let Ok(val) = HeaderValue::from_str(&remaining.join(", "))
    {
        headers.insert(CONNECTION, val);
    }
}

async fn take_or_reconnect(
    slot: &Mutex<Option<SendRequest<ProxyBody>>>,
    config: &ProxyConfig,
    host: &str,
    port: u16,
    upstream_tls: &Arc<ClientConfig>,
    extra_roots: &[CertificateDer<'static>],
    tasks: &BridgeTasks,
) -> Result<(SendRequest<ProxyBody>, bool), ProxyError> {
    let existing = slot.lock().await.take();
    if let Some(mut sender) = existing
        && !sender.is_closed()
        && sender.ready().await.is_ok()
    {
        return Ok((sender, true));
    }
    let sender = open_ready_upstream(config, host, port, upstream_tls, extra_roots, tasks).await?;
    Ok((sender, false))
}

async fn open_ready_upstream(
    config: &ProxyConfig,
    host: &str,
    port: u16,
    upstream_tls: &Arc<ClientConfig>,
    extra_roots: &[CertificateDer<'static>],
    tasks: &BridgeTasks,
) -> Result<SendRequest<ProxyBody>, ProxyError> {
    let mut sender =
        open_upstream_http1(config, host, port, upstream_tls, extra_roots, tasks).await?;
    sender
        .ready()
        .await
        .map_err(|err| ProxyError::Http(format!("upstream http1 not ready: {err}")))?;
    Ok(sender)
}

async fn open_upstream_http1(
    config: &ProxyConfig,
    host: &str,
    port: u16,
    upstream_tls: &Arc<ClientConfig>,
    extra_roots: &[CertificateDer<'static>],
    tasks: &BridgeTasks,
) -> Result<SendRequest<ProxyBody>, ProxyError> {
    let raw = connect_tunnel(config, host, port, extra_roots).await?;
    let server_name = server_name_from_host(host)?;
    let tls_stream = TlsConnector::from(Arc::clone(upstream_tls))
        .connect(server_name, raw)
        .await
        .map_err(|err| ProxyError::Tls(format!("upstream tls handshake failed: {err}")))?;

    let (sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls_stream))
        .await
        .map_err(|err| ProxyError::Http(format!("upstream https http1 handshake failed: {err}")))?;

    let mut conn_shutdown = tasks.shutdown_rx();
    tasks.spawn(async move {
        tokio::select! {
            _ = wait_shutdown(&mut conn_shutdown) => {}
            res = conn.with_upgrades() => {
                if let Err(err) = res {
                    tracing::debug!("upstream https connection ended: {err}");
                }
            }
        }
    });

    Ok(sender)
}
