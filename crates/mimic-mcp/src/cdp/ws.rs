use crate::cdp::http::sha1_digest;
use crate::error::McpError;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use url::Url;
use uuid::Uuid;

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;
const OP_CONT: u8 = 0x0;
const OP_TEXT: u8 = 0x1;
const OP_BINARY: u8 = 0x2;
const OP_CLOSE: u8 = 0x8;
const OP_PING: u8 = 0x9;
const OP_PONG: u8 = 0xA;

pub struct WsClient {
    stream: BufReader<TcpStream>,
}

impl WsClient {
    pub async fn connect(ws_url: &str) -> Result<Self, McpError> {
        let parsed = Url::parse(ws_url)
            .map_err(|e| McpError::WebSocket(format!("invalid ws url {ws_url}: {e}")))?;
        if parsed.scheme() != "ws" {
            return Err(McpError::WebSocket(format!(
                "only ws:// loopback URLs are supported, got {}",
                parsed.scheme()
            )));
        }
        let host = parsed
            .host_str()
            .ok_or_else(|| McpError::WebSocket("ws url missing host".into()))?;
        if !matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]") {
            return Err(McpError::WebSocket(format!("refusing non-loopback ws host: {host}")));
        }
        let port = parsed.port().unwrap_or(80);
        let path = match parsed.query() {
            Some(q) => format!("{}?{q}", parsed.path()),
            None => parsed.path().to_string(),
        };

        let tcp = TcpStream::connect((host, port))
            .await
            .map_err(|e| McpError::WebSocket(format!("connect {host}:{port}: {e}")))?;
        let mut stream = BufReader::new(tcp);

        let key = STANDARD.encode(Uuid::new_v4().as_bytes());
        let expected_accept = compute_accept(&key);
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nUpgrade: websocket\r\n\
             Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream
            .get_mut()
            .write_all(req.as_bytes())
            .await
            .map_err(|e| McpError::WebSocket(format!("write handshake: {e}")))?;
        stream
            .get_mut()
            .flush()
            .await
            .map_err(|e| McpError::WebSocket(format!("flush handshake: {e}")))?;

        verify_handshake_response(&mut stream, &expected_accept).await?;
        Ok(Self { stream })
    }

    pub async fn send_text(&mut self, text: &str) -> Result<(), McpError> {
        self.write_frame(OP_TEXT, text.as_bytes()).await
    }

    pub async fn close(&mut self) -> Result<(), McpError> {
        let _ = self.write_frame(OP_CLOSE, &[]).await;
        let _ = self.stream.get_mut().shutdown().await;
        Ok(())
    }

    pub async fn wait_readable(&mut self) -> Result<(), McpError> {
        if !self.stream.buffer().is_empty() {
            return Ok(());
        }
        self.stream
            .get_ref()
            .readable()
            .await
            .map_err(|e| McpError::WebSocket(format!("wait readable: {e}")))
    }

    pub async fn recv_text(&mut self) -> Result<Option<String>, McpError> {
        let mut message = Vec::new();
        let mut collecting = false;

        loop {
            let (fin, opcode, payload) = self.read_frame().await?;
            match opcode {
                OP_PING => self.write_frame(OP_PONG, &payload).await?,
                OP_PONG => {}
                OP_CLOSE => {
                    let _ = self.write_frame(OP_CLOSE, &[]).await;
                    return Ok(None);
                }
                OP_TEXT | OP_BINARY => {
                    if collecting {
                        return Err(McpError::WebSocket(
                            "unexpected data frame while reading fragmented message".into(),
                        ));
                    }
                    message = payload;
                    if fin {
                        return decode_utf8(message).map(Some);
                    }
                    collecting = true;
                }
                OP_CONT => {
                    if !collecting {
                        return Err(McpError::WebSocket("unexpected continuation frame".into()));
                    }
                    if message.len() + payload.len() > MAX_FRAME_BYTES {
                        return Err(McpError::WebSocket("message exceeds 64 MiB limit".into()));
                    }
                    message.extend_from_slice(&payload);
                    if fin {
                        return decode_utf8(message).map(Some);
                    }
                }
                other => {
                    return Err(McpError::WebSocket(format!("unsupported opcode: {other}")));
                }
            }
        }
    }

    async fn write_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), McpError> {
        let mask_uuid = Uuid::new_v4();
        let mask = &mask_uuid.as_bytes()[..4];
        let mut frame = Vec::with_capacity(14 + payload.len());
        frame.push(0x80 | (opcode & 0x0F));

        let len = payload.len();
        if len < 126 {
            frame.push(0x80 | (len as u8));
        } else if len <= u16::MAX as usize {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(len as u64).to_be_bytes());
        }

        frame.extend_from_slice(mask);
        for (idx, &byte) in payload.iter().enumerate() {
            frame.push(byte ^ mask[idx & 3]);
        }

        self.stream
            .get_mut()
            .write_all(&frame)
            .await
            .map_err(|e| McpError::WebSocket(format!("write frame: {e}")))?;
        self.stream
            .get_mut()
            .flush()
            .await
            .map_err(|e| McpError::WebSocket(format!("flush frame: {e}")))?;
        Ok(())
    }

    async fn read_frame(&mut self) -> Result<(bool, u8, Vec<u8>), McpError> {
        let mut head = [0u8; 2];
        self.stream
            .read_exact(&mut head)
            .await
            .map_err(|e| McpError::WebSocket(format!("read frame header: {e}")))?;

        let fin = (head[0] & 0x80) != 0;
        let opcode = head[0] & 0x0F;
        let masked = (head[1] & 0x80) != 0;
        let len7 = head[1] & 0x7F;

        let payload_len: usize = match len7 {
            0..=125 => len7 as usize,
            126 => {
                let mut ext = [0u8; 2];
                self.stream
                    .read_exact(&mut ext)
                    .await
                    .map_err(|e| McpError::WebSocket(format!("read 16-bit len: {e}")))?;
                u16::from_be_bytes(ext) as usize
            }
            _ => {
                let mut ext = [0u8; 8];
                self.stream
                    .read_exact(&mut ext)
                    .await
                    .map_err(|e| McpError::WebSocket(format!("read 64-bit len: {e}")))?;
                usize::try_from(u64::from_be_bytes(ext))
                    .map_err(|_| McpError::WebSocket("frame length overflow".into()))?
            }
        };
        if payload_len > MAX_FRAME_BYTES {
            return Err(McpError::WebSocket(format!("frame too large: {payload_len}")));
        }

        let mask = if masked {
            let mut m = [0u8; 4];
            self.stream
                .read_exact(&mut m)
                .await
                .map_err(|e| McpError::WebSocket(format!("read mask: {e}")))?;
            Some(m)
        } else {
            None
        };

        let mut payload = vec![0u8; payload_len];
        if payload_len > 0 {
            self.stream
                .read_exact(&mut payload)
                .await
                .map_err(|e| McpError::WebSocket(format!("read payload: {e}")))?;
        }
        if let Some(m) = mask {
            for (idx, byte) in payload.iter_mut().enumerate() {
                *byte ^= m[idx & 3];
            }
        }
        Ok((fin, opcode, payload))
    }
}

