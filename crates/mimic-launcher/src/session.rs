use crate::command_builder::LaunchSpec;
use crate::profile_prefs::{mark_profile_clean_exit, terminate_child_gracefully};
use crate::runtime::RuntimeKind;
use mimic_core::ProfileId;
use mimic_proxy::ProfileProxyBridge;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LaunchOptions {
    pub enable_cdp: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub profile_id: ProfileId,
    pub pid: u32,
    pub proxy_port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cdp_port: Option<u16>,
    pub runtime: RuntimeKind,
    pub binary_path: PathBuf,
    pub started_at: i64,
}

pub(crate) struct RunningSession {
    pub(crate) child: Child,
    pub(crate) bridge: ProfileProxyBridge,
    pub(crate) browser_data_dir: PathBuf,
    pub(crate) info: SessionInfo,
}

pub(crate) fn reserve_cdp_port() -> Result<(TcpListener, u16), std::io::Error> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    Ok((listener, port))
}

pub(crate) fn spawn_launch_spec(
    spec: &LaunchSpec,
    cdp_listener: Option<TcpListener>,
) -> Result<Child, std::io::Error> {
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .current_dir(&spec.working_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (key, val) in &spec.env {
        cmd.env(key, val);
    }
    drop(cdp_listener);
    cmd.spawn()
}

pub(crate) fn stop_session_sync(mut session: RunningSession) {
    terminate_child_gracefully(&mut session.child);
    mark_profile_clean_exit(&session.browser_data_dir);
    drop(session.bridge);
}

pub(crate) async fn stop_session_async(session: RunningSession) {
    let mut child = session.child;
    let browser_data_dir = session.browser_data_dir;
    let _ = tokio::task::spawn_blocking(move || {
        terminate_child_gracefully(&mut child);
        mark_profile_clean_exit(&browser_data_dir);
    })
    .await;
    session.bridge.shutdown().await;
}

pub(crate) fn reap_exited_locked(sessions: &mut HashMap<ProfileId, RunningSession>) {
    sessions.retain(|_, session| matches!(session.child.try_wait(), Ok(None)));
}
