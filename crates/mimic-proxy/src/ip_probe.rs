use crate::bridge::ProxyBridgeOptions;
use crate::tls::{build_client_config, server_name_from_host};
use crate::upstream::{connect_tunnel, parse_http_status, read_http_header_end};
use mimic_core::ProxyConfig;
use std::net::IpAddr;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio_rustls::TlsConnector;

const IP_PROBE_HOST: &str = "api.ipify.org";
const IP_PROBE_PORT: u16 = 443;
const IP_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_IP_BODY_BYTES: usize = 2048;

pub(crate) async fn probe_external_ip(
    config: &ProxyConfig,
    options: &ProxyBridgeOptions,
) -> Option<String> {
    tokio::time::timeout(
        IP_PROBE_TIMEOUT,
        probe_ip_from_endpoint(config, IP_PROBE_HOST, IP_PROBE_PORT, true, options),
    )
    .await
    .ok()
    .flatten()
}

pub async fn probe_ip_from_endpoint(
    config: &ProxyConfig,
    host: &str,
    port: u16,
    use_tls: bool,
    options: &ProxyBridgeOptions,
) -> Option<String> {
    let tunnel = connect_tunnel(config, host, port, &options.extra_root_certs)
        .await
        .ok()?;
    if use_tls {
        let tls_cfg = build_client_config(&options.extra_root_certs, vec![b"http/1.1".to_vec()])
            .ok()?;
        let server_name = server_name_from_host(host).ok()?;
        let mut tls = TlsConnector::from(tls_cfg)
            .connect(server_name, tunnel)
            .await
            .ok()?;
        fetch_ip_over_http1(&mut tls, host).await
    } else {
        let mut stream = tunnel;
        fetch_ip_over_http1(&mut stream, host).await
    }
}

async fn fetch_ip_over_http1<S>(stream: &mut S, host: &str) -> Option<String>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let req = format!(
        "GET / HTTP/1.1\r\n\
         Host: {host}\r\n\
         Accept: text/plain\r\n\
         Connection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await.ok()?;
    stream.flush().await.ok()?;

    let mut buf = Vec::with_capacity(512);
    let header_end = read_http_header_end(stream, &mut buf).await.ok()?;
    let status = parse_http_status(&buf[..header_end]).ok()?;
    if !(200..300).contains(&status) {
        return None;
    }

    let is_chunked = std::str::from_utf8(&buf[..header_end])
        .ok()
        .map(|h| h.to_ascii_lowercase().contains("transfer-encoding: chunked"))
        .unwrap_or(false);

    let mut body = buf[header_end..].to_vec();
    let mut tmp = [0u8; 512];
    while body.len() < MAX_IP_BODY_BYTES {
        match stream.read(&mut tmp).await {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&tmp[..n]),
            Err(_) => break,
        }
    }
    let _ = stream.shutdown().await;

    let raw_body = std::str::from_utf8(&body).ok()?;
    extract_ip_from_body(raw_body, is_chunked)
}

fn extract_ip_from_body(raw_body: &str, is_chunked: bool) -> Option<String> {
    if is_chunked {
        for line in raw_body.lines() {
            let trimmed = line.trim();
            if let Ok(ip) = trimmed.parse::<IpAddr>() {
                return Some(ip.to_string());
            }
        }
        return None;
    }

    let candidate = raw_body.trim();
    if let Ok(ip) = candidate.parse::<IpAddr>() {
        return Some(ip.to_string());
    }
    None
}