pub fn compute_accept(key: &str) -> String {
    let mut buf = Vec::with_capacity(key.len() + WS_GUID.len());
    buf.extend_from_slice(key.as_bytes());
    buf.extend_from_slice(WS_GUID.as_bytes());
    STANDARD.encode(sha1_digest(&buf))
}

fn decode_utf8(bytes: Vec<u8>) -> Result<String, McpError> {
    String::from_utf8(bytes).map_err(|e| McpError::WebSocket(format!("invalid utf-8 frame: {e}")))
}

async fn verify_handshake_response(
    stream: &mut BufReader<TcpStream>,
    expected_accept: &str,
) -> Result<(), McpError> {
    let mut status_line = String::new();
    stream
        .read_line(&mut status_line)
        .await
        .map_err(|e| McpError::WebSocket(format!("read handshake status: {e}")))?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    if status != 101 {
        return Err(McpError::WebSocket(format!(
            "handshake rejected: {}",
            status_line.trim()
        )));
    }

    let mut accept_header: Option<String> = None;
    loop {
        let mut line = String::new();
        let n = stream
            .read_line(&mut line)
            .await
            .map_err(|e| McpError::WebSocket(format!("read handshake header: {e}")))?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("sec-websocket-accept")
        {
            accept_header = Some(v.trim().to_string());
        }
    }

    match accept_header {
        Some(actual) if actual == expected_accept => Ok(()),
        Some(actual) => Err(McpError::WebSocket(format!(
            "Sec-WebSocket-Accept mismatch: expected {expected_accept}, got {actual}"
        ))),
        None => Err(McpError::WebSocket("missing Sec-WebSocket-Accept".into())),
    }
}
