use crate::error::LaunchError;
use crate::runtime::http::fetch_json;
use crate::runtime::types::{ArchiveFormat, RuntimePlatform};
use serde::Deserialize;

pub const MACOS_RELEASES_URL: &str =
    "https://api.github.com/repos/ungoogled-software/ungoogled-chromium-macos/releases/latest";
pub const WINDOWS_RELEASES_URL: &str =
    "https://api.github.com/repos/ungoogled-software/ungoogled-chromium-windows/releases/latest";
pub const LINUX_RELEASES_URL: &str =
    "https://api.github.com/repos/ungoogled-software/ungoogled-chromium-portablelinux/releases/latest";

#[derive(Debug, Clone)]
pub(crate) struct BrowserRelease {
    pub version: String,
    pub download_url: String,
    pub archive_format: ArchiveFormat,
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

pub(crate) async fn resolve_latest_release(
    metadata_url: &str,
    platform: RuntimePlatform,
) -> Result<BrowserRelease, LaunchError> {
    let release: GitHubRelease = fetch_json(metadata_url).await?;
    let version = sanitize_version(&release.tag_name)?;
    let (asset, archive_format) = select_platform_asset(&release.assets, platform)?;

    Ok(BrowserRelease {
        version,
        download_url: asset.browser_download_url.clone(),
        archive_format,
    })
}

fn select_platform_asset(
    assets: &[GitHubAsset],
    platform: RuntimePlatform,
) -> Result<(&GitHubAsset, ArchiveFormat), LaunchError> {
    let find_matching = |predicate: &dyn Fn(&str) -> bool| -> Option<&GitHubAsset> {
        assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            predicate(&lower)
        })
    };

    let selected = match platform {
        RuntimePlatform::MacArm64 => find_matching(&|n| n.ends_with(".dmg") && n.contains("arm64"))
            .map(|a| (a, ArchiveFormat::Dmg))
            .or_else(|| {
                find_matching(&|n| n.ends_with(".zip") && n.contains("arm64"))
                    .map(|a| (a, ArchiveFormat::Zip))
            }),
        RuntimePlatform::MacX64 => {
            find_matching(&|n| n.ends_with(".dmg") && (n.contains("x86_64") || n.contains("x64")))
                .map(|a| (a, ArchiveFormat::Dmg))
                .or_else(|| {
                    find_matching(&|n| {
                        n.ends_with(".zip") && (n.contains("x86_64") || n.contains("x64"))
                    })
                    .map(|a| (a, ArchiveFormat::Zip))
                })
        }
        RuntimePlatform::Win64 => find_matching(&|n| {
            n.ends_with(".zip")
                && (n.contains("windows_x64") || (n.contains("x64") && !n.contains("arm64")))
        })
        .map(|a| (a, ArchiveFormat::Zip)),
        RuntimePlatform::Linux64 => find_matching(&|n| {
            n.ends_with(".tar.xz") && (n.contains("x86_64") || (n.contains("linux") && !n.contains("arm64")))
        })
        .map(|a| (a, ArchiveFormat::TarXz))
        .or_else(|| {
            find_matching(&|n| n.ends_with(".zip") && n.contains("x86_64"))
                .map(|a| (a, ArchiveFormat::Zip))
        }),
    };

    selected.ok_or_else(|| {
        LaunchError::UnsupportedPlatform(format!(
            "no Ungoogled Chromium release asset for {}",
            platform.as_str()
        ))
    })
}

fn sanitize_version(raw: &str) -> Result<String, LaunchError> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let valid = !trimmed.is_empty()
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_');
    if !valid {
        return Err(LaunchError::RuntimeDownload(format!(
            "invalid runtime version string: {raw}"
        )));
    }
    Ok(trimmed.to_string())
}
