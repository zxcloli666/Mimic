use crate::runtime::catalog::{LINUX_RELEASES_URL, MACOS_RELEASES_URL, WINDOWS_RELEASES_URL};
use mimic_core::Profile;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RuntimeKind {
    ManagedChromium,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RuntimePlatform {
    MacArm64,
    MacX64,
    Win64,
    Linux64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArchiveFormat {
    Dmg,
    Zip,
    TarXz,
}

impl ArchiveFormat {
    pub(crate) fn file_extension(self) -> &'static str {
        match self {
            Self::Dmg => "dmg",
            Self::Zip => "zip",
            Self::TarXz => "tar.xz",
        }
    }
}

impl RuntimePlatform {
    pub fn current() -> Option<Self> {
        Self::from_os_arch(std::env::consts::OS, std::env::consts::ARCH)
    }

    pub fn from_os_arch(os: &str, arch: &str) -> Option<Self> {
        match (os, arch) {
            ("macos", "aarch64") => Some(Self::MacArm64),
            ("macos", "x86_64") => Some(Self::MacX64),
            ("windows", "x86_64") => Some(Self::Win64),
            ("linux", "x86_64") => Some(Self::Linux64),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::MacArm64 => "macos-arm64",
            Self::MacX64 => "macos-x86_64",
            Self::Win64 => "windows-x64",
            Self::Linux64 => "linux-x86_64",
        }
    }

    pub fn releases_api_url(self) -> &'static str {
        match self {
            Self::MacArm64 | Self::MacX64 => MACOS_RELEASES_URL,
            Self::Win64 => WINDOWS_RELEASES_URL,
            Self::Linux64 => LINUX_RELEASES_URL,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagedBinary {
    pub version: String,
    pub binary_path: PathBuf,
    pub bundled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuntimeStatus {
    NotInstalled,
    Downloading {
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
        percent: u8,
    },
    Extracting,
    Ready {
        version: String,
        binary_path: PathBuf,
    },
    Error(String),
}

impl RuntimeStatus {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }

    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Downloading { .. } | Self::Extracting)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeProgress {
    pub status: RuntimeStatus,
    pub message: String,
}

impl RuntimeProgress {
    pub fn new(status: RuntimeStatus, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

pub fn effective_tls_mitm(_profile: &Profile) -> bool {
    false
}
