use crate::types::ProfileId;
use crate::validation::{CoreError, validate_profile_id};
use std::fs;
use std::path::{Path, PathBuf};

pub struct AppDirs;

impl AppDirs {
    pub fn default_data_root() -> PathBuf {
        if let Some(override_dir) = std::env::var_os("MIMIC_DATA_DIR")
            && !override_dir.is_empty()
        {
            return PathBuf::from(override_dir);
        }
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Mimic")
    }

    pub fn runtime_root(data_root: &Path) -> PathBuf {
        data_root.join("runtime")
    }

    pub fn browser_runtime_root(data_root: &Path) -> PathBuf {
        Self::runtime_root(data_root).join("browser")
    }

    pub fn chromium_runtime_root(data_root: &Path) -> PathBuf {
        Self::browser_runtime_root(data_root)
    }

    pub fn bundled_runtime_dir() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let exe_dir = exe.parent()?;
        Some(exe_dir.join("runtime"))
    }

    pub fn sessions_dir(data_root: &Path) -> PathBuf {
        data_root.join("sessions")
    }

    pub fn session_file(data_root: &Path, profile_id: &ProfileId) -> PathBuf {
        Self::sessions_dir(data_root).join(format!("{}.json", profile_id.as_str()))
    }

    pub fn vault_dir(data_root: &Path) -> PathBuf {
        data_root.join("vault")
    }

    pub fn default_vault_path(data_root: &Path) -> PathBuf {
        Self::vault_dir(data_root).join("mimic.kdbx")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfilePaths {
    pub root_dir: PathBuf,
    pub browser_data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub extension_dir: PathBuf,
    pub firefox_dir: PathBuf,
    pub certs_dir: PathBuf,
    pub sandbox_root: PathBuf,
    pub sandbox_home: PathBuf,
    pub sandbox_tmp: PathBuf,
    pub sandbox_downloads: PathBuf,
    pub sandbox_crashpad: PathBuf,
    pub sandbox_xdg_config: PathBuf,
    pub sandbox_xdg_cache: PathBuf,
    pub sandbox_xdg_data: PathBuf,
    pub sandbox_xdg_state: PathBuf,
}

impl ProfilePaths {
    pub fn for_profile(data_root: &Path, id: &ProfileId) -> Result<Self, CoreError> {
        validate_profile_id(id)?;
        let root_dir = data_root.join("profiles").join(id.as_str());
        let sandbox_root = root_dir.join("sandbox");
        let xdg_root = sandbox_root.join("xdg");
        Ok(Self {
            browser_data_dir: root_dir.join("browser_data"),
            cache_dir: root_dir.join("cache"),
            extension_dir: root_dir.join("extension"),
            firefox_dir: root_dir.join("firefox_profile"),
            certs_dir: root_dir.join("certs"),
            sandbox_home: sandbox_root.join("home"),
            sandbox_tmp: sandbox_root.join("tmp"),
            sandbox_downloads: sandbox_root.join("downloads"),
            sandbox_crashpad: sandbox_root.join("crashpad"),
            sandbox_xdg_config: xdg_root.join("config"),
            sandbox_xdg_cache: xdg_root.join("cache"),
            sandbox_xdg_data: xdg_root.join("data"),
            sandbox_xdg_state: xdg_root.join("state"),
            sandbox_root,
            root_dir,
        })
    }

    pub fn ensure_dirs(&self) -> Result<(), CoreError> {
        let dirs = [
            &self.root_dir,
            &self.browser_data_dir,
            &self.cache_dir,
            &self.extension_dir,
            &self.firefox_dir,
            &self.certs_dir,
            &self.sandbox_root,
            &self.sandbox_home,
            &self.sandbox_tmp,
            &self.sandbox_downloads,
            &self.sandbox_crashpad,
            &self.sandbox_xdg_config,
            &self.sandbox_xdg_cache,
            &self.sandbox_xdg_data,
            &self.sandbox_xdg_state,
        ];
        for dir in dirs {
            fs::create_dir_all(dir)?;
        }

        #[cfg(target_os = "macos")]
        {
            for rel in [
                "Library/Application Support",
                "Library/Caches",
                "Library/Preferences",
                "Library/Saved Application State",
                "Downloads",
                "Desktop",
            ] {
                fs::create_dir_all(self.sandbox_home.join(rel))?;
            }
        }
        Ok(())
    }

    pub fn remove_all(&self) -> Result<(), CoreError> {
        if self.root_dir.exists() {
            fs::remove_dir_all(&self.root_dir)?;
        }
        Ok(())
    }
}
