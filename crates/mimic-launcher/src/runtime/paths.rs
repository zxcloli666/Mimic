use crate::error::LaunchError;
use crate::runtime::types::ManagedBinary;
use mimic_core::AppDirs;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

pub const ENV_MANAGED_BROWSER_BIN: &str = "MIMIC_MANAGED_BROWSER_BIN";
const ACTIVE_MANIFEST_FILE: &str = "active.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ActiveRuntimeManifest {
    version: String,
    binary_rel: String,
}

pub fn resolve_app_bundle_binary(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    let is_app = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"));
    if !is_app || !path.is_dir() {
        return None;
    }

    let macos_dir = path.join("Contents").join("MacOS");
    if !macos_dir.is_dir() {
        return None;
    }

    if let Some(plist_exec) = read_plist_bundle_executable(&path.join("Contents").join("Info.plist")) {
        let candidate = macos_dir.join(&plist_exec);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    let entries: Vec<PathBuf> = fs::read_dir(&macos_dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|p| p.is_file())
        .collect();

    let stem = path.file_stem().and_then(|s| s.to_str());
    if let Some(stem) = stem
        && let Some(matched) = entries.iter().find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == stem || n.eq_ignore_ascii_case(stem))
        })
    {
        return Some(matched.clone());
    }

    if let Some(chromium) = entries
        .iter()
        .find(|p| p.file_name().and_then(|n| n.to_str()) == Some("Chromium"))
    {
        return Some(chromium.clone());
    }
    (entries.len() == 1).then(|| entries.into_iter().next()).flatten()
}

pub(crate) fn find_managed_binary(data_root: &Path) -> Option<ManagedBinary> {
    if let Some(override_bin) = env_override_binary() {
        return Some(override_bin);
    }
    for bundled_root in bundled_runtime_candidates() {
        if let Some(found) = scan_runtime_root(&bundled_root, true) {
            return Some(found);
        }
    }
    let managed_root = AppDirs::browser_runtime_root(data_root);
    find_in_browser_root(&managed_root, false)
}

pub(crate) fn locate_binary_in_dir(dir: &Path) -> Option<PathBuf> {
    if let Some(found) = locate_binary_direct(dir) {
        return Some(found);
    }
    let mut subdirs: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let name = entry.file_name();
            let name_str = name.to_str()?;
            if !path.is_dir() || name_str.starts_with('.') {
                return None;
            }
            Some(path)
        })
        .collect();
    subdirs.sort();
    for subdir in subdirs {
        if let Some(found) = locate_binary_direct(&subdir) {
            return Some(found);
        }
    }
    None
}

pub(crate) fn write_active_manifest(
    browser_root: &Path,
    version: &str,
    binary_path: &Path,
) -> Result<(), LaunchError> {
    let rel = binary_path.strip_prefix(browser_root).map_err(|_| {
        LaunchError::RuntimeExtract(format!(
            "managed binary outside runtime directory: {}",
            binary_path.display()
        ))
    })?;
    let rel_str = rel.to_string_lossy().replace('\\', "/");
    let manifest = ActiveRuntimeManifest {
        version: version.to_string(),
        binary_rel: rel_str,
    };
    let payload = serde_json::to_vec_pretty(&manifest)
        .map_err(|err| LaunchError::RuntimeExtract(format!("serialize manifest failed: {err}")))?;

    let tmp_path = browser_root.join(".active.json.tmp");
    let final_path = browser_root.join(ACTIVE_MANIFEST_FILE);
    fs::write(&tmp_path, payload)?;
    fs::rename(&tmp_path, &final_path)?;
    Ok(())
}

fn locate_binary_direct(dir: &Path) -> Option<PathBuf> {
    for rel in platform_relative_binary_paths() {
        let candidate = dir.join(rel);
        if let Some(resolved) = resolve_app_bundle_binary(&candidate) {
            return Some(resolved);
        }
    }
    None
}

fn read_plist_bundle_executable(plist_path: &Path) -> Option<String> {
    let raw = fs::read_to_string(plist_path).ok()?;
    let key_idx = raw.find("<key>CFBundleExecutable</key>")?;
    let after_key = &raw[key_idx + "<key>CFBundleExecutable</key>".len()..];
    let open = after_key.find("<string>")?;
    let after_open = &after_key[open + "<string>".len()..];
    let close = after_open.find("</string>")?;
    let value = after_open[..close].trim();
    if value.is_empty() || value.contains('/') || value.contains("..") {
        return None;
    }
    Some(value.to_string())
}

