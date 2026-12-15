#[cfg(any(unix, windows))]
use std::time::{Duration, Instant};

#[cfg(unix)]
const EPERM: i32 = 1;
#[cfg(unix)]
const SIGTERM: i32 = 15;
#[cfg(unix)]
const SIGKILL: i32 = 9;
#[cfg(any(unix, windows))]
const GRACEFUL_EXIT_TIMEOUT: Duration = Duration::from_secs(2);
#[cfg(any(unix, windows))]
const EXIT_POLL_INTERVAL: Duration = Duration::from_millis(50);

#[cfg(unix)]
unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

#[cfg(unix)]
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    let ret = unsafe { kill(pid as i32, 0) };
    if ret == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(EPERM)
}

#[cfg(unix)]
pub(crate) fn send_sigterm(pid: u32) {
    if pid > 0 && pid <= i32::MAX as u32 {
        unsafe {
            kill(pid as i32, SIGTERM);
        }
    }
}

#[cfg(unix)]
pub fn terminate_pid_gracefully(pid: u32) {
    if !is_pid_alive(pid) || pid > i32::MAX as u32 {
        return;
    }
    unsafe {
        kill(pid as i32, SIGTERM);
    }
    let deadline = Instant::now() + GRACEFUL_EXIT_TIMEOUT;
    while Instant::now() < deadline {
        if !is_pid_alive(pid) {
            return;
        }
        std::thread::sleep(EXIT_POLL_INTERVAL);
    }
    unsafe {
        kill(pid as i32, SIGKILL);
    }
    let kill_deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < kill_deadline {
        if !is_pid_alive(pid) {
            return;
        }
        std::thread::sleep(EXIT_POLL_INTERVAL);
    }
}

#[cfg(windows)]
pub fn is_pid_alive(pid: u32) -> bool {
    use std::process::{Command, Stdio};
    if pid == 0 {
        return false;
    }
    let filter = format!("PID eq {pid}");
    let Ok(output) = Command::new("tasklist")
        .args(["/FI", &filter, "/FO", "CSV", "/NH"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let needle = format!(",\"{pid}\",");
    String::from_utf8_lossy(&output.stdout).contains(&needle)
}

#[cfg(windows)]
pub fn terminate_pid_gracefully(pid: u32) {
    use std::process::{Command, Stdio};
    if !is_pid_alive(pid) {
        return;
    }
    let pid_str = pid.to_string();
    let _ = Command::new("taskkill")
        .args(["/PID", &pid_str])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let deadline = Instant::now() + GRACEFUL_EXIT_TIMEOUT;
    while Instant::now() < deadline {
        if !is_pid_alive(pid) {
            return;
        }
        std::thread::sleep(EXIT_POLL_INTERVAL);
    }
    let _ = Command::new("taskkill")
        .args(["/F", "/PID", &pid_str])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(not(any(unix, windows)))]
pub fn is_pid_alive(_pid: u32) -> bool {
    false
}

#[cfg(not(any(unix, windows)))]
pub fn terminate_pid_gracefully(_pid: u32) {}
