use crate::error::LaunchError;
use crate::process_util::is_pid_alive;
use crate::runtime::{ManagedBinary, RuntimeManager};
use crate::session::{
    RunningSession, reap_exited_locked, spawn_profile_session, stop_external_session_async,
    stop_external_session_sync, stop_session_async, stop_session_sync,
};
use crate::session_registry::{SessionRecord, SessionRegistry, acquire_launch_lock};
use mimic_core::{AppDirs, Profile, ProfileId, ProfilePaths, validate_profile};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub use crate::session::{LaunchOptions, SessionInfo, VaultBridgeEndpoint};

#[derive(Deserialize)]
struct LiveBridgeDescriptor {
    base_url: String,
    token: String,
    pid: u32,
}

fn discover_live_vault_bridge(data_root: &Path) -> Option<VaultBridgeEndpoint> {
    let path = AppDirs::vault_dir(data_root).join("bridge.json");
    let raw = std::fs::read_to_string(path).ok()?;
    let desc: LiveBridgeDescriptor = serde_json::from_str(&raw).ok()?;
    if !desc.base_url.starts_with("http://127.0.0.1:") || desc.token.trim().is_empty() {
        return None;
    }
    if !is_pid_alive(desc.pid) {
        return None;
    }
    Some(VaultBridgeEndpoint { base_url: desc.base_url, token: desc.token })
}

pub struct LaunchManager {
    runtime: RuntimeManager,
    registry: SessionRegistry,
    sessions: Mutex<HashMap<ProfileId, RunningSession>>,
}

impl LaunchManager {
    pub fn new(data_root: PathBuf) -> Self { Self::with_runtime(RuntimeManager::new(data_root)) }

    pub fn with_runtime(runtime: RuntimeManager) -> Self {
        let registry = SessionRegistry::new(runtime.data_root().to_path_buf());
        Self { runtime, registry, sessions: Mutex::new(HashMap::new()) }
    }

    pub fn runtime(&self) -> &RuntimeManager { &self.runtime }
    pub fn registry(&self) -> &SessionRegistry { &self.registry }

    pub async fn launch_profile(
        &self,
        profile: &Profile,
        paths: &ProfilePaths,
        start_url: Option<&str>,
    ) -> Result<SessionInfo, LaunchError> {
        self.launch_profile_with_options(profile, paths, start_url, LaunchOptions::default()).await
    }

    pub async fn launch_profile_with_options(
        &self,
        profile: &Profile,
        paths: &ProfilePaths,
        start_url: Option<&str>,
        options: LaunchOptions,
    ) -> Result<SessionInfo, LaunchError> {
        self.launch_or_attach_inner(profile, paths, start_url, None, options, false).await
    }

    pub async fn launch_profile_auto_install(
        &self,
        profile: &Profile,
        paths: &ProfilePaths,
        start_url: Option<&str>,
    ) -> Result<SessionInfo, LaunchError> {
        let binary = self.runtime.ensure_installed().await?;
        self.launch_profile_with_binary(profile, paths, start_url, &binary).await
    }

    pub async fn launch_profile_with_binary(
        &self,
        profile: &Profile,
        paths: &ProfilePaths,
        start_url: Option<&str>,
        binary: &ManagedBinary,
    ) -> Result<SessionInfo, LaunchError> {
        self.launch_profile_with_binary_options(profile, paths, start_url, binary, LaunchOptions::default()).await
    }

    pub async fn launch_profile_with_binary_options(
        &self,
        profile: &Profile,
        paths: &ProfilePaths,
        start_url: Option<&str>,
        binary: &ManagedBinary,
        options: LaunchOptions,
    ) -> Result<SessionInfo, LaunchError> {
        self.launch_or_attach_inner(profile, paths, start_url, Some(binary), options, false).await
    }

    pub async fn attach_or_launch_profile(
        &self,
        profile: &Profile,
        paths: &ProfilePaths,
        start_url: Option<&str>,
        options: LaunchOptions,
    ) -> Result<SessionInfo, LaunchError> {
        self.launch_or_attach_inner(profile, paths, start_url, None, options, true).await
    }

    pub async fn attach_or_launch_profile_with_binary_options(
        &self,
        profile: &Profile,
        paths: &ProfilePaths,
        start_url: Option<&str>,
        binary: &ManagedBinary,
        options: LaunchOptions,
    ) -> Result<SessionInfo, LaunchError> {
        self.launch_or_attach_inner(profile, paths, start_url, Some(binary), options, true).await
    }

