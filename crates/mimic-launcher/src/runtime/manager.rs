use crate::error::LaunchError;
use crate::runtime::catalog::resolve_latest_release;
use crate::runtime::extract::{extract_archive_to_dir, prepare_extracted_runtime, swap_into_place};
use crate::runtime::http::download_to_file;
use crate::runtime::macos_bundle::{mark_runtime_noindex, unregister_from_launch_services};
use crate::runtime::paths::{find_managed_binary, locate_binary_in_dir, write_active_manifest};
use crate::runtime::types::{ManagedBinary, RuntimePlatform, RuntimeProgress, RuntimeStatus};
use mimic_core::AppDirs;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::Mutex as AsyncMutex;

static STAGING_NONCE: AtomicU64 = AtomicU64::new(1);

struct RuntimeManagerInner {
    data_root: PathBuf,
    metadata_url: Option<String>,
    status: Mutex<RuntimeStatus>,
    install_lock: AsyncMutex<()>,
    bg_running: AtomicBool,
}

#[derive(Clone)]
pub struct RuntimeManager {
    inner: Arc<RuntimeManagerInner>,
}

impl RuntimeManager {
    pub fn new(data_root: PathBuf) -> Self {
        Self::build(data_root, None)
    }

    pub fn with_metadata_url(data_root: PathBuf, metadata_url: String) -> Self {
        Self::build(data_root, Some(metadata_url))
    }

    fn build(data_root: PathBuf, metadata_url: Option<String>) -> Self {
        Self {
            inner: Arc::new(RuntimeManagerInner {
                data_root,
                metadata_url,
                status: Mutex::new(RuntimeStatus::NotInstalled),
                install_lock: AsyncMutex::new(()),
                bg_running: AtomicBool::new(false),
            }),
        }
    }

    pub fn data_root(&self) -> &Path {
        &self.inner.data_root
    }

    pub fn managed_runtime_dir(&self) -> PathBuf {
        AppDirs::browser_runtime_root(&self.inner.data_root)
    }

    pub fn managed_binary(&self) -> Option<ManagedBinary> {
        find_managed_binary(&self.inner.data_root)
    }

    pub fn status(&self) -> RuntimeStatus {
        let current = self.lock_status().clone();
        if current.is_busy() {
            return current;
        }
        if let Some(binary) = self.managed_binary() {
            return RuntimeStatus::Ready {
                version: binary.version,
                binary_path: binary.binary_path,
            };
        }
        match current {
            RuntimeStatus::Error(msg) => RuntimeStatus::Error(msg),
            _ => RuntimeStatus::NotInstalled,
        }
    }

    pub async fn ensure_installed(&self) -> Result<ManagedBinary, LaunchError> {
        self.install_with_progress(|_| {}).await
    }

    pub fn start_install_background(&self) -> RuntimeStatus {
        if let Some(binary) = self.managed_binary() {
            let ready = RuntimeStatus::Ready {
                version: binary.version,
                binary_path: binary.binary_path,
            };
            self.set_status(ready.clone());
            return ready;
        }

        if self
            .inner
            .bg_running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return self.status();
        }

        let initial = RuntimeStatus::Downloading {
            downloaded_bytes: 0,
            total_bytes: None,
            percent: 0,
        };
        self.set_status(initial.clone());

        let manager = self.clone();
        tokio::spawn(async move {
            struct BgResetGuard(Arc<RuntimeManagerInner>);
            impl Drop for BgResetGuard {
                fn drop(&mut self) {
                    self.0.bg_running.store(false, Ordering::Release);
                }
            }
            let _guard = BgResetGuard(Arc::clone(&manager.inner));
            let _ = manager.ensure_installed().await;
        });

