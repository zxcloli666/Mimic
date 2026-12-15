use bytes::Bytes;
use http::{Request, Response, StatusCode};
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use rcgen::{CertificateParams, KeyPair};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, ServerConfig, SignatureScheme};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use std::convert::Infallible;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsAcceptor, TlsConnector};

pub async fn spawn_http_echo_server() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let svc = service_fn(|req: Request<Incoming>| async move {
                    Ok::<_, Infallible>(Response::new(Full::new(Bytes::from(format_echo(&req)))))
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), svc)
                    .await;
            });
        }
    });
    port
}

#[allow(deprecated)]
pub async fn spawn_https_echo_server() -> (u16, CertificateDer<'static>) {
    let key = KeyPair::generate().unwrap();
    let params = CertificateParams::new(vec!["127.0.0.1".to_string()]).unwrap();
    let cert = params.self_signed(&key).unwrap();
    let cert_der = cert.der().clone();
    let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
    let mut tls_cfg = ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![cert_der.clone()], key_der)
    .unwrap();
    tls_cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    let acceptor = TlsAcceptor::from(Arc::new(tls_cfg));

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                if let Ok(tls) = acceptor.accept(stream).await {
                    let svc = service_fn(|req: Request<Incoming>| async move {
                        Ok::<_, Infallible>(Response::new(Full::new(Bytes::from(format_echo(
                            &req,
                        )))))
                    });
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(TokioIo::new(tls), svc)
                        .await;
                }
            });
        }
    });
    (port, cert_der)
}

pub async fn spawn_raw_tcp_echo_server() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 64];
                if let Ok(n) = stream.read(&mut buf).await
                    && n > 0
                {
                    let _ = stream.write_all(&buf[..n]).await;
                }
            });
        }
    });
    port
}

fn format_echo(req: &Request<Incoming>) -> String {
    let mut out = format!("method={}\nuri={}\n", req.method(), req.uri());
    for (k, v) in req.headers() {
        out.push_str(&format!("{}={}\n", k.as_str(), v.to_str().unwrap_or("")));
    }
    out
}

pub async fn send_plain_http_via_bridge(
    bridge_port: u16,
    echo_port: u16,
    path: &str,
    extra_headers: &[(&str, &str)],
) -> (StatusCode, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", bridge_port)).await.unwrap();
    let mut raw = format!(
        "GET http://127.0.0.1:{echo_port}{path} HTTP/1.1\r\nHost: 127.0.0.1:{echo_port}\r\n"
    );
    for (k, v) in extra_headers {
        raw.push_str(&format!("{k}: {v}\r\n"));
    }
    raw.push_str("Connection: close\r\n\r\n");
    stream.write_all(raw.as_bytes()).await.unwrap();

    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).await.unwrap();
    let text = String::from_utf8(resp).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let code = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .and_then(|c| StatusCode::from_u16(c).ok())
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (code, body.to_string())
}

#[allow(deprecated)]
pub async fn fetch_mitm_ca_cert(bridge_port: u16, target_port: u16) -> CertificateDer<'static> {
    let mut conn = TcpStream::connect(("127.0.0.1", bridge_port)).await.unwrap();
    let req = format!(
        "CONNECT 127.0.0.1:{target_port} HTTP/1.1\r\nHost: 127.0.0.1:{target_port}\r\n\r\n"
    );
    conn.write_all(req.as_bytes()).await.unwrap();
    let head = read_http_head(&mut conn).await;
    assert!(head.starts_with("HTTP/1.1 200"), "unexpected head: {head}");

    #[derive(Debug)]
    struct CaptureVerifier(Arc<Mutex<Option<CertificateDer<'static>>>>);
    impl ServerCertVerifier for CaptureVerifier {
        fn verify_server_cert(
            &self,
            _end_entity: &CertificateDer<'_>,
            intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            if let Some(ca) = intermediates.last() {
                *self.0.lock().unwrap() = Some(ca.clone().into_owned());
            }
            Ok(ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }
        fn verify_tls13_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            rustls::crypto::ring::default_provider()
                .signature_verification_algorithms
                .supported_schemes()
        }
    }

    let captured = Arc::new(Mutex::new(None));
    let cfg = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .dangerous()
    .with_custom_certificate_verifier(Arc::new(CaptureVerifier(Arc::clone(&captured))))
    .with_no_client_auth();
    let name = ServerName::IpAddress(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST).into());
    let _ = TlsConnector::from(Arc::new(cfg)).connect(name, conn).await;
    captured.lock().unwrap().take().expect("captured MITM CA cert")
}

#[allow(deprecated)]
pub fn build_tls_client_config(root_cert: CertificateDer<'static>) -> Arc<ClientConfig> {
    let mut store = RootCertStore::empty();
    store.add(root_cert).unwrap();
    let mut cfg = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_root_certificates(store)
    .with_no_client_auth();
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Arc::new(cfg)
}

pub async fn send_https_via_bridge(
    bridge_port: u16,
    target_port: u16,
    client_tls: Arc<ClientConfig>,
    path: &str,
    extra_headers: &[(&str, &str)],
) -> Result<(StatusCode, String), String> {
    let mut conn = TcpStream::connect(("127.0.0.1", bridge_port))
        .await
        .map_err(|e| e.to_string())?;
    let connect = format!(
        "CONNECT 127.0.0.1:{target_port} HTTP/1.1\r\nHost: 127.0.0.1:{target_port}\r\n\r\n"
    );
    conn.write_all(connect.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    let head = read_http_head(&mut conn).await;
    if !head.starts_with("HTTP/1.1 200") {
        return Err(format!("CONNECT failed: {head}"));
    }

    let name = ServerName::IpAddress(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST).into());
    let tls = TlsConnector::from(client_tls)
        .connect(name, conn)
        .await
        .map_err(|e| format!("TLS failed: {e}"))?;
    let (mut sender, h1) = hyper::client::conn::http1::handshake(TokioIo::new(tls))
        .await
        .map_err(|e| format!("h1 handshake failed: {e}"))?;
    tokio::spawn(async move {
        let _ = h1.await;
    });

    let mut builder = Request::builder()
        .uri(path)
        .header("host", format!("127.0.0.1:{target_port}"));
    for (k, v) in extra_headers {
        builder = builder.header(*k, *v);
    }
    let req = builder.body(Empty::<Bytes>::new()).unwrap();
    let resp = sender.send_request(req).await.map_err(|e| e.to_string())?;
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    Ok((status, String::from_utf8(bytes.to_vec()).unwrap()))
}

pub async fn read_http_head(stream: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut byte).await.unwrap();
        assert!(n > 0, "unexpected EOF reading HTTP head");
        buf.push(byte[0]);
    }
    String::from_utf8(buf).unwrap()
}
