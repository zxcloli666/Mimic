use crate::{LaunchManager, ManagedBinary, build_launch_spec, prepare_profile_sandbox};
use mimic_core::{
    EnginePreference, FingerprintSpec, Profile, ProfileId, ProfilePaths, ProxyConfig,
    TargetBrowser, TargetOs,
};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn make_profile(id: &str) -> Profile {
    Profile {
        id: ProfileId::from(id),
        name: format!("Sandbox {id}"),
        folder: None,
        tags: Vec::new(),
        notes: String::new(),
        engine: EnginePreference::Auto,
        proxy: ProxyConfig::direct(),
        fingerprint: FingerprintSpec::preset(TargetBrowser::Chrome, TargetOs::MacOs, 77),
        created_at: 1_700_000_000,
        updated_at: 1_700_000_000,
        last_launched_at: None,
    }
}

fn env_map(env: &[(String, String)]) -> HashMap<&str, &str> {
    env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
}

#[test]
fn profile_paths_creates_complete_sandbox_tree() {
    let dir = TempDir::new().unwrap();
    let paths = ProfilePaths::for_profile(dir.path(), &ProfileId::from("sb-1")).unwrap();
    paths.ensure_dirs().unwrap();

    for sub in [
        &paths.sandbox_root,
        &paths.sandbox_home,
        &paths.sandbox_tmp,
        &paths.sandbox_downloads,
        &paths.sandbox_crashpad,
        &paths.sandbox_xdg_config,
        &paths.sandbox_xdg_cache,
        &paths.sandbox_xdg_data,
        &paths.sandbox_xdg_state,
    ] {
        assert!(sub.starts_with(&paths.sandbox_root));
        assert!(sub.is_dir(), "missing sandbox dir: {}", sub.display());
    }

    #[cfg(target_os = "macos")]
    for rel in [
        "Library/Application Support",
        "Library/Caches",
        "Library/Preferences",
        "Library/Saved Application State",
        "Downloads",
        "Desktop",
    ] {
        assert!(paths.sandbox_home.join(rel).is_dir(), "missing macOS subdir: {rel}");
    }
}

#[test]
fn launch_spec_confines_env_flags_and_cwd_inside_sandbox() {
    let dir = TempDir::new().unwrap();
    let paths = ProfilePaths::for_profile(dir.path(), &ProfileId::from("sb-2")).unwrap();
    let profile = make_profile("sb-2");
    let binary = ManagedBinary {
        version: "159.0.8154.58-1.1".to_string(),
        binary_path: dir.path().join("runtime/browser/159/chrome"),
        bundled: false,
    };

    let spec = build_launch_spec(&profile, &paths, &binary, 48888, None, None);
    let env = env_map(&spec.env);

    assert_eq!(spec.working_dir, paths.sandbox_home);
    assert!(spec.working_dir.starts_with(&paths.sandbox_root));
    assert_eq!(env.get("TZ").copied(), Some(profile.fingerprint.timezone.as_str()));

    #[cfg(unix)]
    for (key, expected) in [
        ("HOME", &paths.sandbox_home),
        ("TMPDIR", &paths.sandbox_tmp),
        ("TEMP", &paths.sandbox_tmp),
        ("TMP", &paths.sandbox_tmp),
        ("XDG_CONFIG_HOME", &paths.sandbox_xdg_config),
        ("XDG_CACHE_HOME", &paths.sandbox_xdg_cache),
        ("XDG_DATA_HOME", &paths.sandbox_xdg_data),
        ("XDG_STATE_HOME", &paths.sandbox_xdg_state),
        ("XDG_DOWNLOAD_DIR", &paths.sandbox_downloads),
    ] {
        let p = Path::new(env.get(key).unwrap_or_else(|| panic!("missing env {key}")));
        assert_eq!(p, expected.as_path(), "mismatch for {key}");
        assert!(p.starts_with(&paths.sandbox_root), "{key} escapes sandbox");
    }

    #[cfg(target_os = "macos")]
    {
        assert_eq!(Path::new(env["CFFIXED_USER_HOME"]), paths.sandbox_home.as_path());
        assert_eq!(Path::new(env["MAC_CHROMIUM_TMPDIR"]), paths.sandbox_tmp.as_path());
        assert!(spec.args.contains(&"--use-mock-keychain".to_string()));
        assert!(spec.args.contains(&"--disable-metal-shader-cache".to_string()));
    }

    assert!(spec.args.contains(&format!("--user-data-dir={}", paths.browser_data_dir.display())));
    assert!(spec.args.contains(&format!("--disk-cache-dir={}", paths.cache_dir.display())));
    assert!(spec.args.contains(&format!("--crash-dumps-dir={}", paths.sandbox_crashpad.display())));
    assert!(spec.args.contains(&"--disable-breakpad".to_string()));
    assert!(spec.args.contains(&"--disable-background-mode".to_string()));
    assert!(spec.args.contains(&"--disable-component-update".to_string()));
    assert!(spec.args.contains(&"--password-store=basic".to_string()));
}

