use crate::bridge::ProxyBridgeOptions;
use crate::error::{ProxyError, sanitize_secret};
use crate::ip_probe::probe_external_ip;
use crate::plain_http::parse_authority;
use crate::upstream::{
    connect_https_proxy_tls, connect_tunnel, parse_http_status, proxy_basic_auth_header,
    read_http_header_end, validate_target_host,
};
use mimic_core::{ProxyConfig, ProxyProtocol, validate_proxy_config};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use url::Url;

const CHECK_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyCheckResult {
    pub ok: bool,
    pub external_ip: Option<String>,
    pub latency_ms: u64,
    pub message: String,
}

pub async fn check_proxy(config: &ProxyConfig, probe_addr: Option<&str>) -> ProxyCheckResult {
    check_proxy_with_options(config, probe_addr, &ProxyBridgeOptions::default()).await
}

pub async fn check_proxy_with_options(
    config: &ProxyConfig,
    probe_addr: Option<&str>,
    options: &ProxyBridgeOptions,
) -> ProxyCheckResult {
    if let Err(err) = validate_proxy_config(config) {
        return ProxyCheckResult {
            ok: false,
            external_ip: None,
            latency_ms: 0,
            message: sanitize_secret(&err.to_string(), config.password.as_deref()),
        };
    }

    let started = Instant::now();
    let outcome =
        tokio::time::timeout(CHECK_TIMEOUT, perform_check(config, probe_addr, options)).await;
    let handshake_ms = started.elapsed().as_millis() as u64;

    match outcome {
        Err(_) => ProxyCheckResult {
            ok: false,
            external_ip: None,
            latency_ms: handshake_ms,
            message: format!(
                "Proxy check timed out after {} ms",
                CHECK_TIMEOUT.as_millis()
            ),
        },
        Ok(Err(err)) => ProxyCheckResult {
            ok: false,
            external_ip: None,
            latency_ms: handshake_ms,
            message: sanitize_secret(&err.to_string(), config.password.as_deref()),
        },
        Ok(Ok(handshake_message)) => {
            if probe_addr.is_some() {
                return ProxyCheckResult {
                    ok: true,
                    external_ip: None,
                    latency_ms: handshake_ms,
                    message: handshake_message,
                };
            }

            let ip_started = Instant::now();
            if let Some(ip) = probe_external_ip(config, options).await {
                let ip_ms = ip_started.elapsed().as_millis() as u64;
                let latency_ms = ip_ms.max(handshake_ms);
                let message = format_ip_message(config, &ip, latency_ms);
                return ProxyCheckResult {
                    ok: true,
                    external_ip: Some(ip),
                    latency_ms,
                    message,
                };
            }

            ProxyCheckResult {
                ok: true,
                external_ip: None,
                latency_ms: handshake_ms,
                message: handshake_message,
            }
        }
    }
}

fn format_ip_message(config: &ProxyConfig, ip: &str, latency_ms: u64) -> String {
    if config.protocol == ProxyProtocol::Direct {
        return format!("Прямое подключение — IP {ip} ({latency_ms} мс)");
    }
    let proto = match config.protocol {
        ProxyProtocol::Direct => "DIRECT",
        ProxyProtocol::Http => "HTTP",
        ProxyProtocol::Https => "HTTPS",
        ProxyProtocol::Socks5 => "SOCKS5",
    };
    format!(
        "{proto} {}:{} — IP {ip} ({latency_ms} мс)",
        config.stripped_host(),
        config.port
    )
}

async fn perform_check(
    config: &ProxyConfig,
    probe_addr: Option<&str>,
    options: &ProxyBridgeOptions,
) -> Result<String, ProxyError> {
    if let Some(raw_probe) = probe_addr {
        let (host, port) = parse_probe_target(raw_probe)?;
        let mut stream = connect_tunnel(config, &host, port, &options.extra_root_certs).await?;
        let _ = stream.shutdown().await;
        return Ok(format!(
            "Connected to {host}:{port} via {}",
            config.protocol.as_str()
        ));
    }

    match config.protocol {
        ProxyProtocol::Direct => Ok("Direct connection configured".to_string()),
        ProxyProtocol::Http => {
            let tcp = TcpStream::connect((config.stripped_host(), config.port)).await?;
            probe_http_connect_auth(tcp, config, "HTTP").await
        }
        ProxyProtocol::Https => {
            let tls = connect_https_proxy_tls(config, &options.extra_root_certs).await?;
            probe_http_connect_auth(tls, config, "HTTPS").await
        }
        ProxyProtocol::Socks5 => check_socks5_handshake(config).await,
    }
}