        initial
    }

    pub async fn install_with_progress<F>(
        &self,
        mut on_progress: F,
    ) -> Result<ManagedBinary, LaunchError>
    where
        F: FnMut(RuntimeProgress) + Send,
    {
        let _guard = self.inner.install_lock.lock().await;

        if let Some(existing) = self.managed_binary() {
            let ready = RuntimeStatus::Ready {
                version: existing.version.clone(),
                binary_path: existing.binary_path.clone(),
            };
            self.set_status(ready.clone());
            on_progress(RuntimeProgress::new(ready, "Managed browser ready"));
            return Ok(existing);
        }

        let result = self.perform_install(&mut on_progress).await;
        if let Err(ref err) = result {
            let err_status = RuntimeStatus::Error(err.to_string());
            self.set_status(err_status.clone());
            on_progress(RuntimeProgress::new(err_status, err.to_string()));
        }
        result
    }

    async fn perform_install<F>(
        &self,
        on_progress: &mut F,
    ) -> Result<ManagedBinary, LaunchError>
    where
        F: FnMut(RuntimeProgress) + Send,
    {
        let platform = RuntimePlatform::current().ok_or_else(|| {
            LaunchError::UnsupportedPlatform(format!(
                "{}/{}",
                std::env::consts::OS,
                std::env::consts::ARCH
            ))
        })?;

        let init_status = RuntimeStatus::Downloading {
            downloaded_bytes: 0,
            total_bytes: None,
            percent: 0,
        };
        self.set_status(init_status.clone());
        on_progress(RuntimeProgress::new(
            init_status,
            "Fetching managed browser release metadata",
        ));

        let metadata_url = self
            .inner
            .metadata_url
            .as_deref()
            .unwrap_or_else(|| platform.releases_api_url());
        let release = resolve_latest_release(metadata_url, platform).await?;
        let version = release.version;
        let archive_format = release.archive_format;
        let browser_root = self.managed_runtime_dir();
        fs::create_dir_all(&browser_root)?;
        mark_runtime_noindex(&AppDirs::runtime_root(&self.inner.data_root));

        let nonce = STAGING_NONCE.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let ext = archive_format.file_extension();
        let archive_path = browser_root.join(format!(".download-{version}-{pid}-{nonce}.{ext}"));
        let staging_dir = browser_root.join(format!(".staging-{version}-{pid}-{nonce}"));

        let download_res = download_to_file(&release.download_url, &archive_path, |done, total| {
            let percent = compute_percent(done, total);
            let status = RuntimeStatus::Downloading {
                downloaded_bytes: done,
                total_bytes: total,
                percent,
            };
            self.set_status(status.clone());
            on_progress(RuntimeProgress::new(
                status,
                format!("Downloading Mimic Browser {version} ({percent}%)"),
            ));
        })
        .await;

        if let Err(err) = download_res {
            let _ = fs::remove_file(&archive_path);
            return Err(err);
        }

        self.set_status(RuntimeStatus::Extracting);
        on_progress(RuntimeProgress::new(
            RuntimeStatus::Extracting,
            format!("Extracting Mimic Browser {version}"),
        ));

        let archive_for_task = archive_path.clone();
        let staging_for_task = staging_dir.clone();
        let extract_res = tokio::task::spawn_blocking(move || {
            extract_archive_to_dir(&archive_for_task, archive_format, &staging_for_task)
        })
        .await
        .map_err(|err| LaunchError::RuntimeExtract(format!("extract task failed: {err}")))?;

        let _ = fs::remove_file(&archive_path);
        if let Err(err) = extract_res {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
        }

        let staged_binary = match locate_binary_in_dir(&staging_dir) {
            Some(path) => path,
            None => {
                let _ = fs::remove_dir_all(&staging_dir);
                return Err(LaunchError::RuntimeExtract(format!(
                    "extracted archive for {version} does not contain browser executable"
                )));
            }
        };

        if let Err(err) = prepare_extracted_runtime(&staging_dir, &staged_binary) {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
        }

        let target_dir = browser_root.join(&version);
        if let Err(err) = swap_into_place(&staging_dir, &target_dir, &browser_root, nonce) {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
        }

        let final_binary = locate_binary_in_dir(&target_dir).ok_or_else(|| {
            LaunchError::RuntimeExtract(format!(
                "managed browser binary missing after install in {}",
                target_dir.display()
            ))
        })?;

        unregister_from_launch_services(&final_binary);
        write_active_manifest(&browser_root, &version, &final_binary)?;

        let managed = ManagedBinary {
            version: version.clone(),
            binary_path: final_binary.clone(),
            bundled: false,
        };
        let ready = RuntimeStatus::Ready {
            version,
            binary_path: final_binary,
        };
        self.set_status(ready.clone());
        on_progress(RuntimeProgress::new(ready, "Managed browser ready"));
        Ok(managed)
    }

    fn set_status(&self, next: RuntimeStatus) {
        *self.lock_status() = next;
    }

    fn lock_status(&self) -> std::sync::MutexGuard<'_, RuntimeStatus> {
        self.inner
            .status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn compute_percent(downloaded: u64, total: Option<u64>) -> u8 {
    match total {
        Some(t) if t > 0 => ((downloaded.saturating_mul(100)) / t).min(100) as u8,
        _ => 0,
    }
}
