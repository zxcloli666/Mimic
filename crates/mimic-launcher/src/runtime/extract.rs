use crate::error::LaunchError;
use crate::runtime::macos_bundle::{clear_macos_quarantine, extract_dmg_to_dir};
use crate::runtime::types::ArchiveFormat;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use zip::ZipArchive;

pub(crate) fn extract_archive_to_dir(
    archive_path: &Path,
    format: ArchiveFormat,
    dest_dir: &Path,
) -> Result<(), LaunchError> {
    match format {
        ArchiveFormat::Dmg => extract_dmg_to_dir(archive_path, dest_dir),
        ArchiveFormat::Zip => extract_zip_to_dir(archive_path, dest_dir),
        ArchiveFormat::TarXz => extract_tar_xz_to_dir(archive_path, dest_dir),
    }
}

pub(crate) fn extract_zip_to_dir(archive_path: &Path, dest_dir: &Path) -> Result<(), LaunchError> {
    fs::create_dir_all(dest_dir)?;
    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|err| LaunchError::RuntimeExtract(format!("invalid zip archive: {err}")))?;

    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|err| LaunchError::RuntimeExtract(format!("zip entry error: {err}")))?;
        let Some(rel_path) = entry.enclosed_name() else {
            return Err(LaunchError::RuntimeExtract(format!(
                "unsafe path in zip archive: {}",
                entry.name()
            )));
        };
        let out_path = dest_dir.join(&rel_path);

        if entry.is_dir() {
            fs::create_dir_all(&out_path)?;
            continue;
        }

        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }

        if entry.is_symlink() {
            extract_symlink(&mut entry, &out_path, dest_dir)?;
            continue;
        }

        let mut out_file = File::create(&out_path)?;
        io::copy(&mut entry, &mut out_file)?;
        apply_unix_permissions(&out_path, entry.unix_mode())?;
    }

    Ok(())
}

pub(crate) fn extract_tar_xz_to_dir(archive_path: &Path, dest_dir: &Path) -> Result<(), LaunchError> {
    fs::create_dir_all(dest_dir)?;

    let list = Command::new("tar")
        .arg("-tJf")
        .arg(archive_path)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| LaunchError::RuntimeExtract(format!("failed to invoke tar: {err}")))?;
    if !list.status.success() {
        let stderr = String::from_utf8_lossy(&list.stderr).trim().to_string();
        return Err(LaunchError::RuntimeExtract(format!(
            "tar archive listing failed: {stderr}"
        )));
    }
    let listing = String::from_utf8_lossy(&list.stdout);
    for entry in listing.lines() {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = Path::new(trimmed);
        if path.is_absolute()
            || path
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::RootDir))
        {
            return Err(LaunchError::RuntimeExtract(format!(
                "unsafe path in tar.xz archive: {trimmed}"
            )));
        }
    }

    let extract = Command::new("tar")
        .arg("-xJf")
        .arg(archive_path)
        .arg("-C")
        .arg(dest_dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| LaunchError::RuntimeExtract(format!("failed to invoke tar: {err}")))?;
    if !extract.status.success() {
        let stderr = String::from_utf8_lossy(&extract.stderr).trim().to_string();
        return Err(LaunchError::RuntimeExtract(format!(
            "tar.xz extraction failed: {stderr}"
        )));
    }

    Ok(())
}

pub(crate) fn prepare_extracted_runtime(
    staging_dir: &Path,
    binary_path: &Path,
) -> Result<(), LaunchError> {
    ensure_executable(binary_path)?;
    clear_macos_quarantine(staging_dir);
    Ok(())
}

pub(crate) fn swap_into_place(
    staging_dir: &Path,
    target_dir: &Path,
    browser_root: &Path,
    nonce: u64,
) -> Result<(), LaunchError> {
    if !target_dir.exists() {
        fs::rename(staging_dir, target_dir)?;
        return Ok(());
    }
    let backup = browser_root.join(format!(".old-{}-{nonce}", std::process::id()));
    fs::rename(target_dir, &backup)?;
    if let Err(err) = fs::rename(staging_dir, target_dir) {
        let _ = fs::rename(&backup, target_dir);
        return Err(err.into());
    }
    let _ = fs::remove_dir_all(&backup);
    Ok(())
}

fn extract_symlink<R: Read>(
    entry: &mut R,
    out_path: &Path,
    dest_dir: &Path,
) -> Result<(), LaunchError> {
    let mut target = String::new();
    entry
        .read_to_string(&mut target)
        .map_err(|err| LaunchError::RuntimeExtract(format!("invalid symlink target: {err}")))?;

    let target_path = Path::new(&target);
    if !is_safe_symlink_target(out_path, target_path, dest_dir) {
        return Err(LaunchError::RuntimeExtract(format!(
            "unsafe symlink target in archive: {target}"
        )));
    }

    if out_path.exists() || out_path.symlink_metadata().is_ok() {
        let _ = fs::remove_file(out_path);
    }

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target_path, out_path)?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        fs::write(out_path, target.as_bytes())?;
        Ok(())
    }
}

fn is_safe_symlink_target(link_path: &Path, target: &Path, root: &Path) -> bool {
    if target.is_absolute() {
        return false;
    }
    let base = link_path.parent().unwrap_or(root);
    let combined = base.join(target);
    let normalized = normalize_lexical(&combined);
    let normalized_root = normalize_lexical(root);
    normalized.starts_with(&normalized_root)
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(unix)]
fn apply_unix_permissions(path: &Path, mode: Option<u32>) -> Result<(), LaunchError> {
    use std::os::unix::fs::PermissionsExt;
    if let Some(raw_mode) = mode {
        let perm_bits = raw_mode & 0o777;
        if perm_bits != 0 {
            fs::set_permissions(path, fs::Permissions::from_mode(perm_bits))?;
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn apply_unix_permissions(_path: &Path, _mode: Option<u32>) -> Result<(), LaunchError> {
    Ok(())
}

#[cfg(unix)]
fn ensure_executable(path: &Path) -> Result<(), LaunchError> {
    use std::os::unix::fs::PermissionsExt;
    let meta = fs::metadata(path)?;
    let mode = meta.permissions().mode();
    if mode & 0o111 == 0 {
        fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o755))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn ensure_executable(_path: &Path) -> Result<(), LaunchError> {
    Ok(())
}
