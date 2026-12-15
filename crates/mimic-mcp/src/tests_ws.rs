use crate::cdp::client::CdpConnection;
use crate::cdp::http::cdp_http_request;
use crate::cdp::ws::{WsClient, compute_accept};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

async fn server_handshake(stream: &mut BufReader<TcpStream>) -> String {
    let mut key = String::new();
    loop {
        let mut line = String::new();
        let n = stream.read_line(&mut line).await.expect("read header");
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("sec-websocket-key")
        {
            key = v.trim().to_string();
        }
    }
    let accept = compute_accept(&key);
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    stream
        .get_mut()
        .write_all(resp.as_bytes())
        .await
        .expect("write 101");
    stream.get_mut().flush().await.expect("flush 101");
    key
}

async fn server_read_masked_frame(stream: &mut BufReader<TcpStream>) -> (u8, Vec<u8>) {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).await.expect("read head");
    let opcode = head[0] & 0x0F;
    assert_ne!(head[1] & 0x80, 0, "client frames must be masked");
    let len7 = head[1] & 0x7F;
    let len: usize = match len7 {
        0..=125 => len7 as usize,
        126 => {
            let mut b = [0u8; 2];
            stream.read_exact(&mut b).await.expect("read len16");
            u16::from_be_bytes(b) as usize
        }
        _ => {
            let mut b = [0u8; 8];
            stream.read_exact(&mut b).await.expect("read len64");
            u64::from_be_bytes(b) as usize
        }
    };
    let mut mask = [0u8; 4];
    stream.read_exact(&mut mask).await.expect("read mask");
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload).await.expect("read payload");
    for (idx, b) in payload.iter_mut().enumerate() {
        *b ^= mask[idx & 3];
    }
    (opcode, payload)
}

async fn server_write_frame(stream: &mut BufReader<TcpStream>, fin: bool, opcode: u8, data: &[u8]) {
    let mut frame = Vec::new();
    frame.push((if fin { 0x80 } else { 0x00 }) | (opcode & 0x0F));
    if data.len() < 126 {
        frame.push(data.len() as u8);
    } else {
        frame.push(126);
        frame.extend_from_slice(&(data.len() as u16).to_be_bytes());
    }
    frame.extend_from_slice(data);
    stream.get_mut().write_all(&frame).await.expect("write");
    stream.get_mut().flush().await.expect("flush");
}

#[test]
fn rfc6455_accept_vector_matches() {
    assert_eq!(
        compute_accept("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
}

#[tokio::test]
async fn rejects_non_loopback_ws_url() {
    let err = WsClient::connect("ws://example.com:9222/devtools/page/1")
        .await
        .err()
        .expect("should reject non-loopback");
    assert!(err.to_string().contains("non-loopback"));
}

#[tokio::test]
async fn ws_client_handles_masking_fragmentation_ping_and_close() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();

    let server_task = tokio::spawn(async move {
        let (sock, _) = listener.accept().await.expect("accept");
        let mut stream = BufReader::new(sock);
        let key = server_handshake(&mut stream).await;
        assert!(!key.is_empty());

        let (op, payload) = server_read_masked_frame(&mut stream).await;
        assert_eq!(op, 0x1);
        let msg = String::from_utf8(payload).expect("utf8");
        assert_eq!(msg.len(), 300);

        server_write_frame(&mut stream, false, 0x1, b"hello ").await;
        server_write_frame(&mut stream, true, 0x9, b"hb42").await;
        let (pong_op, pong_payload) = server_read_masked_frame(&mut stream).await;
        assert_eq!(pong_op, 0xA);
        assert_eq!(pong_payload, b"hb42");

        server_write_frame(&mut stream, true, 0x0, b"world!").await;
        server_write_frame(&mut stream, true, 0x8, &[]).await;
    });

    let mut client = WsClient::connect(&format!("ws://127.0.0.1:{port}/devtools/page/1"))
        .await
        .expect("connect");
    let long_msg = "x".repeat(300);
    client.send_text(&long_msg).await.expect("send");

    let text = client.recv_text().await.expect("recv");
    assert_eq!(text.as_deref(), Some("hello world!"));

    let closed = client.recv_text().await.expect("close recv");
    assert_eq!(closed, None);

    server_task.await.expect("server join");
}

#[tokio::test]
async fn cdp_connection_ignores_events_and_returns_matching_reply() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();

    let server_task = tokio::spawn(async move {
        let (sock, _) = listener.accept().await.expect("accept");
        let mut stream = BufReader::new(sock);
        server_handshake(&mut stream).await;

        let (_, req_bytes) = server_read_masked_frame(&mut stream).await;
        let req: serde_json::Value = serde_json::from_slice(&req_bytes).expect("json");
        assert_eq!(req["id"], 1);
        assert_eq!(req["method"], "Runtime.evaluate");

        let event = json!({ "method": "Page.frameNavigated", "params": {} }).to_string();
        server_write_frame(&mut stream, true, 0x1, event.as_bytes()).await;

        let reply = json!({
            "id": 1,
            "result": { "result": { "type": "number", "value": 42 } }
        })
        .to_string();
        server_write_frame(&mut stream, true, 0x1, reply.as_bytes()).await;

        let (_, req2_bytes) = server_read_masked_frame(&mut stream).await;
        let req2: serde_json::Value = serde_json::from_slice(&req2_bytes).expect("json2");
        assert_eq!(req2["id"], 2);
        let err_reply = json!({
            "id": 2,
            "error": { "code": -32000, "message": "Target closed" }
        })
        .to_string();
        server_write_frame(&mut stream, true, 0x1, err_reply.as_bytes()).await;
    });

    let mut conn = CdpConnection::connect(&format!("ws://127.0.0.1:{port}/devtools/page/test"))
        .await
        .expect("cdp connect");
    let res = conn
        .send("Runtime.evaluate", json!({ "expression": "21 * 2" }))
        .await
        .expect("eval ok");
    assert_eq!(res["result"]["value"], 42);

    let err = conn
        .send("Page.navigate", json!({ "url": "https://example.com" }))
        .await
        .expect_err("expected error");
    assert!(err.to_string().contains("Target closed"));

    conn.close().await;
    server_task.await.expect("server join");
}

