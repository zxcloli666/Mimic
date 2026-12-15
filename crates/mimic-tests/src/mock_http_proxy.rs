use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
use http::header::{HOST, HeaderName, PROXY_AUTHENTICATE, PROXY_AUTHORIZATION};
use http::{Method, Request, Response, StatusCode, Uri};
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use rcgen::{CertificateParams, KeyPair};
use rustls::ServerConfig;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use std::convert::Infallible;
use std::str::FromStr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

pub struct MockHttpProxy {
    pub port: u16,
    pub hits: Arc<AtomicUsize>,
    pub plain_uris: Arc<Mutex<Vec<String>>>,
}

type ProxyBody = BoxBody<Bytes, hyper::Error>;

pub async fn spawn_http_auth_server(expected_user: &str, expected_pass: &str) -> MockHttpProxy {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let plain_uris = Arc::new(Mutex::new(Vec::new()));
    let expected_auth = basic_auth_header(expected_user, expected_pass);

    let hits_bg = Arc::clone(&hits);
    let uris_bg = Arc::clone(&plain_uris);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let auth = expected_auth.clone();
            let h = Arc::clone(&hits_bg);
            let u = Arc::clone(&uris_bg);
            tokio::spawn(async move {
                let svc = service_fn(move |req: Request<Incoming>| {
                    serve_http_proxy_req(req, auth.clone(), Arc::clone(&h), Arc::clone(&u))
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), svc)
                    .with_upgrades()
                    .await;
            });
        }
    });

    MockHttpProxy {
        port,
        hits,
        plain_uris,
    }
}

#[allow(deprecated)]
pub async fn spawn_https_auth_server(
    expected_user: &str,
    expected_pass: &str,
) -> (MockHttpProxy, CertificateDer<'static>) {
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
    let hits = Arc::new(AtomicUsize::new(0));
    let plain_uris = Arc::new(Mutex::new(Vec::new()));
    let expected_auth = basic_auth_header(expected_user, expected_pass);

    let hits_bg = Arc::clone(&hits);
    let uris_bg = Arc::clone(&plain_uris);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            let auth = expected_auth.clone();
            let h = Arc::clone(&hits_bg);
            let u = Arc::clone(&uris_bg);
            tokio::spawn(async move {
                if let Ok(tls) = acceptor.accept(stream).await {
                    let svc = service_fn(move |req: Request<Incoming>| {
                        serve_http_proxy_req(req, auth.clone(), Arc::clone(&h), Arc::clone(&u))
                    });
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(TokioIo::new(tls), svc)
                        .with_upgrades()
                        .await;
                }
            });
        }
    });

    (
        MockHttpProxy {
            port,
            hits,
            plain_uris,
        },
        cert_der,
    )
}

fn basic_auth_header(user: &str, pass: &str) -> String {
    format!("Basic {}", STANDARD.encode(format!("{user}:{pass}")))
}

async fn serve_http_proxy_req(
    mut req: Request<Incoming>,
    expected_auth: String,
    hits: Arc<AtomicUsize>,
    plain_uris: Arc<Mutex<Vec<String>>>,
) -> Result<Response<ProxyBody>, Infallible> {
    let provided = req
        .headers()
        .get(PROXY_AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    if provided != Some(expected_auth.as_str()) {
        let resp = Response::builder()
            .status(StatusCode::PROXY_AUTHENTICATION_REQUIRED)
            .header(PROXY_AUTHENTICATE, "Basic realm=\"mock\"")
            .body(full_body("proxy auth required"))
            .unwrap();
        return Ok(resp);
    }

    hits.fetch_add(1, Ordering::SeqCst);

    if req.method() == Method::CONNECT {
        let target = req
            .uri()
            .authority()
            .map(|a| a.as_str().to_string())
            .or_else(|| {
                req.headers()
                    .get(HOST)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string)
            });
        let Some(target) = target else {
            return Ok(status_body(StatusCode::BAD_REQUEST, "missing CONNECT target"));
        };
        let Ok(mut upstream) = TcpStream::connect(&target).await else {
            return Ok(status_body(StatusCode::BAD_GATEWAY, "upstream connect failed"));
        };
        let upgrade = hyper::upgrade::on(req);
        tokio::spawn(async move {
            if let Ok(upgraded) = upgrade.await {
                let mut io = TokioIo::new(upgraded);
                let _ = tokio::io::copy_bidirectional(&mut io, &mut upstream).await;
            }
        });
        return Ok(Response::new(empty_body()));
    }

    plain_uris.lock().unwrap().push(req.uri().to_string());
    let Some(auth) = req.uri().authority().map(|a| a.as_str().to_string()) else {
        return Ok(status_body(StatusCode::BAD_REQUEST, "expected absolute-form URI"));
    };
    let pq = req
        .uri()
        .path_and_query()
        .map(|v| v.as_str())
        .unwrap_or("/")
        .to_string();
    *req.uri_mut() = Uri::from_str(&pq).unwrap();
    req.headers_mut().remove(PROXY_AUTHORIZATION);
    req.headers_mut().remove(HeaderName::from_static("proxy-connection"));

    let Ok(upstream) = TcpStream::connect(&auth).await else {
        return Ok(status_body(StatusCode::BAD_GATEWAY, "origin connect failed"));
    };
    let Ok((mut sender, conn)) = hyper::client::conn::http1::handshake(TokioIo::new(upstream)).await
    else {
        return Ok(status_body(StatusCode::BAD_GATEWAY, "origin handshake failed"));
    };
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let Ok(resp) = sender.send_request(req.map(|b| b.boxed())).await else {
        return Ok(status_body(StatusCode::BAD_GATEWAY, "origin request failed"));
    };
    Ok(resp.map(|b| b.boxed()))
}

fn empty_body() -> ProxyBody {
    Empty::<Bytes>::new().map_err(|n| match n {}).boxed()
}

fn full_body(msg: &str) -> ProxyBody {
    Full::new(Bytes::from(msg.to_string()))
        .map_err(|n| match n {})
        .boxed()
}

fn status_body(code: StatusCode, msg: &str) -> Response<ProxyBody> {
    Response::builder()
        .status(code)
        .body(full_body(msg))
        .unwrap()
}
