//! "Close and clean": asks a program that is open to close so its cache can be cleaned. Only programs
//! named in a cleaner's `exes` list are ever touched, never system programs, security software or Swish.
//! The program gets a polite close request first; killing it needs a second, separate decision.
use crate::util::quiet;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

/// Programs that must never be closed from here, even if a rule file names them.
const NEVER: [&str; 24] = [
    "explorer.exe",
    "svchost.exe",
    "csrss.exe",
    "winlogon.exe",
    "lsass.exe",
    "services.exe",
    "smss.exe",
    "wininit.exe",
    "dwm.exe",
    "system",
    "registry",
    "sihost.exe",
    "fontdrvhost.exe",
    "ctfmon.exe",
    "taskhostw.exe",
    "runtimebroker.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "securityhealthservice.exe",
    "msmpeng.exe",
    "nissrv.exe",
    "swish.exe",
    "taskmgr.exe",
];

/// True for a plain program name such as `chrome.exe` that is not on the never-list.
pub fn allowed(exe: &str) -> bool {
    let e = exe.to_lowercase();
    e.ends_with(".exe")
        && e.len() > 4
        && e.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' ' | '(' | ')'))
        && !NEVER.contains(&e.as_str())
}

#[cfg(test)]
fn is_running(exe: &str) -> bool {
    crate::clean::running_exes().contains(&exe.to_lowercase())
}

/// Full paths of the running copies of `exe`, to offer "open again" afterwards.
pub fn paths(exe: &str) -> Vec<PathBuf> {
    if !allowed(exe) {
        return vec![];
    }
    let stem = exe.trim_end_matches(".exe").trim_end_matches(".EXE");
    let Ok(o) = quiet(Command::new("powershell").args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Process -Name $env:SW_PROC -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Path -Unique",
    ]).env("SW_PROC", stem))
    .output() else {
        return vec![];
    };
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(|l| PathBuf::from(l.trim()))
        .filter(|p| p.is_file())
        .collect()
}

/// Asks each program to close (like clicking the X on its windows) and waits up to `wait` for it. With
/// `force`, ends it instead: unsaved work in it is lost. Returns the programs that are still running.
pub fn close(exes: &[String], force: bool, wait: Duration) -> Vec<String> {
    let list: Vec<&String> = exes.iter().filter(|e| allowed(e)).collect();
    for e in &list {
        let mut c = Command::new("taskkill");
        if force {
            c.arg("/F");
        }
        let _ = quiet(c.args(["/IM", e.as_str()])).output();
    }
    let end = Instant::now() + wait;
    loop {
        let running = crate::clean::running_exes();
        let left: Vec<String> = list
            .iter()
            .filter(|e| running.contains(&e.to_lowercase()))
            .map(|e| e.to_string())
            .collect();
        if left.is_empty() || Instant::now() >= end {
            return left;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_programs_and_odd_names_are_refused() {
        for bad in [
            "explorer.exe",
            "SVCHOST.EXE",
            "swish.exe",
            "MsMpEng.exe",
            "system",
            "a;b.exe",
            "..\\x.exe",
            "x.exe & calc",
            ".exe",
            "notepad",
        ] {
            assert!(!allowed(bad), "{bad} must be refused");
        }
        for good in ["chrome.exe", "Code.exe", "my app.exe"] {
            assert!(allowed(good), "{good}");
        }
    }

    /// A console program has no window to close: the polite request fails, forcing works. Uses a copy
    /// of ping.exe in TEMP, never a real program of the user.
    #[test]
    fn a_program_that_ignores_the_request_needs_the_force_step() {
        let sys = std::env::var("SystemRoot").unwrap();
        let exe = std::env::temp_dir().join("swish_closer_test.exe");
        if std::fs::copy(format!(r"{sys}\System32\PING.EXE"), &exe).is_err() {
            return;
        }
        let mut child = Command::new(&exe)
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let name = vec!["swish_closer_test.exe".to_string()];
        std::thread::sleep(Duration::from_millis(800));
        assert!(is_running(&name[0]));
        let left = close(&name, false, Duration::from_secs(2));
        assert_eq!(
            left, name,
            "a polite request cannot close a console program"
        );
        let left = close(&name, true, Duration::from_secs(5));
        assert!(left.is_empty(), "force closes it: {left:?}");
        let _ = child.wait();
        let _ = std::fs::remove_file(&exe);
    }
}
