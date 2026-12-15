use crate::error::McpError;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const HTTP_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_HTTP_BODY: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CdpTarget {
    pub id: String,
    #[serde(rename = "type", default)]
    pub target_type: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(rename = "webSocketDebuggerUrl", default)]
    pub ws_url: Option<String>,
}

struct ParsedHeaders {
    status: u16,
    content_length: Option<usize>,
    chunked: bool,
}

pub async fn cdp_http_request(
    port: u16,
    method: &str,
    path: &str,
) -> Result<(u16, String), McpError> {
    tokio::time::timeout(HTTP_TIMEOUT, cdp_http_inner(port, method, path))
        .await
        .map_err(|_| McpError::Timeout(format!("CDP HTTP {method} {path} timed out")))?
}

async fn cdp_http_inner(port: u16, method: &str, path: &str) -> Result<(u16, String), McpError> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .map_err(|e| McpError::Cdp(format!("connect 127.0.0.1:{port}: {e}")))?;

    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .await
        .map_err(|e| McpError::Cdp(format!("write HTTP request: {e}")))?;
    stream
        .flush()
        .await
        .map_err(|e| McpError::Cdp(format!("flush HTTP request: {e}")))?;

    let mut raw = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let mut header_end: Option<usize> = None;
    let mut parsed: Option<ParsedHeaders> = None;

    loop {
        if let (Some(h_end), Some(hdr)) = (header_end, parsed.as_ref()) {
            let body_start = h_end + 4;
            let body_bytes = &raw[body_start..];
            if let Some(cl) = hdr.content_length
                && body_bytes.len() >= cl
            {
                let body = String::from_utf8_lossy(&body_bytes[..cl]).into_owned();
                return Ok((hdr.status, body));
            }
            if hdr.chunked
                && let Some(decoded) = try_decode_chunked(body_bytes)?
            {
                let body = String::from_utf8_lossy(&decoded).into_owned();
                return Ok((hdr.status, body));
            }
            if matches!(hdr.status, 204 | 304) {
                return Ok((hdr.status, String::new()));
            }
        }

        let n = stream
            .read(&mut chunk)
            .await
            .map_err(|e| McpError::Cdp(format!("read HTTP response: {e}")))?;
        if n == 0 {
            break;
        }
        if raw.len() + n > MAX_HTTP_BODY {
            return Err(McpError::Cdp("CDP HTTP response exceeded size limit".into()));
        }
        raw.extend_from_slice(&chunk[..n]);

        if header_end.is_none()
            && let Some(pos) = find_header_end(&raw)
        {
            parsed = Some(parse_headers(&raw[..pos])?);
            header_end = Some(pos);
        }
    }

    let Some(h_end) = header_end else {
        return Err(McpError::Cdp("malformed HTTP response from CDP".into()));
    };
    let hdr = parsed.ok_or_else(|| McpError::Cdp("missing HTTP headers from CDP".into()))?;
    let body_bytes = &raw[h_end + 4..];
    let decoded = if hdr.chunked {
        try_decode_chunked(body_bytes)?
            .ok_or_else(|| McpError::Cdp("truncated chunked HTTP body".into()))?
    } else if let Some(cl) = hdr.content_length {
        let take = cl.min(body_bytes.len());
        body_bytes[..take].to_vec()
    } else {
        body_bytes.to_vec()
    };
    Ok((hdr.status, String::from_utf8_lossy(&decoded).into_owned()))
}

fn parse_headers(head_bytes: &[u8]) -> Result<ParsedHeaders, McpError> {
    let head = std::str::from_utf8(head_bytes)
        .map_err(|_| McpError::Cdp("non-UTF8 HTTP headers from CDP".into()))?;
    let mut lines = head.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| McpError::Cdp("empty HTTP response from CDP".into()))?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| McpError::Cdp(format!("invalid HTTP status line: {status_line}")))?;

    let mut content_length = None;
    let mut chunked = false;
    for line in lines {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        if k.trim().eq_ignore_ascii_case("content-length") {
            content_length = v.trim().parse::<usize>().ok();
        } else if k.trim().eq_ignore_ascii_case("transfer-encoding")
            && v.to_ascii_lowercase().contains("chunked")
        {
            chunked = true;
        }
    }

    Ok(ParsedHeaders {
        status,
        content_length,
        chunked,
    })
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn try_decode_chunked(mut input: &[u8]) -> Result<Option<Vec<u8>>, McpError> {
    let mut out = Vec::new();
    loop {
        let Some(pos) = input.windows(2).position(|w| w == b"\r\n") else {
            return Ok(None);
        };
        let size_str = std::str::from_utf8(&input[..pos])
            .map_err(|_| McpError::Cdp("invalid chunk size encoding".into()))?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size = usize::from_str_radix(size_str, 16)
            .map_err(|_| McpError::Cdp(format!("invalid hex chunk size: {size_str}")))?;
        input = &input[pos + 2..];
        if size == 0 {
            return if input.starts_with(b"\r\n") || input.windows(4).any(|w| w == b"\r\n\r\n") {
                Ok(Some(out))
            } else {
                Ok(None)
            };
        }
        if input.len() < size + 2 {
            return Ok(None);
        }
        out.extend_from_slice(&input[..size]);
        input = &input[size + 2..];
    }
}

pub fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity(((data.len() + 9 + 63) / 64) * 64);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            let b = &block[i * 4..i * 4 + 4];
            w[i] = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (idx, word) in [h0, h1, h2, h3, h4].into_iter().enumerate() {
        out[idx * 4..idx * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub async fn fetch_targets(port: u16) -> Result<Vec<CdpTarget>, McpError> {
    let (status, body) = cdp_http_request(port, "GET", "/json/list").await?;
    if !(200..300).contains(&status) {
        return Err(McpError::Cdp(format!(
            "CDP /json/list returned HTTP {status}"
        )));
    }
    serde_json::from_str(&body)
        .map_err(|e| McpError::Cdp(format!("parse /json/list: {e}")))
}

pub fn encode_query_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b':' | b'/' | b'?')
        {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
