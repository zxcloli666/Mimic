use crate::error::LaunchError;
use std::path::Path;

#[cfg(target_os = "macos")]
const BRANDED_APP_DIR: &str = "Mimic Browser.app";
#[cfg(target_os = "macos")]
const NOINDEX_BUNDLE_DIR: &str = "bundle.noindex";
#[cfg(target_os = "macos")]
const BRANDED_APP_NAME: &str = "Mimic Browser";
#[cfg(target_os = "macos")]
const BRANDED_ICON_FILE: &str = "app.icns";
#[cfg(target_os = "macos")]
const MIMIC_APP_ICNS: &[u8] = include_bytes!("../../../../assets/icons/mimic.icns");

#[cfg(target_os = "macos")]
pub(crate) fn extract_dmg_to_dir(dmg_path: &Path, dest_dir: &Path) -> Result<(), LaunchError> {
    use std::fs;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};

    static MOUNT_NONCE: AtomicU64 = AtomicU64::new(1);

    fs::create_dir_all(dest_dir)?;
    let nonce = MOUNT_NONCE.fetch_add(1, Ordering::Relaxed);
    let mount_parent = dest_dir.parent().unwrap_or(dest_dir);
    let mount_point = mount_parent.join(format!(".mimic-dmg-mount-{}-{nonce}", std::process::id()));
    fs::create_dir_all(&mount_point)?;

    let attach = Command::new("hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-mountpoint"])
        .arg(&mount_point)
        .arg(dmg_path)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| LaunchError::RuntimeExtract(format!("failed to invoke hdiutil: {err}")))?;

    if !attach.status.success() {
        let _ = fs::remove_dir_all(&mount_point);
        let stderr = String::from_utf8_lossy(&attach.stderr).trim().to_string();
        return Err(LaunchError::RuntimeExtract(format!(
            "hdiutil attach failed: {stderr}"
        )));
    }

    let _guard = DmgMountGuard {
        mount_point: mount_point.clone(),
    };

    let src_app = find_app_bundle_in_dir(&mount_point).ok_or_else(|| {
        LaunchError::RuntimeExtract(format!(
            "mounted dmg at {} does not contain an .app bundle",
            mount_point.display()
        ))
    })?;

    let bundle_parent = dest_dir.join(NOINDEX_BUNDLE_DIR);
    fs::create_dir_all(&bundle_parent)?;
    let dst_app = bundle_parent.join(BRANDED_APP_DIR);
    if dst_app.exists() {
        fs::remove_dir_all(&dst_app)?;
    }

    let copy = Command::new("/bin/cp")
        .arg("-pPR")
        .arg(&src_app)
        .arg(&dst_app)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| LaunchError::RuntimeExtract(format!("failed to copy app bundle: {err}")))?;

    if !copy.status.success() {
        let stderr = String::from_utf8_lossy(&copy.stderr).trim().to_string();
        return Err(LaunchError::RuntimeExtract(format!(
            "copy app bundle failed: {stderr}"
        )));
    }

    rebrand_macos_app_bundle(&dst_app)?;
    unregister_from_launch_services(&dst_app);
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn extract_dmg_to_dir(_dmg_path: &Path, _dest_dir: &Path) -> Result<(), LaunchError> {
    Err(LaunchError::UnsupportedPlatform(
        "dmg extraction is only supported on macOS".to_string(),
    ))
}

