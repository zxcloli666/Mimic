use crate::kdbx_format::{decrypt_kdbx, encrypt_kdbx};
use crate::storage::{read_file_stamp, write_atomic_private};
use crate::url_match::{extract_host, rank_matching_entries};
use crate::{VaultEntry, VaultError, VaultStatus};
use chrono::Utc;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{Ordering, compiler_fence};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;
use uuid::Uuid;

#[derive(Clone)]
pub struct VaultManager {
    pub(crate) inner: Arc<VaultInner>,
}

pub(crate) struct VaultInner {
    pub(crate) path: PathBuf,
    pub(crate) state: Mutex<Option<UnlockedVault>>,
}

pub(crate) struct UnlockedVault {
    pub(crate) master_password: SecretPassword,
    pub(crate) entries: Vec<VaultEntry>,
    pub(crate) file_stamp: Option<(u64, SystemTime)>,
}

pub(crate) struct SecretPassword(Vec<u8>);

impl SecretPassword {
    fn new(s: &str) -> Self {
        Self(s.as_bytes().to_vec())
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or("")
    }
}

impl Drop for SecretPassword {
    fn drop(&mut self) {
        for b in &mut self.0 {
            *b = 0;
        }
        compiler_fence(Ordering::SeqCst);
    }
}

impl VaultManager {
    pub fn new(vault_path: PathBuf) -> Self {
        Self {
            inner: Arc::new(VaultInner {
                path: vault_path,
                state: Mutex::new(None),
            }),
        }
    }

    pub fn path(&self) -> &Path {
        &self.inner.path
    }

    pub fn status(&self) -> VaultStatus {
        let exists = self.inner.path.exists();
        let guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let (unlocked, entry_count) = match guard.as_ref() {
            Some(u) => (true, u.entries.len()),
            None => (false, 0),
        };
        VaultStatus {
            exists,
            unlocked,
            path: self.inner.path.clone(),
            entry_count,
        }
    }

    pub fn create_vault(&self, master_password: &str) -> Result<VaultStatus, VaultError> {
        if master_password.is_empty() {
            return Err(VaultError::Validation("master password cannot be empty".into()));
        }
        let mut guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if self.inner.path.exists() {
            return Err(VaultError::AlreadyExists(self.inner.path.clone()));
        }
        let encrypted = encrypt_kdbx(&[], master_password)?;
        write_atomic_private(&self.inner.path, &encrypted)?;
        let stamp = read_file_stamp(&self.inner.path);
        *guard = Some(UnlockedVault {
            master_password: SecretPassword::new(master_password),
            entries: Vec::new(),
            file_stamp: stamp,
        });
        Ok(VaultStatus {
            exists: true,
            unlocked: true,
            path: self.inner.path.clone(),
            entry_count: 0,
        })
    }

    pub fn unlock(&self, master_password: &str) -> Result<VaultStatus, VaultError> {
        if !self.inner.path.exists() {
            return Err(VaultError::NotFound(self.inner.path.clone()));
        }
        let raw = fs::read(&self.inner.path)?;
        let entries = decrypt_kdbx(&raw, master_password)?;
        let stamp = read_file_stamp(&self.inner.path);
        let entry_count = entries.len();

        let mut guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(UnlockedVault {
            master_password: SecretPassword::new(master_password),
            entries,
            file_stamp: stamp,
        });
        Ok(VaultStatus {
            exists: true,
            unlocked: true,
            path: self.inner.path.clone(),
            entry_count,
        })
    }

    pub fn lock(&self) {
        let mut guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        *guard = None;
    }