    async fn launch_or_attach_inner(
        &self,
        profile: &Profile,
        paths: &ProfilePaths,
        start_url: Option<&str>,
        binary_override: Option<&ManagedBinary>,
        mut options: LaunchOptions,
        attach_if_running: bool,
    ) -> Result<SessionInfo, LaunchError> {
        validate_profile(profile)?;

        let _launch_lock = acquire_launch_lock(&paths.root_dir).await?;

        if let Some(mut existing) = self.session_info(&profile.id) {
            if attach_if_running {
                existing.attached = true;
                return Ok(existing);
            }
            return Err(LaunchError::ProfileAlreadyRunning(profile.id.to_string()));
        }

        if options.vault_bridge.is_none() {
            options.vault_bridge = discover_live_vault_bridge(self.runtime.data_root());
        }

        let resolved_binary;
        let binary = match binary_override {
            Some(bin) => bin,
            None => {
                resolved_binary = self.runtime.managed_binary().ok_or_else(|| {
                    LaunchError::RuntimeNotInstalled(format!(
                        "install managed browser into {} before launching profiles",
                        self.runtime.managed_runtime_dir().display()
                    ))
                })?;
                &resolved_binary
            }
        };

        let running = spawn_profile_session(profile, paths, start_url, binary, &options).await?;
        let info = running.info.clone();

        if let Err(err) = self.registry.write(&SessionRecord::from_info(&info)) {
            stop_session_async(running, &self.registry).await;
            return Err(err);
        }

        let mut guard = self.lock_sessions();
        reap_exited_locked(&mut guard, &self.registry);
        guard.insert(profile.id.clone(), running);
        drop(guard);

        tracing::info!(
            profile_id = %info.profile_id,
            pid = info.pid,
            owner_pid = info.owner_pid,
            proxy_port = info.proxy_port,
            cdp_port = ?info.cdp_port,
            binary = %info.binary_path.display(),
            "launched managed browser profile"
        );
        Ok(info)
    }

    pub async fn stop_profile(&self, id: &ProfileId) -> Result<bool, LaunchError> {
        let local = {
            let mut guard = self.lock_sessions();
            reap_exited_locked(&mut guard, &self.registry);
            guard.remove(id)
        };
        if let Some(session) = local {
            stop_session_async(session, &self.registry).await;
            return Ok(true);
        }
        let Some(record) = self.registry.get_live(id) else {
            return Ok(false);
        };
        stop_external_session_async(self.runtime.data_root().to_path_buf(), record, self.registry.clone()).await;
        Ok(true)
    }

    pub fn stop_profile_sync(&self, id: &ProfileId) -> Result<bool, LaunchError> {
        let local = {
            let mut guard = self.lock_sessions();
            reap_exited_locked(&mut guard, &self.registry);
            guard.remove(id)
        };
        if let Some(session) = local {
            stop_session_sync(session, &self.registry);
            return Ok(true);
        }
        let Some(record) = self.registry.get_live(id) else {
            return Ok(false);
        };
        stop_external_session_sync(self.runtime.data_root(), &record, &self.registry);
        Ok(true)
    }

    pub fn stop_all(&self) {
        let sessions: Vec<RunningSession> = {
            let mut guard = self.lock_sessions();
            guard.drain().map(|(_, s)| s).collect()
        };
        for session in sessions {
            stop_session_sync(session, &self.registry);
        }
    }

    pub async fn stop_all_async(&self) {
        let sessions: Vec<RunningSession> = {
            let mut guard = self.lock_sessions();
            guard.drain().map(|(_, s)| s).collect()
        };
        for session in sessions {
            stop_session_async(session, &self.registry).await;
        }
    }

    pub fn running_profiles(&self) -> Vec<ProfileId> {
        let mut ids = HashSet::new();
        {
            let mut guard = self.lock_sessions();
            reap_exited_locked(&mut guard, &self.registry);
            ids.extend(guard.keys().cloned());
        }
        for record in self.registry.list_live() {
            ids.insert(record.profile_id);
        }
        let mut sorted: Vec<ProfileId> = ids.into_iter().collect();
        sorted.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        sorted
    }

    pub fn is_running(&self, id: &ProfileId) -> bool {
        {
            let mut guard = self.lock_sessions();
            reap_exited_locked(&mut guard, &self.registry);
            if guard.contains_key(id) {
                return true;
            }
        }
        self.registry.get_live(id).is_some()
    }

    pub fn session_info(&self, id: &ProfileId) -> Option<SessionInfo> {
        {
            let mut guard = self.lock_sessions();
            reap_exited_locked(&mut guard, &self.registry);
            if let Some(session) = guard.get(id) {
                return Some(session.info.clone());
            }
        }
        self.registry.get_live(id).map(|record| record.to_info(false))
    }

    fn lock_sessions(&self) -> std::sync::MutexGuard<'_, HashMap<ProfileId, RunningSession>> {
        self.sessions.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Drop for LaunchManager {
    fn drop(&mut self) {
        self.stop_all();
    }
}