#[test]
fn prepare_profile_sandbox_locks_downloads_and_background_mode() {
    let dir = TempDir::new().unwrap();
    let paths = ProfilePaths::for_profile(dir.path(), &ProfileId::from("sb-prefs")).unwrap();
    paths.ensure_dirs().unwrap();

    let default_dir = paths.browser_data_dir.join("Default");
    fs::create_dir_all(&default_dir).unwrap();
    fs::write(default_dir.join("Preferences"), r#"{"hardware_acceleration_mode":{"enabled":true}}"#)
        .unwrap();

    prepare_profile_sandbox(&paths, "Isolated Profile").unwrap();

    let prefs: Value =
        serde_json::from_str(&fs::read_to_string(default_dir.join("Preferences")).unwrap()).unwrap();
    let dl = paths.sandbox_downloads.display().to_string();
    assert_eq!(prefs["download"]["default_directory"], dl);
    assert_eq!(prefs["savefile"]["default_directory"], dl);
    assert_eq!(prefs["background_mode"]["enabled"], false);
    assert_eq!(prefs["hardware_acceleration_mode"]["enabled"], true);

    let local_state: Value = serde_json::from_str(
        &fs::read_to_string(paths.browser_data_dir.join("Local State")).unwrap(),
    )
    .unwrap();
    assert_eq!(local_state["background_mode"]["enabled"], false);
}

#[cfg(unix)]
#[tokio::test]
async fn launch_manager_spawns_child_with_sandbox_env_and_cwd() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new().unwrap();
    let report = dir.path().join("env_report.txt");
    let stub = dir.path().join("stub-sandbox-check");
    let script = format!(
        "#!/bin/sh\nprintf 'PWD=%s\\nHOME=%s\\nTMPDIR=%s\\nXDG_CONFIG_HOME=%s\\nXDG_CACHE_HOME=%s\\nXDG_DATA_HOME=%s\\nXDG_STATE_HOME=%s\\nXDG_DOWNLOAD_DIR=%s\\n' \"$(pwd)\" \"$HOME\" \"$TMPDIR\" \"$XDG_CONFIG_HOME\" \"$XDG_CACHE_HOME\" \"$XDG_DATA_HOME\" \"$XDG_STATE_HOME\" \"$XDG_DOWNLOAD_DIR\" > \"{}\"\nexec sleep 30\n",
        report.display()
    );
    fs::write(&stub, script).unwrap();
    let mut perms = fs::metadata(&stub).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&stub, perms).unwrap();

    let binary = ManagedBinary {
        version: "159.0.8154.58-1.1".to_string(),
        binary_path: stub,
        bundled: false,
    };
    let profile = make_profile("sb-proc");
    let paths = ProfilePaths::for_profile(dir.path(), &profile.id).unwrap();
    let manager = LaunchManager::new(dir.path().to_path_buf());
    manager.launch_profile_with_binary(&profile, &paths, None, &binary).await.unwrap();

    for _ in 0..40 {
        if fs::metadata(&report).map(|m| m.len() > 0).unwrap_or(false) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    let content = fs::read_to_string(&report).expect("child env report written");
    let parsed: HashMap<&str, &str> = content.lines().filter_map(|l| l.split_once('=')).collect();
    assert_eq!(fs::canonicalize(parsed["PWD"]).unwrap(), fs::canonicalize(&paths.sandbox_home).unwrap());
    assert_eq!(Path::new(parsed["HOME"]), paths.sandbox_home.as_path());
    assert_eq!(Path::new(parsed["TMPDIR"]), paths.sandbox_tmp.as_path());
    assert_eq!(Path::new(parsed["XDG_CONFIG_HOME"]), paths.sandbox_xdg_config.as_path());
    assert_eq!(Path::new(parsed["XDG_CACHE_HOME"]), paths.sandbox_xdg_cache.as_path());
    assert_eq!(Path::new(parsed["XDG_DATA_HOME"]), paths.sandbox_xdg_data.as_path());
    assert_eq!(Path::new(parsed["XDG_STATE_HOME"]), paths.sandbox_xdg_state.as_path());
    assert_eq!(Path::new(parsed["XDG_DOWNLOAD_DIR"]), paths.sandbox_downloads.as_path());
    assert!(manager.stop_profile(&profile.id).await.unwrap());
}

