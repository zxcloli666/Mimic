use crate::command_builder::{LaunchSpec, build_launch_spec_with_cdp};
use crate::error::LaunchError;
use crate::process_util::terminate_pid_gracefully;
use crate::profile_prefs::{
    mark_profile_clean_exit, prepare_profile_sandbox, terminate_child_gracefully,
};
use crate::runtime::{ManagedBinary, RuntimeKind, effective_tls_mitm};
use crate::session_registry::{SessionRecord, SessionRegistry};
use chrono::Utc;
use mimic_core::{Profile, ProfileId, ProfilePaths};
use mimic_fingerprint::{HeaderProfile, write_chromium_bundle_with_vault};
use mimic_proxy::{ProfileProxyBridge, ProxyBridgeOptions};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultBridgeEndpoint {
    pub base_url: String,
    pub token: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchOptions {
    pub enable_cdp: bool,
    pub vault_bridge: Option<VaultBridgeEndpoint>,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self {
            enable_cdp: true,
            vault_bridge: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub profile_id: ProfileId,
    pub pid: u32,
    #[serde(default)]
    pub owner_pid: u32,
    pub proxy_port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cdp_port: Option<u16>,
    pub runtime: RuntimeKind,
    pub binary_path: PathBuf,
    pub started_at: i64,
    #[serde(default)]
    pub attached: bool,
}

pub(crate) struct RunningSession {
    pub(crate) child: Child,
    pub(crate) bridge: ProfileProxyBridge,
    pub(crate) browser_data_dir: PathBuf,
    pub(crate) info: SessionInfo,
}

pub(crate) async fn spawn_profile_session(
    profile: &Profile,
    paths: &ProfilePaths,
    start_url: Option<&str>,
    binary: &ManagedBinary,
    options: &LaunchOptions,
) -> Result<RunningSession, LaunchError> {
    if !binary.binary_path.is_file() {
        return Err(LaunchError::InvalidBinary(format!(
            "managed browser binary missing: {}",
            binary.binary_path.display()
        )));
    }

    paths.ensure_dirs()?;
    prepare_profile_sandbox(paths, &profile.name)?;

    let mut bridge_config = profile.proxy.clone();
    bridge_config.tls_mitm = effective_tls_mitm(profile);

    let normalizer = Arc::new(HeaderProfile::from_fingerprint(&profile.fingerprint));
    let bridge =
        ProfileProxyBridge::spawn(bridge_config, normalizer, ProxyBridgeOptions::default()).await?;
    let proxy_port = bridge.local_port();

    let vault_cfg = options
        .vault_bridge
        .as_ref()
        .map(|v| (v.base_url.as_str(), v.token.as_str()));
    if let Err(err) = write_chromium_bundle_with_vault(
        paths,
        &profile.fingerprint,
        profile.id.as_str(),
        vault_cfg,
    ) {
        bridge.shutdown().await;
        return Err(err.into());
    }

    let (cdp_listener, cdp_port) = if options.enable_cdp {
        match reserve_cdp_port() {
            Ok((listener, port)) => (Some(listener), Some(port)),
            Err(err) => {
                bridge.shutdown().await;
                return Err(err.into());
            }
        }
    } else {
        (None, None)
    };

    let spec =
        build_launch_spec_with_cdp(profile, paths, binary, proxy_port, None, start_url, cdp_port);

    let child = match spawn_launch_spec(&spec, cdp_listener) {
        Ok(child) => child,
        Err(err) => {
            bridge.shutdown().await;
            return Err(err.into());
        }
    };

    let info = SessionInfo {
        profile_id: profile.id.clone(),
        pid: child.id(),
        owner_pid: std::process::id(),
        proxy_port,
        cdp_port,
        runtime: spec.runtime,
        binary_path: binary.binary_path.clone(),
        started_at: Utc::now().timestamp(),
        attached: false,
    };

    Ok(RunningSession {
        child,
        bridge,
        browser_data_dir: paths.browser_data_dir.clone(),
        info,
    })
}

fn reserve_cdp_port() -> Result<(TcpListener, u16), std::io::Error> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    Ok((listener, port))
}

fn spawn_launch_spec(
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

pub(crate) fn stop_session_sync(mut session: RunningSession, registry: &SessionRegistry) {
    let profile_id = session.info.profile_id.clone();
    let pid = session.info.pid;
    terminate_child_gracefully(&mut session.child);
    mark_profile_clean_exit(&session.browser_data_dir);
    drop(session.bridge);
    registry.remove_if_pid(&profile_id, pid);
}

pub(crate) async fn stop_session_async(session: RunningSession, registry: &SessionRegistry) {
    let profile_id = session.info.profile_id.clone();
    let pid = session.info.pid;
    let mut child = session.child;
    let browser_data_dir = session.browser_data_dir;
    let _ = tokio::task::spawn_blocking(move || {
        terminate_child_gracefully(&mut child);
        mark_profile_clean_exit(&browser_data_dir);
    })
    .await;
    session.bridge.shutdown().await;
    registry.remove_if_pid(&profile_id, pid);
}

pub(crate) fn stop_external_session_sync(
    data_root: &Path,
    record: &SessionRecord,
    registry: &SessionRegistry,
) {
    terminate_pid_gracefully(record.pid);
    if let Ok(paths) = ProfilePaths::for_profile(data_root, &record.profile_id)
        && paths.browser_data_dir.is_dir()
    {
        mark_profile_clean_exit(&paths.browser_data_dir);
    }
    registry.remove_if_pid(&record.profile_id, record.pid);
}

pub(crate) async fn stop_external_session_async(
    data_root: PathBuf,
    record: SessionRecord,
    registry: SessionRegistry,
) {
    let _ = tokio::task::spawn_blocking(move || {
        stop_external_session_sync(&data_root, &record, &registry);
    })
    .await;
}

pub(crate) fn reap_exited_locked(
    sessions: &mut HashMap<ProfileId, RunningSession>,
    registry: &SessionRegistry,
) {
    sessions.retain(|id, session| {
        let alive = matches!(session.child.try_wait(), Ok(None));
        if !alive {
            registry.remove_if_pid(id, session.info.pid);
        }
        alive
    });
}