#[tokio::test]
async fn cdp_http_returns_immediately_on_keep_alive_content_length_and_chunked() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();

    let server_task = tokio::spawn(async move {
        let (mut sock1, _) = listener.accept().await.expect("accept 1");
        let mut req_buf = [0u8; 512];
        let _ = sock1.read(&mut req_buf).await;
        let body = r#"[{"id":"t1","type":"page","url":"about:blank"}]"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        sock1.write_all(resp.as_bytes()).await.expect("write 1");
        sock1.flush().await.expect("flush 1");

        let (mut sock2, _) = listener.accept().await.expect("accept 2");
        let _ = sock2.read(&mut req_buf).await;
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n";
        sock2.write_all(chunked.as_bytes()).await.expect("write 2");
        sock2.flush().await.expect("flush 2");

        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        drop((sock1, sock2));
    });

    let (status1, body1) = cdp_http_request(port, "GET", "/json/list")
        .await
        .expect("keep-alive content-length");
    assert_eq!(status1, 200);
    assert!(body1.contains("\"id\":\"t1\""));

    let (status2, body2) = cdp_http_request(port, "GET", "/json/version")
        .await
        .expect("keep-alive chunked");
    assert_eq!(status2, 200);
    assert_eq!(body2, "hello");

    server_task.await.expect("server join");
}

#[tokio::test]
async fn dialog_session_reuses_page_enabled_ws_and_drains_events() {
    use crate::cdp::dialog::DialogSession;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();

    let server_task = tokio::spawn(async move {
        let (sock, _) = listener.accept().await.expect("accept");
        let mut stream = BufReader::new(sock);
        server_handshake(&mut stream).await;

        let (_, req1_bytes) = server_read_masked_frame(&mut stream).await;
        let req1: serde_json::Value = serde_json::from_slice(&req1_bytes).expect("page.enable");
        assert_eq!(req1["method"], "Page.enable");
        let rep1 = json!({ "id": req1["id"], "result": {} }).to_string();
        server_write_frame(&mut stream, true, 0x1, rep1.as_bytes()).await;

        let evt = json!({
            "method": "Page.javascriptDialogOpening",
            "params": { "message": "Enter name", "type": "prompt" }
        })
        .to_string();
        server_write_frame(&mut stream, true, 0x1, evt.as_bytes()).await;

        let (_, req2_bytes) = server_read_masked_frame(&mut stream).await;
        let req2: serde_json::Value = serde_json::from_slice(&req2_bytes).expect("handle dialog");
        assert_eq!(req2["method"], "Page.handleJavaScriptDialog");
        assert_eq!(req2["params"]["accept"], true);
        assert_eq!(req2["params"]["promptText"], "FROM_KEEP");
        let rep2 = json!({ "id": req2["id"], "result": {} }).to_string();
        server_write_frame(&mut stream, true, 0x1, rep2.as_bytes()).await;
    });

    let ws_url = format!("ws://127.0.0.1:{port}/devtools/page/dialog-test");
    let session = DialogSession::connect("t-1".to_string(), ws_url)
        .await
        .expect("dialog session connect");

    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let res = session
        .sender()
        .handle(true, Some("FROM_KEEP"))
        .await
        .expect("handle dialog");
    assert_eq!(res["handled"], true);
    assert_eq!(res["prompt_text"], "FROM_KEEP");

    drop(session);
    server_task.await.expect("server join");
}
