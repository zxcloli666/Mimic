use crate::error::{ProxyError, sanitize_secret};
use crate::tls::{build_client_config, server_name_from_host};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use bytes::{Buf, Bytes};
use mimic_core::{
    ProxyConfig, ProxyProtocol, has_control_chars, strip_ipv6_brackets, validate_proxy_config,
};
use rustls_pki_types::CertificateDer;
use std::io;
use std::net::{IpAddr, Ipv6Addr};
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpStream, lookup_host};
use tokio_rustls::TlsConnector;
use tokio_socks::tcp::Socks5Stream;

const MAX_CONNECT_HEADER_BYTES: usize = 16 * 1024;

pub trait AsyncStream: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncStream for T {}

pub type BoxedStream = Box<dyn AsyncStream>;

pub(crate) struct PrefixedStream<S> {
    inner: S,
    prefix: Bytes,
}

impl<S> PrefixedStream<S> {
    pub(crate) fn new(inner: S, prefix: Bytes) -> Self {
        Self { inner, prefix }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for PrefixedStream<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if !self.prefix.is_empty() {
            let take = buf.remaining().min(self.prefix.len());
            buf.put_slice(&self.prefix[..take]);
            self.prefix.advance(take);
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for PrefixedStream<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

pub(crate) fn validate_target_host(raw: &str) -> Result<String, ProxyError> {
    if has_control_chars(raw) {
        return Err(ProxyError::Protocol(
            "target host contains control characters".to_string(),
        ));
    }
    let clean = strip_ipv6_brackets(raw.trim());
    if clean.is_empty() || clean.chars().any(char::is_whitespace) {
        return Err(ProxyError::Protocol(
            "target host must be non-empty without whitespace".to_string(),
        ));
    }
    Ok(clean.to_string())
}

pub(crate) fn format_authority(host: &str, port: u16) -> String {
    let clean = strip_ipv6_brackets(host.trim());
    if clean.parse::<Ipv6Addr>().is_ok() {
        format!("[{clean}]:{port}")
    } else {
        format!("{clean}:{port}")
    }
}

pub(crate) fn proxy_basic_auth_header(config: &ProxyConfig) -> Option<String> {
    if config.username.is_none() && config.password.is_none() {
        return None;
    }
    let user = config.username.as_deref().unwrap_or("");
    let pass = config.password.as_deref().unwrap_or("");
    let encoded = BASE64.encode(format!("{user}:{pass}").as_bytes());
    Some(format!("Basic {encoded}"))
}

pub(crate) async fn connect_tunnel(
    config: &ProxyConfig,
    target_host: &str,
    target_port: u16,
    extra_roots: &[CertificateDer<'static>],
) -> Result<BoxedStream, ProxyError> {
    validate_proxy_config(config)?;
    let clean_target = validate_target_host(target_host)?;
    if target_port == 0 {
        return Err(ProxyError::Protocol("target port cannot be 0".to_string()));
    }

    match config.protocol {
        ProxyProtocol::Direct => {
            let stream = TcpStream::connect((clean_target.as_str(), target_port)).await?;
            Ok(Box::new(stream))
        }
        ProxyProtocol::Http => {
            let tcp = TcpStream::connect((config.stripped_host(), config.port)).await?;
            http_connect_handshake(tcp, &clean_target, target_port, config).await
        }
        ProxyProtocol::Https => {
            let tls = connect_https_proxy_tls(config, extra_roots).await?;
            http_connect_handshake(tls, &clean_target, target_port, config).await
        }
        ProxyProtocol::Socks5 => {
            connect_socks5(config, &clean_target, target_port).await
        }
    }
}

pub(crate) async fn connect_http_proxy_channel(
    config: &ProxyConfig,
    extra_roots: &[CertificateDer<'static>],
) -> Result<BoxedStream, ProxyError> {
    validate_proxy_config(config)?;
    match config.protocol {
        ProxyProtocol::Http => {
            let tcp = TcpStream::connect((config.stripped_host(), config.port)).await?;
            Ok(Box::new(tcp))
        }
        ProxyProtocol::Https => {
            let tls = connect_https_proxy_tls(config, extra_roots).await?;
            Ok(Box::new(tls))
        }
        ProxyProtocol::Direct | ProxyProtocol::Socks5 => Err(ProxyError::Protocol(
            "proxy channel requested for non-http upstream".to_string(),
        )),
    }
}

pub(crate) async fn connect_https_proxy_tls(
    config: &ProxyConfig,
    extra_roots: &[CertificateDer<'static>],
) -> Result<tokio_rustls::client::TlsStream<TcpStream>, ProxyError> {
    let proxy_host = config.stripped_host();
    let tcp = TcpStream::connect((proxy_host, config.port)).await?;
    let tls_config = build_client_config(extra_roots, vec![b"http/1.1".to_vec()])?;
    let server_name = server_name_from_host(proxy_host)?;
    TlsConnector::from(tls_config)
        .connect(server_name, tcp)
        .await
        .map_err(|err| ProxyError::Tls(format!("https proxy tls handshake failed: {err}")))
}

async fn connect_socks5(
    config: &ProxyConfig,
    target_host: &str,
    target_port: u16,
) -> Result<BoxedStream, ProxyError> {
    let proxy_host = config.stripped_host();
    let proxy_addr = if let Ok(ip) = proxy_host.parse::<IpAddr>() {
        std::net::SocketAddr::new(ip, config.port)
    } else {
        lookup_host((proxy_host, config.port))
            .await?
            .next()
            .ok_or_else(|| {
                ProxyError::Socks5(format!("could not resolve socks5 host '{proxy_host}'"))
            })?
    };

    let target = (target_host, target_port);
    let stream = if config.username.is_some() || config.password.is_some() {
        let user = config.username.as_deref().unwrap_or("");
        let pass = config.password.as_deref().unwrap_or("");
        Socks5Stream::connect_with_password(proxy_addr, target, user, pass)
            .await
            .map_err(|err| {
                let msg = sanitize_secret(
                    &format!("socks5 auth connect failed: {err}"),
                    config.password.as_deref(),
                );
                ProxyError::Socks5(msg)
            })?
    } else {
        Socks5Stream::connect(proxy_addr, target)
            .await
            .map_err(|err| ProxyError::Socks5(format!("socks5 connect failed: {err}")))?
    };

    Ok(Box::new(stream))
}

async fn http_connect_handshake<S>(
    mut stream: S,
    target_host: &str,
    target_port: u16,
    config: &ProxyConfig,
) -> Result<BoxedStream, ProxyError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let authority = format_authority(target_host, target_port);
    let mut request = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if let Some(auth) = proxy_basic_auth_header(config) {
        request.push_str("Proxy-Authorization: ");
        request.push_str(&auth);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");

    stream.write_all(request.as_bytes()).await?;
    stream.flush().await?;

    let mut buf = Vec::with_capacity(512);
    let header_end = read_http_header_end(&mut stream, &mut buf).await?;

    let status = parse_http_status(&buf[..header_end])?;
    if !(200..300).contains(&status) {
        return Err(ProxyError::Upstream(format!(
            "upstream proxy rejected CONNECT with HTTP {status}"
        )));
    }

    if header_end < buf.len() {
        let leftover = Bytes::copy_from_slice(&buf[header_end..]);
        return Ok(Box::new(PrefixedStream::new(stream, leftover)));
    }
    Ok(Box::new(stream))
}

pub(crate) async fn read_http_header_end<S>(
    stream: &mut S,
    buf: &mut Vec<u8>,
) -> Result<usize, ProxyError>
where
    S: AsyncRead + Unpin,
{
    let mut tmp = [0u8; 1024];
    loop {
        if let Some(end) = find_header_end(buf) {
            return Ok(end);
        }
        if buf.len() >= MAX_CONNECT_HEADER_BYTES {
            return Err(ProxyError::Upstream(
                "upstream CONNECT response headers exceeded limit".to_string(),
            ));
        }
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Err(ProxyError::Upstream(
                "upstream closed connection before CONNECT response".to_string(),
            ));
        }
        buf.extend_from_slice(&tmp[..n]);
    }
}

pub(crate) fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|idx| idx + 4)
}

pub(crate) fn parse_http_status(header_bytes: &[u8]) -> Result<u16, ProxyError> {
    let text = std::str::from_utf8(header_bytes)
        .map_err(|_| ProxyError::Upstream("upstream CONNECT response is not UTF-8".to_string()))?;
    let status_line = text
        .lines()
        .next()
        .ok_or_else(|| ProxyError::Upstream("empty CONNECT response".to_string()))?;
    let mut parts = status_line.split_whitespace();
    let version = parts.next().unwrap_or("");
    if !version.starts_with("HTTP/") {
        return Err(ProxyError::Upstream(format!("invalid CONNECT status line: {status_line}")));
    }
    let code_str = parts
        .next()
        .ok_or_else(|| ProxyError::Upstream("missing HTTP status code".to_string()))?;
    code_str
        .parse::<u16>()
        .map_err(|_| ProxyError::Upstream(format!("invalid HTTP status code: {code_str}")))
}
