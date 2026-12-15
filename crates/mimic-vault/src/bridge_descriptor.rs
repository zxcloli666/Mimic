use crate::VaultError;
use crate::storage::write_atomic_private;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const BRIDGE_DESCRIPTOR_FILE: &str = "bridge.json";
pub const VAULT_BRIDGE_CONFIG_FILE: &str = "vault_bridge.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveBridgeEndpoint {
    pub base_url: String,
    pub token: String,
    pub pid: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct ExtensionBridgeConfig {
    base_url: String,
    token: String,
}

pub fn sync_vault_bridge_to_extensions(
    data_root: &Path,
    base_url: &str,
    token: &str,
) -> Result<usize, VaultError> {
    let profiles_dir = data_root.join("profiles");
    if !profiles_dir.is_dir() {
        return Ok(0);
    }
    let cfg = ExtensionBridgeConfig {
        base_url: base_url.trim().trim_end_matches('/').to_string(),
        token: token.trim().to_string(),
    };
    let payload = serde_json::to_vec_pretty(&cfg)
        .map_err(|e| VaultError::Validation(format!("serialize extension bridge config: {e}")))?;

    let mut synced = 0usize;
    let entries = fs::read_dir(&profiles_dir)?;
    for entry in entries.flatten() {
        let ext_dir = entry.path().join("extension");
        if ext_dir.is_dir() {
            write_atomic_private(&ext_dir.join(VAULT_BRIDGE_CONFIG_FILE), &payload)?;
            synced += 1;
        }
    }
    Ok(synced)
}

pub(crate) fn data_root_for_vault(vault_path: &Path) -> Option<PathBuf> {
    let vault_dir = vault_path.parent()?;
    if vault_dir.file_name().and_then(|n| n.to_str()) != Some("vault") {
        return None;
    }
    let root = vault_dir.parent()?;
    if root.as_os_str().is_empty() {
        return None;
    }
    Some(root.to_path_buf())
}

pub(crate) fn descriptor_path_for_vault(vault_path: &Path) -> Option<PathBuf> {
    let parent = vault_path.parent()?;
    if parent.as_os_str().is_empty() {
        return None;
    }
    Some(parent.join(BRIDGE_DESCRIPTOR_FILE))
}

pub(crate) fn write_descriptor(path: &Path, desc: &LiveBridgeEndpoint) -> Result<(), VaultError> {
    let payload = serde_json::to_vec_pretty(desc)
        .map_err(|e| VaultError::Validation(format!("serialize bridge descriptor: {e}")))?;
    write_atomic_private(path, &payload)
}

pub(crate) fn remove_descriptor_if_owned(path: &Path, token: &str) {
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let Ok(existing) = serde_json::from_str::<LiveBridgeEndpoint>(&raw) else {
        return;
    };
    if existing.token == token && existing.pid == std::process::id() {
        let _ = fs::remove_file(path);
    }
}

pub fn read_live_endpoint(vault_dir: &Path) -> Option<LiveBridgeEndpoint> {
    let raw = fs::read_to_string(vault_dir.join(BRIDGE_DESCRIPTOR_FILE)).ok()?;
    let desc: LiveBridgeEndpoint = serde_json::from_str(&raw).ok()?;
    if !desc.base_url.starts_with("http://127.0.0.1:") || desc.token.trim().is_empty() {
        return None;
    }
    if !is_pid_alive(desc.pid) {
        return None;
    }
    Some(desc)
}

#[cfg(unix)]
const EPERM: i32 = 1;

#[cfg(unix)]
unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

#[cfg(unix)]
fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    let ret = unsafe { kill(pid as i32, 0) };
    if ret == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(EPERM)
}

#[cfg(windows)]
fn is_pid_alive(pid: u32) -> bool {
    use std::process::{Command, Stdio};
    if pid == 0 {
        return false;
    }
    let filter = format!("PID eq {pid}");
    let Ok(output) = Command::new("tasklist")
        .args(["/FI", &filter, "/FO", "CSV", "/NH"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let needle = format!(",\"{pid}\",");
    String::from_utf8_lossy(&output.stdout).contains(&needle)
}

#[cfg(not(any(unix, windows)))]
fn is_pid_alive(_pid: u32) -> bool {
    false
}
