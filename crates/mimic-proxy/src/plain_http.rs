use crate::error::ProxyError;
use crate::tasks::{BridgeTasks, copy_bidirectional_until_shutdown, wait_shutdown};
use crate::upstream::{
    BoxedStream, connect_http_proxy_channel, connect_tunnel, format_authority,
    proxy_basic_auth_header, validate_target_host,
};
use bytes::Bytes;
use http::header::{HOST, HeaderName, HeaderValue, PROXY_AUTHORIZATION, UPGRADE};
use http::{Request, Response, StatusCode, Uri};
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use mimic_core::{HttpHeaderNormalizer, ProxyConfig, ProxyProtocol, strip_ipv6_brackets};
use rustls_pki_types::CertificateDer;
use std::net::Ipv6Addr;
use std::str::FromStr;

pub(crate) type ProxyBody = BoxBody<Bytes, hyper::Error>;

pub(crate) fn empty_body() -> ProxyBody {
    Empty::<Bytes>::new()
        .map_err(|never| match never {})
        .boxed()
}

pub(crate) fn full_body(msg: impl Into<Bytes>) -> ProxyBody {
    Full::new(msg.into())
        .map_err(|never| match never {})
        .boxed()
}

pub(crate) fn error_response(status: StatusCode, msg: &str) -> Response<ProxyBody> {
    Response::builder()
        .status(status)
        .body(full_body(msg.to_string()))
        .unwrap_or_else(|_| Response::new(empty_body()))
}

pub(crate) fn parse_authority(
    raw: &str,
    default_port: Option<u16>,
) -> Result<(String, u16), ProxyError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ProxyError::Protocol("empty authority".to_string()));
    }
    let authority = http::uri::Authority::from_str(trimmed)
        .map_err(|err| ProxyError::Protocol(format!("invalid authority '{trimmed}': {err}")))?;
    let host = validate_target_host(authority.host())?;
    let port = authority
        .port_u16()
        .or(default_port)
        .ok_or_else(|| ProxyError::Protocol(format!("missing port in authority '{trimmed}'")))?;
    if port == 0 {
        return Err(ProxyError::Protocol("port cannot be 0".to_string()));
    }
    Ok((host, port))
}