    pub fn list_entries(
        &self,
        query: Option<&str>,
        profile_id: Option<&str>,
    ) -> Result<Vec<VaultEntry>, VaultError> {
        let mut guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let state = guard.as_mut().ok_or(VaultError::Locked)?;
        refresh_if_modified(&self.inner.path, state)?;

        let q = query.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
        let mut out: Vec<VaultEntry> = state
            .entries
            .iter()
            .filter(|e| match profile_id {
                None => true,
                Some("") => e.profile_id.is_none(),
                Some(pid) => e.profile_id.as_deref() == Some(pid),
            })
            .filter(|e| match q.as_deref() {
                None => true,
                Some(needle) => {
                    e.title.to_lowercase().contains(needle)
                        || e.url.to_lowercase().contains(needle)
                        || e.username.to_lowercase().contains(needle)
                        || e.notes.to_lowercase().contains(needle)
                }
            })
            .cloned()
            .collect();
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.title.cmp(&b.title)));
        Ok(out)
    }

    pub fn match_url(
        &self,
        url: &str,
        profile_id: Option<&str>,
    ) -> Result<Vec<VaultEntry>, VaultError> {
        let mut guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let state = guard.as_mut().ok_or(VaultError::Locked)?;
        refresh_if_modified(&self.inner.path, state)?;
        Ok(rank_matching_entries(&state.entries, url, profile_id))
    }

    pub fn save_entry(&self, entry: VaultEntry) -> Result<VaultEntry, VaultError> {
        let mut guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let state = guard.as_mut().ok_or(VaultError::Locked)?;
        refresh_if_modified(&self.inner.path, state)?;

        let normalized = normalize_entry(entry);
        if let Some(pos) = state.entries.iter().position(|e| e.id == normalized.id) {
            state.entries[pos] = normalized.clone();
        } else {
            state.entries.push(normalized.clone());
        }
        persist_locked(&self.inner.path, state)?;
        Ok(normalized)
    }

    pub fn delete_entry(&self, id: &str) -> Result<bool, VaultError> {
        let mut guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let state = guard.as_mut().ok_or(VaultError::Locked)?;
        refresh_if_modified(&self.inner.path, state)?;

        let before = state.entries.len();
        state.entries.retain(|e| e.id != id);
        let removed = state.entries.len() < before;
        if removed {
            persist_locked(&self.inner.path, state)?;
        }
        Ok(removed)
    }

    pub fn import_kdbx(
        &self,
        source_path: &Path,
        source_password: &str,
    ) -> Result<usize, VaultError> {
        if !source_path.exists() {
            return Err(VaultError::NotFound(source_path.to_path_buf()));
        }
        let raw = fs::read(source_path)?;
        let imported = decrypt_kdbx(&raw, source_password)?;

        let mut guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let state = guard.as_mut().ok_or(VaultError::Locked)?;
        refresh_if_modified(&self.inner.path, state)?;

        let mut count = 0usize;
        for entry in imported {
            let normalized = normalize_entry(entry);
            if let Some(pos) = state.entries.iter().position(|e| e.id == normalized.id) {
                state.entries[pos] = normalized;
            } else {
                state.entries.push(normalized);
            }
            count += 1;
        }
        persist_locked(&self.inner.path, state)?;
        Ok(count)
    }

    pub fn export_kdbx(&self, dest_path: &Path) -> Result<(), VaultError> {
        let mut guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let state = guard.as_mut().ok_or(VaultError::Locked)?;
        refresh_if_modified(&self.inner.path, state)?;

        let encrypted = encrypt_kdbx(&state.entries, state.master_password.as_str())?;
        write_atomic_private(dest_path, &encrypted)
    }

    pub fn generate_password(length: usize, include_symbols: bool) -> String {
        crate::generator::generate_password(length, include_symbols)
    }
}

pub(crate) fn normalize_entry(mut entry: VaultEntry) -> VaultEntry {
    entry.id = entry.id.trim().to_string();
    if entry.id.is_empty() {
        entry.id = Uuid::new_v4().to_string();
    }
    entry.url = entry.url.trim().to_string();
    entry.username = entry.username.trim().to_string();
    entry.title = entry.title.trim().to_string();
    if entry.title.is_empty() {
        entry.title = extract_host(&entry.url).unwrap_or_else(|| "Untitled".to_string());
    }
    entry.profile_id = entry
        .profile_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    entry.updated_at = Utc::now();
    entry
}

pub(crate) fn persist_locked(path: &Path, state: &mut UnlockedVault) -> Result<(), VaultError> {
    let encrypted = encrypt_kdbx(&state.entries, state.master_password.as_str())?;
    write_atomic_private(path, &encrypted)?;
    state.file_stamp = read_file_stamp(path);
    Ok(())
}

pub(crate) fn refresh_if_modified(path: &Path, state: &mut UnlockedVault) -> Result<(), VaultError> {
    let current = read_file_stamp(path);
    if current.is_some() && current != state.file_stamp {
        let raw = fs::read(path)?;
        state.entries = decrypt_kdbx(&raw, state.master_password.as_str())?;
        state.file_stamp = current;
    }
    Ok(())
}