#[cfg(target_os = "macos")]
fn descendant_pids(root_pid: u32) -> Vec<u32> {
    let out = std::process::Command::new("ps").args(["-axo", "pid=,ppid="]).output().unwrap();
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let mut p = line.split_whitespace();
        if let (Some(pid), Some(ppid)) = (
            p.next().and_then(|s| s.parse().ok()),
            p.next().and_then(|s| s.parse().ok()),
        ) {
            children.entry(ppid).or_default().push(pid);
        }
    }
    let (mut result, mut stack) = (Vec::new(), vec![root_pid]);
    while let Some(pid) = stack.pop() {
        result.push(pid);
        if let Some(kids) = children.get(&pid) {
            stack.extend(kids.iter().copied());
        }
    }
    result
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "requires installed Mimic Browser.app and macOS lsof"]
async fn live_macos_sandbox_isolation_lsof_audit() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hits_srv = hits.clone();
    let server = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let h = hits_srv.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let _ = sock.read(&mut buf).await;
                h.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let body = "<html><body><h1>Mimic Sandbox OK</h1></body></html>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(), body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    let data_root = mimic_core::AppDirs::default_data_root();
    let dir = TempDir::new().unwrap();
    let profile = make_profile("live-sandbox-audit");
    let paths = ProfilePaths::for_profile(dir.path(), &profile.id).unwrap();
    let manager = LaunchManager::new(data_root);
    let url = format!("http://127.0.0.1:{port}/");

    let session = manager.launch_profile(&profile, &paths, Some(&url)).await.expect("launch browser");
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;

    let pids = descendant_pids(session.pid);
    let pid_arg = pids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
    let lsof = std::process::Command::new("lsof")
        .args(["-n", "-P", "-F", "pfatn", "-p", &pid_arg])
        .output()
        .expect("run lsof");
    let canon_root = fs::canonicalize(&paths.root_dir).unwrap();

    let (mut cur_pid, mut access, mut ftype, mut leaks, mut in_sandbox) =
        (String::new(), String::new(), String::new(), Vec::new(), 0usize);
    for line in String::from_utf8_lossy(&lsof.stdout).lines() {
        match line.chars().next() {
            Some('p') => cur_pid = line[1..].to_string(),
            Some('f') => { access.clear(); ftype.clear(); }
            Some('a') => access = line[1..].to_string(),
            Some('t') => ftype = line[1..].to_string(),
            Some('n') if (ftype == "REG" || ftype == "VREG") && (access == "w" || access == "u") => {
                let name = &line[1..];
                let canon = fs::canonicalize(name).unwrap_or_else(|_| PathBuf::from(name));
                if canon.starts_with(&canon_root) {
                    in_sandbox += 1;
                } else {
                    leaks.push(format!("pid={cur_pid} mode={access} path={name}"));
                }
            }
            _ => {}
        }
    }

    let page_hits = hits.load(std::sync::atomic::Ordering::SeqCst);
    println!("LSOF_AUDIT pids={} page_hits={} writable_in_sandbox={} leaks={}", pids.len(), page_hits, in_sandbox, leaks.len());
    for leak in &leaks {
        println!("LEAK: {leak}");
    }

    assert!(manager.stop_profile(&profile.id).await.unwrap());
    server.abort();
    assert!(page_hits > 0, "browser did not load local test page");
    assert!(in_sandbox > 0, "expected writable files inside profile sandbox");
    assert!(leaks.is_empty(), "writable files escaped profile sandbox:\n{}", leaks.join("\n"));
}
