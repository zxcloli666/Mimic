use crate::command_builder::build_launch_spec_with_cdp;
use crate::error::LaunchError;
use crate::profile_prefs::{prepare_profile_sandbox, terminate_child_gracefully};
use crate::runtime::{ManagedBinary, RuntimeManager, effective_tls_mitm};
use crate::session::{
    RunningSession, reap_exited_locked, reserve_cdp_port, spawn_launch_spec, stop_session_async,
    stop_session_sync,
};
use chrono::Utc;
use mimic_core::{Profile, ProfileId, ProfilePaths, validate_profile};
use mimic_fingerprint::{HeaderProfile, write_chromium_bundle};
use mimic_proxy::{ProfileProxyBridge, ProxyBridgeOptions};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub use crate::session::{LaunchOptions, SessionInfo};

pub struct LaunchManager {
    runtime: RuntimeManager,
    sessions: Mutex<HashMap<ProfileId, RunningSession>>,
}

impl LaunchManager {
    pub fn new(data_root: PathBuf) -> Self {
        Self::with_runtime(RuntimeManager::new(data_root))
    }

    pub fn with_runtime(runtime: RuntimeManager) -> Self {
        Self {
            runtime,
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub fn runtime(&self) -> &RuntimeManager {
        &self.runtime
    }

    pub async fn launch_profile(
        &self,
        profile: &Profile,
        paths: &ProfilePaths,
        start_url: Option<&str>,
    ) -> Result<SessionInfo, LaunchError> {
        self.launch_profile_with_options(profile, paths, start_url, LaunchOptions::default())
            .await
    }

    pub async fn launch_profile_with_options(
        &self,
        profile: &Profile,
        paths: &ProfilePaths,
        start_url: Option<&str>,
        options: LaunchOptions,
    ) -> Result<SessionInfo, LaunchError> {
        let binary = self.runtime.managed_binary().ok_or_else(|| {
            LaunchError::RuntimeNotInstalled(format!(
                "install managed browser into {} before launching profiles",
                self.runtime.managed_runtime_dir().display()
            ))
        })?;
        self.launch_profile_with_binary_options(profile, paths, start_url, &binary, options)
            .await
    }

    pub async fn launch_profile_auto_install(
        &self,
        profile: &Profile,
        paths: &ProfilePaths,
        start_url: Option<&str>,
    ) -> Result<SessionInfo, LaunchError> {
        let binary = self.runtime.ensure_installed().await?;
        self.launch_profile_with_binary(profile, paths, start_url, &binary)
            .await
    }

    pub async fn launch_profile_with_binary(
        &self,
        profile: &Profile,
        paths: &ProfilePaths,
        start_url: Option<&str>,
        binary: &ManagedBinary,
    ) -> Result<SessionInfo, LaunchError> {
        self.launch_profile_with_binary_options(
            profile,
            paths,
            start_url,
            binary,
            LaunchOptions::default(),
        )
        .await
    }

    pub async fn launch_profile_with_binary_options(
        &self,
        profile: &Profile,
        paths: &ProfilePaths,
        start_url: Option<&str>,
        binary: &ManagedBinary,
        options: LaunchOptions,
    ) -> Result<SessionInfo, LaunchError> {
        validate_profile(profile)?;

        {
            let mut guard = self.lock_sessions();
            reap_exited_locked(&mut guard);
            if guard.contains_key(&profile.id) {
                return Err(LaunchError::ProfileAlreadyRunning(profile.id.to_string()));
            }
        }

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
            ProfileProxyBridge::spawn(bridge_config, normalizer, ProxyBridgeOptions::default())
                .await?;
        let proxy_port = bridge.local_port();

        if let Err(err) = write_chromium_bundle(paths, &profile.fingerprint) {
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

        let spec = build_launch_spec_with_cdp(
            profile,
            paths,
            binary,
            proxy_port,
            None,
            start_url,
            cdp_port,
        );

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
            proxy_port,
            cdp_port,
            runtime: spec.runtime,
            binary_path: binary.binary_path.clone(),
            started_at: Utc::now().timestamp(),
        };

        let conflict = {
            let mut guard = self.lock_sessions();
            reap_exited_locked(&mut guard);
            if guard.contains_key(&profile.id) {
                Some((child, bridge))
            } else {
                guard.insert(
                    profile.id.clone(),
                    RunningSession {
                        child,
                        bridge,
                        browser_data_dir: paths.browser_data_dir.clone(),
                        info: info.clone(),
                    },
                );
                None
            }
        };

        if let Some((mut child, bridge)) = conflict {
            terminate_child_gracefully(&mut child);
            bridge.shutdown().await;
            return Err(LaunchError::ProfileAlreadyRunning(profile.id.to_string()));
        }

        tracing::info!(
            profile_id = %info.profile_id,
            pid = info.pid,
            proxy_port = info.proxy_port,
            cdp_port = ?info.cdp_port,
            binary = %info.binary_path.display(),
            "launched managed browser profile"
        );
        Ok(info)
    }

    pub async fn stop_profile(&self, id: &ProfileId) -> Result<bool, LaunchError> {
        let removed = {
            let mut guard = self.lock_sessions();
            reap_exited_locked(&mut guard);
            guard.remove(id)
        };
        let Some(session) = removed else {
            return Ok(false);
        };
        stop_session_async(session).await;
        Ok(true)
    }

    pub fn stop_profile_sync(&self, id: &ProfileId) -> Result<bool, LaunchError> {
        let removed = {
            let mut guard = self.lock_sessions();
            reap_exited_locked(&mut guard);
            guard.remove(id)
        };
        let Some(session) = removed else {
            return Ok(false);
        };
        stop_session_sync(session);
        Ok(true)
    }

    pub fn stop_all(&self) {
        let sessions: Vec<RunningSession> = {
            let mut guard = self.lock_sessions();
            guard.drain().map(|(_, s)| s).collect()
        };
        for session in sessions {
            stop_session_sync(session);
        }
    }

    pub async fn stop_all_async(&self) {
        let sessions: Vec<RunningSession> = {
            let mut guard = self.lock_sessions();
            guard.drain().map(|(_, s)| s).collect()
        };
        for session in sessions {
            stop_session_async(session).await;
        }
    }

    pub fn running_profiles(&self) -> Vec<ProfileId> {
        let mut guard = self.lock_sessions();
        reap_exited_locked(&mut guard);
        guard.keys().cloned().collect()
    }

    pub fn is_running(&self, id: &ProfileId) -> bool {
        let mut guard = self.lock_sessions();
        reap_exited_locked(&mut guard);
        guard.contains_key(id)
    }

    pub fn session_info(&self, id: &ProfileId) -> Option<SessionInfo> {
        let mut guard = self.lock_sessions();
        reap_exited_locked(&mut guard);
        guard.get(id).map(|s| s.info.clone())
    }

    fn lock_sessions(&self) -> std::sync::MutexGuard<'_, HashMap<ProfileId, RunningSession>> {
        self.sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Drop for LaunchManager {
    fn drop(&mut self) {
        self.stop_all();
    }
}