fn env_override_binary() -> Option<ManagedBinary> {
    let raw = std::env::var_os(ENV_MANAGED_BROWSER_BIN).filter(|v| !v.is_empty())?;
    let candidate = PathBuf::from(raw);
    if let Some(binary_path) = resolve_app_bundle_binary(&candidate) {
        return Some(ManagedBinary {
            version: "override".to_string(),
            binary_path,
            bundled: true,
        });
    }
    tracing::warn!(
        var = ENV_MANAGED_BROWSER_BIN,
        path = %candidate.display(),
        "managed browser override does not point to an executable binary"
    );
    None
}

fn bundled_runtime_candidates() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = AppDirs::bundled_runtime_dir() {
        dirs.push(dir);
    }
    #[cfg(target_os = "macos")]
    if let Ok(exe) = std::env::current_exe()
        && let Some(macos_dir) = exe.parent()
        && let Some(contents_dir) = macos_dir.parent()
    {
        let resources_runtime = contents_dir.join("Resources").join("runtime");
        if !dirs.contains(&resources_runtime) {
            dirs.push(resources_runtime);
        }
    }
    dirs
}

fn scan_runtime_root(runtime_root: &Path, bundled: bool) -> Option<ManagedBinary> {
    if !runtime_root.is_dir() {
        return None;
    }
    let browser_root = runtime_root.join("browser");
    if let Some(found) = find_in_browser_root(&browser_root, bundled) {
        return Some(found);
    }
    locate_binary_in_dir(runtime_root).map(|binary_path| ManagedBinary {
        version: "bundled".to_string(),
        binary_path,
        bundled,
    })
}

fn find_in_browser_root(browser_root: &Path, bundled: bool) -> Option<ManagedBinary> {
    if !browser_root.is_dir() {
        return None;
    }
    if let Some(active) = read_active_manifest(browser_root, bundled) {
        return Some(active);
    }
    if let Some(direct) = locate_binary_direct(browser_root) {
        return Some(ManagedBinary {
            version: if bundled { "bundled" } else { "local" }.to_string(),
            binary_path: direct,
            bundled,
        });
    }

    let mut versions: Vec<(String, PathBuf)> = fs::read_dir(browser_root)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_dir() {
                return None;
            }
            let name = entry.file_name().to_str()?.to_string();
            if name.starts_with('.') {
                return None;
            }
            Some((name, path))
        })
        .collect();

    versions.sort_by(|(a, _), (b, _)| compare_versions(b, a));

    for (version, dir) in versions {
        if let Some(binary_path) = locate_binary_in_dir(&dir) {
            return Some(ManagedBinary {
                version,
                binary_path,
                bundled,
            });
        }
    }
    None
}

fn read_active_manifest(browser_root: &Path, bundled: bool) -> Option<ManagedBinary> {
    let manifest_path = browser_root.join(ACTIVE_MANIFEST_FILE);
    let raw = fs::read_to_string(&manifest_path).ok()?;
    let manifest: ActiveRuntimeManifest = serde_json::from_str(&raw).ok()?;
    if manifest.binary_rel.contains("..") {
        return None;
    }
    let candidate = browser_root.join(&manifest.binary_rel);
    let binary_path = resolve_app_bundle_binary(&candidate)?;
    Some(ManagedBinary {
        version: manifest.version,
        binary_path,
        bundled,
    })
}

fn compare_versions(a: &str, b: &str) -> Ordering {
    let parse_parts = |v: &str| -> Vec<u64> {
        v.split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse().ok())
            .collect()
    };
    let a_parts = parse_parts(a);
    let b_parts = parse_parts(b);
    if !a_parts.is_empty() && !b_parts.is_empty() {
        return a_parts.cmp(&b_parts).then_with(|| a.cmp(b));
    }
    a.cmp(b)
}

#[cfg(target_os = "macos")]
fn platform_relative_binary_paths() -> &'static [&'static str] {
    &["bundle.noindex/Mimic Browser.app", "Mimic Browser.app", "Chromium.app"]
}

#[cfg(target_os = "windows")]
fn platform_relative_binary_paths() -> &'static [&'static str] {
    &["chrome.exe", "chromium.exe"]
}

#[cfg(target_os = "linux")]
fn platform_relative_binary_paths() -> &'static [&'static str] {
    &["chrome", "chromium"]
}
