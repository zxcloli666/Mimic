use crate::error::LaunchError;
use crate::process_util::is_pid_alive;
use crate::runtime::RuntimeKind;
use crate::session::SessionInfo;
use mimic_core::{AppDirs, ProfileId};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

const LAUNCH_LOCK_FILE: &str = ".launch.lock";
const LAUNCH_LOCK_TIMEOUT: Duration = Duration::from_secs(10);
const LAUNCH_LOCK_POLL: Duration = Duration::from_millis(40);
const EMPTY_LOCK_STALE_AGE: Duration = Duration::from_secs(1);

static REGISTRY_NONCE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRecord {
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
}

impl SessionRecord {
    pub fn from_info(info: &SessionInfo) -> Self {
        Self {
            profile_id: info.profile_id.clone(),
            pid: info.pid,
            owner_pid: info.owner_pid,
            proxy_port: info.proxy_port,
            cdp_port: info.cdp_port,
            runtime: info.runtime,
            binary_path: info.binary_path.clone(),
            started_at: info.started_at,
        }
    }

    pub fn to_info(&self, attached: bool) -> SessionInfo {
        SessionInfo {
            profile_id: self.profile_id.clone(),
            pid: self.pid,
            owner_pid: self.owner_pid,
            proxy_port: self.proxy_port,
            cdp_port: self.cdp_port,
            runtime: self.runtime,
            binary_path: self.binary_path.clone(),
            started_at: self.started_at,
            attached,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SessionRegistry {
    data_root: PathBuf,
}

impl SessionRegistry {
    pub fn new(data_root: PathBuf) -> Self {
        Self { data_root }
    }

    pub fn data_root(&self) -> &Path {
        &self.data_root
    }

    pub fn write(&self, record: &SessionRecord) -> Result<(), LaunchError> {
        let sessions_dir = AppDirs::sessions_dir(&self.data_root);
        fs::create_dir_all(&sessions_dir)?;

        let target = AppDirs::session_file(&self.data_root, &record.profile_id);
        let nonce = REGISTRY_NONCE.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!(
            ".session-{}-{}-{nonce}.tmp",
            record.profile_id.as_str(),
            std::process::id()
        );
        let tmp_path = sessions_dir.join(tmp_name);

        let payload = serde_json::to_vec(record).map_err(|err| {
            LaunchError::Io(std::io::Error::other(format!(
                "failed to serialize session record: {err}"
            )))
        })?;
        fs::write(&tmp_path, payload)?;
        if let Err(err) = fs::rename(&tmp_path, &target) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err.into());
        }
        Ok(())
    }

    pub fn remove(&self, profile_id: &ProfileId) {
        let path = AppDirs::session_file(&self.data_root, profile_id);
        let _ = fs::remove_file(path);
    }

    pub fn remove_if_pid(&self, profile_id: &ProfileId, expected_pid: u32) {
        let path = AppDirs::session_file(&self.data_root, profile_id);
        match read_record_file(&path) {
            Some(record) if record.pid != expected_pid && is_pid_alive(record.pid) => {}
            _ => {
                let _ = fs::remove_file(path);
            }
        }
    }

    pub fn get_live(&self, profile_id: &ProfileId) -> Option<SessionRecord> {
        let path = AppDirs::session_file(&self.data_root, profile_id);
        if !path.is_file() {
            return None;
        }
        match read_record_file(&path) {
            Some(record) if is_pid_alive(record.pid) => Some(record),
            _ => {
                let _ = fs::remove_file(&path);
                None
            }
        }
    }

    pub fn list_live(&self) -> Vec<SessionRecord> {
        let dir = AppDirs::sessions_dir(&self.data_root);
        let Ok(entries) = fs::read_dir(&dir) else {
            return Vec::new();
        };

        let mut live = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !is_session_json_file(&path) {
                continue;
            }
            match read_record_file(&path) {
                Some(record) if is_pid_alive(record.pid) => live.push(record),
                _ => {
                    let _ = fs::remove_file(&path);
                }
            }
        }
        live
    }
}

pub(crate) struct ProfileLaunchLock {
    path: PathBuf,
}

impl Drop for ProfileLaunchLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub(crate) async fn acquire_launch_lock(profile_root: &Path) -> Result<ProfileLaunchLock, LaunchError> {
    fs::create_dir_all(profile_root)?;
    let lock_path = profile_root.join(LAUNCH_LOCK_FILE);
    let deadline = Instant::now() + LAUNCH_LOCK_TIMEOUT;

    loop {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut file) => {
                let _ = write!(file, "{}", std::process::id());
                let _ = file.flush();
                return Ok(ProfileLaunchLock { path: lock_path });
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {
                if is_launch_lock_stale(&lock_path) {
                    let _ = fs::remove_file(&lock_path);
                    continue;
                }
                if Instant::now() >= deadline {
                    return Err(LaunchError::ProfileAlreadyRunning(format!(
                        "timed out waiting for launch lock: {}",
                        lock_path.display()
                    )));
                }
                tokio::time::sleep(LAUNCH_LOCK_POLL).await;
            }
            Err(err) => return Err(err.into()),
        }
    }
}

fn is_launch_lock_stale(lock_path: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(lock_path) else {
        return false;
    };
    if let Ok(pid) = raw.trim().parse::<u32>() {
        return !is_pid_alive(pid);
    }
    fs::metadata(lock_path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|age| age >= EMPTY_LOCK_STALE_AGE)
}

fn read_record_file(path: &Path) -> Option<SessionRecord> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str::<SessionRecord>(&raw).ok()
}

fn is_session_json_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    !name.starts_with('.') && name.ends_with(".json")
}