async fn probe_http_connect_auth<S>(
    mut stream: S,
    config: &ProxyConfig,
    label: &str,
) -> Result<String, ProxyError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut req = String::from("CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n");
    if let Some(auth) = proxy_basic_auth_header(config) {
        req.push_str("Proxy-Authorization: ");
        req.push_str(&auth);
        req.push_str("\r\n");
    }
    req.push_str("\r\n");

    stream.write_all(req.as_bytes()).await?;
    stream.flush().await?;

    let mut buf = Vec::with_capacity(512);
    let header_end = read_http_header_end(&mut stream, &mut buf).await?;
    let status = parse_http_status(&buf[..header_end])?;
    let _ = stream.shutdown().await;

    match status {
        200..300 => Ok(format!(
            "{label} proxy reachable ({}:{})",
            config.stripped_host(),
            config.port
        )),
        401 | 403 | 407 => Err(ProxyError::Upstream(format!(
            "Proxy authentication failed (HTTP {status})"
        ))),
        502..=504 => Ok(format!(
            "{label} proxy reachable (upstream tunnel returned {status})"
        )),
        _ => Err(ProxyError::Upstream(format!(
            "{label} proxy rejected probe with HTTP {status}"
        ))),
    }
}

async fn check_socks5_handshake(config: &ProxyConfig) -> Result<String, ProxyError> {
    let mut tcp = TcpStream::connect((config.stripped_host(), config.port)).await?;
    let has_creds = config.username.is_some() || config.password.is_some();
    let method = if has_creds { 0x02u8 } else { 0x00u8 };

    tcp.write_all(&[0x05, 0x01, method]).await?;
    tcp.flush().await?;

    let mut greeting_reply = [0u8; 2];
    tcp.read_exact(&mut greeting_reply)
        .await
        .map_err(|err| ProxyError::Socks5(format!("socks5 greeting read failed: {err}")))?;

    if greeting_reply[0] != 0x05 {
        return Err(ProxyError::Socks5(format!(
            "unexpected socks version: {}",
            greeting_reply[0]
        )));
    }
    if greeting_reply[1] == 0xFF {
        return Err(ProxyError::Socks5(
            "socks5 proxy rejected authentication method".to_string(),
        ));
    }
    if greeting_reply[1] == 0x02 {
        let user = config.username.as_deref().unwrap_or("").as_bytes();
        let pass = config.password.as_deref().unwrap_or("").as_bytes();
        if user.len() > 255 || pass.len() > 255 {
            return Err(ProxyError::Socks5(
                "socks5 credentials exceed 255 bytes".to_string(),
            ));
        }

        let mut auth_req = Vec::with_capacity(3 + user.len() + pass.len());
        auth_req.push(0x01);
        auth_req.push(user.len() as u8);
        auth_req.extend_from_slice(user);
        auth_req.push(pass.len() as u8);
        auth_req.extend_from_slice(pass);

        tcp.write_all(&auth_req).await?;
        tcp.flush().await?;

        let mut auth_reply = [0u8; 2];
        tcp.read_exact(&mut auth_reply)
            .await
            .map_err(|err| ProxyError::Socks5(format!("socks5 auth read failed: {err}")))?;

        if auth_reply[1] != 0x00 {
            return Err(ProxyError::Socks5(
                "socks5 authentication rejected".to_string(),
            ));
        }
    } else if has_creds {
        return Err(ProxyError::Socks5(
            "socks5 proxy skipped expected username/password auth".to_string(),
        ));
    }

    let _ = tcp.shutdown().await;
    Ok(format!(
        "SOCKS5 proxy handshake OK ({}:{})",
        config.stripped_host(),
        config.port
    ))
}

fn parse_probe_target(raw: &str) -> Result<(String, u16), ProxyError> {
    let trimmed = raw.trim();
    if trimmed.contains("://") {
        let parsed = Url::parse(trimmed)
            .map_err(|err| ProxyError::Protocol(format!("invalid probe url: {err}")))?;
        let raw_host = parsed
            .host_str()
            .ok_or_else(|| ProxyError::Protocol("probe url missing host".to_string()))?;
        let host = validate_target_host(raw_host)?;
        let port = parsed
            .port_or_known_default()
            .ok_or_else(|| ProxyError::Protocol("probe url missing port".to_string()))?;
        return Ok((host, port));
    }
    parse_authority(trimmed, Some(80))
}
