use crate::error::LaunchError;
use mimic_core::ProfilePaths;
use serde_json::{Map, Value};
use std::fs;
use std::path::Path;
use std::process::Child;
#[cfg(unix)]
use std::time::{Duration, Instant};

const SINGLETON_FILES: [&str; 3] = ["SingletonLock", "SingletonSocket", "SingletonCookie"];
#[cfg(unix)]
const GRACEFUL_EXIT_TIMEOUT: Duration = Duration::from_secs(2);
#[cfg(unix)]
const EXIT_POLL_INTERVAL: Duration = Duration::from_millis(50);

pub fn prepare_profile_dir(user_data_dir: &Path, profile_name: &str) -> Result<(), LaunchError> {
    prepare_profile_dir_with_downloads(user_data_dir, profile_name, None)
}

pub fn prepare_profile_sandbox(
    paths: &ProfilePaths,
    profile_name: &str,
) -> Result<(), LaunchError> {
    fs::create_dir_all(&paths.sandbox_downloads)?;
    prepare_profile_dir_with_downloads(
        &paths.browser_data_dir,
        profile_name,
        Some(&paths.sandbox_downloads),
    )
}

fn prepare_profile_dir_with_downloads(
    user_data_dir: &Path,
    profile_name: &str,
    downloads_dir: Option<&Path>,
) -> Result<(), LaunchError> {
    fs::create_dir_all(user_data_dir)?;
    cleanup_stale_singletons(user_data_dir);
    patch_preferences(user_data_dir, Some(profile_name), downloads_dir)?;
    patch_local_state(user_data_dir)?;
    Ok(())
}

pub fn mark_profile_clean_exit(user_data_dir: &Path) {
    let _ = patch_preferences(user_data_dir, None, None);
}

fn patch_preferences(
    user_data_dir: &Path,
    profile_name: Option<&str>,
    downloads_dir: Option<&Path>,
) -> Result<(), LaunchError> {
    let default_dir = user_data_dir.join("Default");
    fs::create_dir_all(&default_dir)?;
    let prefs_path = default_dir.join("Preferences");

    let mut root = read_json_object(&prefs_path);

    let profile_obj = ensure_object(&mut root, "profile");
    profile_obj.insert("exit_type".to_string(), Value::String("Normal".to_string()));
    profile_obj.insert("exited_cleanly".to_string(), Value::Bool(true));
    if let Some(name) = profile_name.map(str::trim).filter(|n| !n.is_empty()) {
        profile_obj.insert("name".to_string(), Value::String(name.to_string()));
    }
    profile_obj.insert("password_manager_enabled".to_string(), Value::Bool(false));

    let browser_obj = ensure_object(&mut root, "browser");
    browser_obj.insert("has_seen_welcome_page".to_string(), Value::Bool(true));
    browser_obj.insert("check_default_browser".to_string(), Value::Bool(false));

    let translate_obj = ensure_object(&mut root, "translate");
    translate_obj.insert("enabled".to_string(), Value::Bool(false));

    let bg_obj = ensure_object(&mut root, "background_mode");
    bg_obj.insert("enabled".to_string(), Value::Bool(false));

    if let Some(dl_dir) = downloads_dir {
        let dl_str = dl_dir.display().to_string();
        let download_obj = ensure_object(&mut root, "download");
        download_obj.insert(
            "default_directory".to_string(),
            Value::String(dl_str.clone()),
        );
        download_obj.insert("directory_upgrade".to_string(), Value::Bool(true));

        let savefile_obj = ensure_object(&mut root, "savefile");
        savefile_obj.insert("default_directory".to_string(), Value::String(dl_str));
    }

    root.insert("credentials_enable_service".to_string(), Value::Bool(false));

    write_json_atomic(&prefs_path, &default_dir.join(".Preferences.tmp"), root)
}

fn patch_local_state(user_data_dir: &Path) -> Result<(), LaunchError> {
    let state_path = user_data_dir.join("Local State");
    let mut root = read_json_object(&state_path);
    let bg_obj = ensure_object(&mut root, "background_mode");
    bg_obj.insert("enabled".to_string(), Value::Bool(false));
    write_json_atomic(&state_path, &user_data_dir.join(".LocalState.tmp"), root)
}

fn write_json_atomic(
    target_path: &Path,
    tmp_path: &Path,
    root: Map<String, Value>,
) -> Result<(), LaunchError> {
    let payload = serde_json::to_vec(&Value::Object(root)).map_err(|err| {
        LaunchError::Io(std::io::Error::other(format!(
            "failed to serialize profile preferences: {err}"
        )))
    })?;
    fs::write(tmp_path, payload)?;
    fs::rename(tmp_path, target_path)?;
    Ok(())
}

fn read_json_object(path: &Path) -> Map<String, Value> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Map::new();
    };
    match serde_json::from_str::<Value>(&raw) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

fn ensure_object<'a>(root: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    let needs_object = !matches!(root.get(key), Some(Value::Object(_)));
    if needs_object {
        root.insert(key.to_string(), Value::Object(Map::new()));
    }
    match root.get_mut(key) {
        Some(Value::Object(map)) => map,
        _ => unreachable!("inserted object must exist"),
    }
}

fn cleanup_stale_singletons(user_data_dir: &Path) {
    let lock_path = user_data_dir.join("SingletonLock");
    if lock_path.symlink_metadata().is_ok()
        && let Some(pid) = parse_singleton_lock_pid(&lock_path)
        && is_pid_alive(pid)
    {
        return;
    }

    for name in SINGLETON_FILES {
        let path = user_data_dir.join(name);
        if path.symlink_metadata().is_ok() {
            let _ = fs::remove_file(&path);
        }
    }
}

fn parse_singleton_lock_pid(lock_path: &Path) -> Option<u32> {
    let target = fs::read_link(lock_path).ok()?;
    let text = target.to_str()?;
    let (_, pid_str) = text.rsplit_once('-')?;
    pid_str.parse::<u32>().ok().filter(|pid| *pid > 0)
}

#[cfg(unix)]
fn is_pid_alive(pid: u32) -> bool {
    use std::process::{Command, Stdio};
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub fn terminate_child_gracefully(child: &mut Child) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }

    #[cfg(unix)]
    {
        use std::process::{Command, Stdio};
        let pid = child.id();
        let _ = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        let deadline = Instant::now() + GRACEFUL_EXIT_TIMEOUT;
        while Instant::now() < deadline {
            match child.try_wait() {
                Ok(Some(_)) | Err(_) => return,
                Ok(None) => std::thread::sleep(EXIT_POLL_INTERVAL),
            }
        }
    }

    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(not(unix))]
fn is_pid_alive(_pid: u32) -> bool {
    false
}
