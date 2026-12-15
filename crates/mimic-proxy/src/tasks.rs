use std::future::Future;
use std::io;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::watch;
use tokio::task::JoinSet;

#[derive(Clone)]
pub(crate) struct BridgeTasks {
    shutdown: watch::Receiver<bool>,
    join_set: Arc<Mutex<JoinSet<()>>>,
}

impl BridgeTasks {
    pub(crate) fn new(shutdown: watch::Receiver<bool>) -> Self {
        Self {
            shutdown,
            join_set: Arc::new(Mutex::new(JoinSet::new())),
        }
    }

    pub(crate) fn shutdown_rx(&self) -> watch::Receiver<bool> {
        self.shutdown.clone()
    }

    pub(crate) fn is_shutdown(&self) -> bool {
        *self.shutdown.borrow()
    }

    pub(crate) fn spawn<F>(&self, fut: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        if self.is_shutdown() {
            return;
        }
        if let Ok(mut set) = self.join_set.lock() {
            while set.try_join_next().is_some() {}
            set.spawn(fut);
        }
    }

    pub(crate) fn abort_all(&self) {
        if let Ok(mut set) = self.join_set.lock() {
            set.abort_all();
        }
    }

    pub(crate) async fn shutdown_all(&self) {
        let mut drained = {
            let Ok(mut set) = self.join_set.lock() else {
                return;
            };
            std::mem::take(&mut *set)
        };
        drained.shutdown().await;
    }
}

pub(crate) async fn wait_shutdown(rx: &mut watch::Receiver<bool>) {
    if *rx.borrow() {
        return;
    }
    while rx.changed().await.is_ok() {
        if *rx.borrow() {
            return;
        }
    }
}

pub(crate) async fn copy_bidirectional_until_shutdown<A, B>(
    a: &mut A,
    b: &mut B,
    mut shutdown: watch::Receiver<bool>,
) -> io::Result<()>
where
    A: AsyncRead + AsyncWrite + Unpin + ?Sized,
    B: AsyncRead + AsyncWrite + Unpin + ?Sized,
{
    tokio::select! {
        _ = wait_shutdown(&mut shutdown) => Ok(()),
        res = tokio::io::copy_bidirectional(a, b) => res.map(|_| ()),
    }
}