#[cfg(target_os = "macos")]
pub(crate) fn rebrand_macos_app_bundle(app_path: &Path) -> Result<(), LaunchError> {
    use std::fs;
    use std::process::{Command, Stdio};

    clear_macos_quarantine(app_path);

    let plist_path = app_path.join("Contents").join("Info.plist");
    if plist_path.is_file() {
        patch_plist_brand_names(&plist_path)?;
        patch_plist_icon_keys(&plist_path)?;
    }

    let resources_dir = app_path.join("Contents").join("Resources");
    fs::create_dir_all(&resources_dir)?;
    fs::write(resources_dir.join(BRANDED_ICON_FILE), MIMIC_APP_ICNS)?;

    if resources_dir.is_dir()
        && let Ok(entries) = fs::read_dir(&resources_dir)
    {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("lproj"))
            {
                let strings_file = path.join("InfoPlist.strings");
                if strings_file.is_file() {
                    let _ = patch_plist_brand_names(&strings_file);
                }
            }
        }
    }

    let _ = Command::new("xattr")
        .arg("-cr")
        .arg(app_path)
        .stdin(Stdio::null())
        .status();

    let sign = Command::new("codesign")
        .args(["--force", "--deep", "--sign", "-"])
        .arg(app_path)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| LaunchError::RuntimeExtract(format!("failed to invoke codesign: {err}")))?;

    if !sign.status.success() {
        let stderr = String::from_utf8_lossy(&sign.stderr).trim().to_string();
        return Err(LaunchError::RuntimeExtract(format!(
            "ad-hoc codesign failed: {stderr}"
        )));
    }

    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn clear_macos_quarantine(dir: &Path) {
    use std::process::{Command, Stdio};
    let _ = Command::new("xattr")
        .args(["-dr", "com.apple.quarantine"])
        .arg(dir)
        .stdin(Stdio::null())
        .status();
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn clear_macos_quarantine(_dir: &Path) {}

#[cfg(target_os = "macos")]
pub(crate) fn mark_runtime_noindex(runtime_root: &Path) {
    let marker = runtime_root.join(".metadata_never_index");
    if !marker.exists() {
        let _ = std::fs::write(&marker, b"");
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn mark_runtime_noindex(_runtime_root: &Path) {}

#[cfg(target_os = "macos")]
pub(crate) fn unregister_from_launch_services(path: &Path) {
    use std::process::{Command, Stdio};
    const LSREGISTER: &str =
        "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
    let app_bundle = path
        .ancestors()
        .find(|p| {
            p.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        })
        .unwrap_or(path);
    let _ = Command::new(LSREGISTER)
        .arg("-u")
        .arg(app_bundle)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn unregister_from_launch_services(_path: &Path) {}

#[cfg(target_os = "macos")]
fn patch_plist_brand_names(plist_path: &Path) -> Result<(), LaunchError> {
    use std::process::{Command, Stdio};

    for key in ["CFBundleDisplayName", "CFBundleName"] {
        let out = Command::new("plutil")
            .args(["-replace", key, "-string", BRANDED_APP_NAME])
            .arg(plist_path)
            .stdin(Stdio::null())
            .output()
            .map_err(|err| {
                LaunchError::RuntimeExtract(format!("failed to invoke plutil: {err}"))
            })?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(LaunchError::RuntimeExtract(format!(
                "plutil failed for {key} on {}: {stderr}",
                plist_path.display()
            )));
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn patch_plist_icon_keys(plist_path: &Path) -> Result<(), LaunchError> {
    use std::process::{Command, Stdio};

    let out = Command::new("plutil")
        .args(["-replace", "CFBundleIconFile", "-string", BRANDED_ICON_FILE])
        .arg(plist_path)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| LaunchError::RuntimeExtract(format!("failed to invoke plutil: {err}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(LaunchError::RuntimeExtract(format!(
            "plutil failed for CFBundleIconFile on {}: {stderr}",
            plist_path.display()
        )));
    }

    let _ = Command::new("plutil")
        .args(["-remove", "CFBundleIconName"])
        .arg(plist_path)
        .stdin(Stdio::null())
        .status();

    Ok(())
}

#[cfg(target_os = "macos")]
fn find_app_bundle_in_dir(dir: &Path) -> Option<std::path::PathBuf> {
    let preferred = dir.join("Chromium.app");
    if preferred.is_dir() {
        return Some(preferred);
    }
    std::fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
        let path = entry.path();
        let is_app = path.is_dir()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("app"));
        is_app.then_some(path)
    })
}

#[cfg(target_os = "macos")]
struct DmgMountGuard {
    mount_point: std::path::PathBuf,
}

#[cfg(target_os = "macos")]
impl Drop for DmgMountGuard {
    fn drop(&mut self) {
        use std::process::{Command, Stdio};
        let detached = Command::new("hdiutil")
            .arg("detach")
            .arg(&self.mount_point)
            .arg("-quiet")
            .stdin(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !detached {
            let _ = Command::new("hdiutil")
                .arg("detach")
                .arg("-force")
                .arg(&self.mount_point)
                .arg("-quiet")
                .stdin(Stdio::null())
                .status();
        }
        let _ = std::fs::remove_dir(&self.mount_point);
    }
}
