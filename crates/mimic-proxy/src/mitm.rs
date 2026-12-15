use crate::ca::ProfileCa;
use crate::error::{ProxyError, sanitize_secret};
use crate::mitm_http::serve_mitm_http1;
use crate::plain_http::{ProxyBody, empty_body, error_response, parse_authority};
use crate::tasks::{BridgeTasks, copy_bidirectional_until_shutdown, wait_shutdown};
use crate::upstream::{BoxedStream, PrefixedStream, connect_tunnel};
use bytes::Bytes;
use http::header::HOST;
use http::{Request, Response, StatusCode};
use hyper::body::Incoming;
use hyper::upgrade::{OnUpgrade, Upgraded};
use hyper_util::rt::TokioIo;
use mimic_core::{HttpHeaderNormalizer, ProxyConfig};
use rustls::ClientConfig;
use rustls_pki_types::CertificateDer;
use std::sync::Arc;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio_rustls::TlsAcceptor;

pub(crate) async fn handle_connect(
    req: Request<Incoming>,
    config: Arc<ProxyConfig>,
    ca: Arc<ProfileCa>,
    normalizer: Arc<dyn HttpHeaderNormalizer>,
    upstream_tls: Arc<ClientConfig>,
    extra_roots: Arc<Vec<CertificateDer<'static>>>,
    tasks: BridgeTasks,
) -> Result<Response<ProxyBody>, ProxyError> {
    let (host, port) = extract_connect_target(&req)?;

    if !config.tls_mitm {
        let mut upstream = match connect_tunnel(&config, &host, port, &extra_roots).await {
            Ok(stream) => stream,
            Err(err) => {
                let msg = sanitize_secret(
                    &format!("upstream tunnel failed: {err}"),
                    config.password.as_deref(),
                );
                return Ok(error_response(StatusCode::BAD_GATEWAY, &msg));
            }
        };

        let on_upgrade = hyper::upgrade::on(req);
        let mut tunnel_shutdown = tasks.shutdown_rx();
        tasks.spawn(async move {
            let upgraded = tokio::select! {
                _ = wait_shutdown(&mut tunnel_shutdown) => return,
                res = on_upgrade => match res {
                    Ok(upgraded) => upgraded,
                    Err(_) => return,
                },
            };
            let mut client_io = TokioIo::new(upgraded);
            let _ = copy_bidirectional_until_shutdown(
                &mut client_io,
                &mut upstream,
                tunnel_shutdown,
            )
            .await;
        });
        return Ok(Response::new(empty_body()));
    }

    let on_upgrade = hyper::upgrade::on(req);
    let task_handle = tasks.clone();
    tasks.spawn(async move {
        if let Err(err) = run_mitm_or_fallback(
            on_upgrade,
            host,
            port,
            config,
            ca,
            normalizer,
            upstream_tls,
            extra_roots,
            task_handle,
        )
        .await
        {
            tracing::debug!("mitm session error: {err}");
        }
    });

    Ok(Response::new(empty_body()))
}

fn extract_connect_target(req: &Request<Incoming>) -> Result<(String, u16), ProxyError> {
    if let Some(auth) = req.uri().authority() {
        return parse_authority(auth.as_str(), None);
    }
    let host_hdr = req
        .headers()
        .get(HOST)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ProxyError::Protocol("CONNECT missing target authority".to_string()))?;
    parse_authority(host_hdr, None)
}

#[allow(clippy::too_many_arguments)]
async fn run_mitm_or_fallback(
    on_upgrade: OnUpgrade,
    host: String,
    port: u16,
    config: Arc<ProxyConfig>,
    ca: Arc<ProfileCa>,
    normalizer: Arc<dyn HttpHeaderNormalizer>,
    upstream_tls: Arc<ClientConfig>,
    extra_roots: Arc<Vec<CertificateDer<'static>>>,
    tasks: BridgeTasks,
) -> Result<(), ProxyError> {
    let mut upgrade_shutdown = tasks.shutdown_rx();
    let upgraded = tokio::select! {
        _ = wait_shutdown(&mut upgrade_shutdown) => return Ok(()),
        res = on_upgrade => res.map_err(|err| ProxyError::Http(format!("connect upgrade failed: {err}")))?,
    };

    let Some((first_byte, client_stream)) = peek_first_byte(upgraded).await? else {
        return Ok(());
    };

    if first_byte != 0x16 {
        let mut client_io = client_stream;
        let mut upstream = connect_tunnel(&config, &host, port, &extra_roots).await?;
        let _ = copy_bidirectional_until_shutdown(
            &mut client_io,
            &mut upstream,
            tasks.shutdown_rx(),
        )
        .await;
        return Ok(());
    }

    let server_config = ca.server_config_for_host(&host)?;
    let mut tls_shutdown = tasks.shutdown_rx();
    let client_tls = tokio::select! {
        _ = wait_shutdown(&mut tls_shutdown) => return Ok(()),
        res = TlsAcceptor::from(server_config).accept(client_stream) => {
            res.map_err(|err| ProxyError::Tls(format!("client tls accept failed: {err}")))?
        }
    };

    serve_mitm_http1(
        client_tls,
        host,
        port,
        config,
        normalizer,
        upstream_tls,
        extra_roots,
        tasks,
    )
    .await
}

async fn peek_first_byte(upgraded: Upgraded) -> Result<Option<(u8, BoxedStream)>, ProxyError> {
    match upgraded.downcast::<TokioIo<TcpStream>>() {
        Ok(parts) => {
            let tcp = parts.io.into_inner();
            if !parts.read_buf.is_empty() {
                let first = parts.read_buf[0];
                return Ok(Some((
                    first,
                    Box::new(PrefixedStream::new(tcp, parts.read_buf)),
                )));
            }
            let mut one = [0u8; 1];
            let n = tcp.peek(&mut one).await?;
            if n == 0 {
                return Ok(None);
            }
            Ok(Some((one[0], Box::new(tcp))))
        }
        Err(upgraded) => {
            let mut io = TokioIo::new(upgraded);
            let mut one = [0u8; 1];
            let n = io.read(&mut one).await?;
            if n == 0 {
                return Ok(None);
            }
            Ok(Some((
                one[0],
                Box::new(PrefixedStream::new(io, Bytes::copy_from_slice(&one))),
            )))
        }
    }
}