pub(crate) async fn handle_plain_http(
    mut req: Request<Incoming>,
    config: &ProxyConfig,
    normalizer: &dyn HttpHeaderNormalizer,
    extra_roots: &[CertificateDer<'static>],
    tasks: &BridgeTasks,
) -> Result<Response<ProxyBody>, ProxyError> {
    if let Some(scheme) = req.uri().scheme_str()
        && !scheme.eq_ignore_ascii_case("http")
    {
        return Ok(error_response(
            StatusCode::BAD_REQUEST,
            "unsupported proxy uri scheme",
        ));
    }

    let (host, port, had_explicit_port) = extract_http_target(&req)?;
    let path_and_query = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/")
        .to_string();

    let is_local_vault = is_loopback_host(&host)
        && req
            .headers()
            .contains_key(HeaderName::from_static("x-mimic-vault-token"));

    if !is_local_vault {
        normalizer.normalize(req.headers_mut());
    }
    req.headers_mut()
        .remove(HeaderName::from_static("proxy-connection"));
    req.headers_mut().remove(PROXY_AUTHORIZATION);

    let upstream = if is_local_vault {
        let origin_uri = Uri::from_str(&path_and_query)
            .map_err(|err| ProxyError::Http(format!("invalid origin uri: {err}")))?;
        *req.uri_mut() = origin_uri;
        if !req.headers().contains_key(HOST) {
            let host_hdr = format_http_host(&host, port, had_explicit_port);
            if let Ok(val) = HeaderValue::from_str(&host_hdr) {
                req.headers_mut().insert(HOST, val);
            }
        }
        let direct = ProxyConfig::direct();
        connect_tunnel(&direct, &host, port, extra_roots).await?
    } else {
        match config.protocol {
            ProxyProtocol::Direct | ProxyProtocol::Socks5 => {
                let origin_uri = Uri::from_str(&path_and_query)
                    .map_err(|err| ProxyError::Http(format!("invalid origin uri: {err}")))?;
                *req.uri_mut() = origin_uri;
                if !req.headers().contains_key(HOST) {
                    let host_hdr = format_http_host(&host, port, had_explicit_port);
                    if let Ok(val) = HeaderValue::from_str(&host_hdr) {
                        req.headers_mut().insert(HOST, val);
                    }
                }
                connect_tunnel(config, &host, port, extra_roots).await?
            }
            ProxyProtocol::Http | ProxyProtocol::Https => {
                if req.uri().scheme().is_none() || req.uri().authority().is_none() {
                    let host_hdr = format_http_host(&host, port, had_explicit_port);
                    let abs = format!("http://{host_hdr}{path_and_query}");
                    let abs_uri = Uri::from_str(&abs)
                        .map_err(|err| ProxyError::Http(format!("invalid absolute uri: {err}")))?;
                    *req.uri_mut() = abs_uri;
                }
                if let Some(auth) = proxy_basic_auth_header(config)
                    && let Ok(val) = HeaderValue::from_str(&auth)
                {
                    req.headers_mut().insert(PROXY_AUTHORIZATION, val);
                }
                connect_http_proxy_channel(config, extra_roots).await?
            }
        }
    };

    let boxed_req = req.map(|body| body.boxed());
    forward_http1_with_upgrade(upstream, boxed_req, tasks).await
}

pub(crate) async fn forward_http1_with_upgrade(
    stream: BoxedStream,
    mut req: Request<ProxyBody>,
    tasks: &BridgeTasks,
) -> Result<Response<ProxyBody>, ProxyError> {
    let client_on_upgrade = req
        .headers()
        .contains_key(UPGRADE)
        .then(|| hyper::upgrade::on(&mut req));

    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|err| ProxyError::Http(format!("upstream http1 handshake failed: {err}")))?;

    let mut conn_shutdown = tasks.shutdown_rx();
    tasks.spawn(async move {
        tokio::select! {
            _ = wait_shutdown(&mut conn_shutdown) => {}
            res = conn.with_upgrades() => {
                if let Err(err) = res {
                    tracing::debug!("upstream http1 connection ended: {err}");
                }
            }
        }
    });

    let mut resp = sender
        .send_request(req)
        .await
        .map_err(|err| ProxyError::Http(format!("upstream http1 request failed: {err}")))?;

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
    }

    Ok(resp.map(|body| body.boxed()))
}

fn extract_http_target(req: &Request<Incoming>) -> Result<(String, u16, bool), ProxyError> {
    if let Some(auth) = req.uri().authority() {
        let explicit = auth.port_u16().is_some();
        let (host, port) = parse_authority(auth.as_str(), Some(80))?;
        return Ok((host, port, explicit));
    }
    let host_hdr = req
        .headers()
        .get(HOST)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ProxyError::Protocol("missing target host".to_string()))?;
    let explicit = http::uri::Authority::from_str(host_hdr.trim())
        .ok()
        .and_then(|a| a.port_u16())
        .is_some();
    let (host, port) = parse_authority(host_hdr, Some(80))?;
    Ok((host, port, explicit))
}

fn is_loopback_host(host: &str) -> bool {
    let clean = strip_ipv6_brackets(host.trim());
    clean.eq_ignore_ascii_case("localhost")
        || clean
            .parse::<std::net::IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

fn format_http_host(host: &str, port: u16, explicit_port: bool) -> String {
    if explicit_port || port != 80 {
        format_authority(host, port)
    } else {
        let clean = strip_ipv6_brackets(host.trim());
        if clean.parse::<Ipv6Addr>().is_ok() {
            format!("[{clean}]")
        } else {
            clean.to_string()
        }
    }
}
