use crate::ca::ProfileCa;
use crate::error::{ProxyError, sanitize_secret};
use crate::mitm::handle_connect;
use crate::plain_http::{ProxyBody, error_response, handle_plain_http};
use crate::tasks::{BridgeTasks, wait_shutdown};
use crate::tls::build_client_config;
use http::{Method, Request, Response, StatusCode};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use mimic_core::{HttpHeaderNormalizer, ProxyConfig, validate_proxy_config};
use rustls::ClientConfig;
use rustls_pki_types::CertificateDer;
use std::convert::Infallible;
use std::sync::Arc;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinHandle;

#[derive(Debug, Clone, Default)]
pub struct ProxyBridgeOptions {
    pub extra_root_certs: Vec<CertificateDer<'static>>,
}

pub struct ProfileProxyBridge {
    local_port: u16,
    ca: Arc<ProfileCa>,
    shutdown_tx: watch::Sender<bool>,
    tasks: BridgeTasks,
    accept_task: Option<JoinHandle<()>>,
}

impl ProfileProxyBridge {
    pub async fn spawn(
        config: ProxyConfig,
        normalizer: Arc<dyn HttpHeaderNormalizer>,
        options: ProxyBridgeOptions,
    ) -> Result<Self, ProxyError> {
        validate_proxy_config(&config)?;

        let ca = Arc::new(ProfileCa::generate()?);
        let upstream_tls = build_client_config(&options.extra_root_certs, vec![b"http/1.1".to_vec()])?;

        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let local_port = listener.local_addr()?.port();

        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let tasks = BridgeTasks::new(shutdown_rx.clone());

        let state = Arc::new(BridgeState {
            config: Arc::new(config),
            ca: Arc::clone(&ca),
            normalizer,
            upstream_tls,
            extra_roots: Arc::new(options.extra_root_certs),
            tasks: tasks.clone(),
        });

        let accept_task = tokio::spawn(run_accept_loop(listener, state, shutdown_rx));

        Ok(Self {
            local_port,
            ca,
            shutdown_tx,
            tasks,
            accept_task: Some(accept_task),
        })
    }

    pub fn local_port(&self) -> u16 {
        self.local_port
    }

    pub fn spki_sha256_base64(&self) -> String {
        self.ca.spki_sha256_base64()
    }

    pub async fn shutdown(mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(handle) = self.accept_task.take() {
            let _ = handle.await;
        }
        self.tasks.shutdown_all().await;
    }
}

impl Drop for ProfileProxyBridge {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(handle) = self.accept_task.take() {
            handle.abort();
        }
        self.tasks.abort_all();
    }
}

struct BridgeState {
    config: Arc<ProxyConfig>,
    ca: Arc<ProfileCa>,
    normalizer: Arc<dyn HttpHeaderNormalizer>,
    upstream_tls: Arc<ClientConfig>,
    extra_roots: Arc<Vec<CertificateDer<'static>>>,
    tasks: BridgeTasks,
}

async fn run_accept_loop(
    listener: TcpListener,
    state: Arc<BridgeState>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    loop {
        if *shutdown_rx.borrow() {
            break;
        }
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
            }
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, _)) => {
                        let conn_state = Arc::clone(&state);
                        state.tasks.spawn(async move {
                            if let Err(err) = serve_client_connection(stream, conn_state).await {
                                tracing::debug!("bridge client connection ended: {err}");
                            }
                        });
                    }
                    Err(err) => {
                        tracing::warn!("bridge accept error: {err}");
                    }
                }
            }
        }
    }
}

async fn serve_client_connection(
    stream: TcpStream,
    state: Arc<BridgeState>,
) -> Result<(), hyper::Error> {
    let mut shutdown = state.tasks.shutdown_rx();
    let service = service_fn(move |req: Request<Incoming>| {
        let st = Arc::clone(&state);
        async move {
            let resp = dispatch_request(req, st).await;
            Ok::<_, Infallible>(resp)
        }
    });

    let server_fut = hyper::server::conn::http1::Builder::new()
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades();

    tokio::select! {
        _ = wait_shutdown(&mut shutdown) => Ok(()),
        res = server_fut => res,
    }
}

async fn dispatch_request(req: Request<Incoming>, state: Arc<BridgeState>) -> Response<ProxyBody> {
    let result = if req.method() == Method::CONNECT {
        handle_connect(
            req,
            Arc::clone(&state.config),
            Arc::clone(&state.ca),
            Arc::clone(&state.normalizer),
            Arc::clone(&state.upstream_tls),
            Arc::clone(&state.extra_roots),
            state.tasks.clone(),
        )
        .await
    } else {
        handle_plain_http(
            req,
            &state.config,
            state.normalizer.as_ref(),
            &state.extra_roots,
            &state.tasks,
        )
        .await
    };

    match result {
        Ok(resp) => resp,
        Err(err) => {
            let msg = sanitize_secret(
                &format!("proxy error: {err}"),
                state.config.password.as_deref(),
            );
            error_response(StatusCode::BAD_GATEWAY, &msg)
        }
    }
}
