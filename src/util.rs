use std::io::{self, Write};
use std::path::PathBuf;

/// Expands %VAR% references. Unknown variables are left untouched.
pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('%') {
            Some(j) => {
                let name = &after[..j];
                match std::env::var(name) {
                    Ok(v) if !name.is_empty() => out.push_str(&v),
                    _ => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[j + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Extracts the program path from a command line such as `"C:\a b\x.exe" /S`.
/// Returns None unless the path is absolute: unparseable means "do not touch".
pub fn parse_exe(cmd: &str) -> Option<PathBuf> {
    let c = expand_env(cmd.trim());
    let p = match c.strip_prefix('"') {
        Some(r) => r.split('"').next()?.to_string(),
        None => {
            // the earliest known file extension ends the path, so arguments are cut off
            let l = c.to_ascii_lowercase();
            let end = [
                ".exe", ".dll", ".ocx", ".sys", ".tlb", ".wav", ".cpl", ".scr",
            ]
            .iter()
            .filter_map(|e| l.find(e).map(|i| i + e.len()))
            .min()?;
            c[..end].to_string()
        }
    };
    let p = PathBuf::from(p.trim());
    p.is_absolute().then_some(p)
}

/// True only when the OS positively says the path is missing (not on access errors),
/// and its drive is present: a disconnected network or removable drive is not "missing".
pub fn is_missing(p: &std::path::Path) -> bool {
    let root: PathBuf = p.components().take(2).collect();
    matches!(p.try_exists(), Ok(false)) && matches!(root.try_exists(), Ok(true))
}

/// Runs a helper program without flashing a console window (the app itself has none).
pub fn quiet(c: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}

/// True for paths inside the Windows folder, which Windows itself manages.
pub fn in_windows_dir(p: &std::path::Path) -> bool {
    std::env::var_os("WINDIR").is_some_and(|w| {
        let w = w.to_string_lossy().to_lowercase();
        let w = w.trim_end_matches('\\');
        let p = p.to_string_lossy().to_lowercase();
        // whole folder names only: C:\Windows.old and C:\Windows10Upgrade are not C:\Windows
        p == w || p.strip_prefix(w).is_some_and(|rest| rest.starts_with('\\'))
    })
}

#[cfg(test)]
mod windir_tests {
    use super::*;
    #[test]
    fn windows_dir_matches_whole_names_only() {
        let w = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        assert!(in_windows_dir(std::path::Path::new(&w)));
        assert!(in_windows_dir(std::path::Path::new(&format!(
            r"{w}\System32\x.dll"
        ))));
        assert!(!in_windows_dir(std::path::Path::new(&format!(
            "{w}.old\\Users"
        ))));
        assert!(!in_windows_dir(std::path::Path::new(&format!(
            "{w}10Upgrade"
        ))));
    }
}

pub fn fmt_size(b: u64) -> String {
    const U: [&str; 4] = ["B", "KB", "MB", "GB"];
    let (mut v, mut i) = (b as f64, 0);
    while v >= 1024.0 && i < 3 {
        v /= 1024.0;
        i += 1;
    }
    format!("{v:.1} {}", U[i])
}

pub fn confirm(q: &str) -> bool {
    print!("{q} [y/N] ");
    io::stdout().flush().ok();
    let mut s = String::new();
    io::stdin().read_line(&mut s).ok();
    matches!(s.trim().to_lowercase().as_str(), "y" | "yes" | "e" | "evet")
}

/// Moves a file or folder to the Recycle Bin instead of deleting it, so it can be restored.
/// If Windows would have to delete it for good (too big for the bin) it asks first.
pub fn recycle(p: &std::path::Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{FO_DELETE, SHFILEOPSTRUCTW, SHFileOperationW};
    const FOF_SILENT: u16 = 0x4;
    const FOF_NOCONFIRMATION: u16 = 0x10;
    const FOF_ALLOWUNDO: u16 = 0x40;
    const FOF_NOERRORUI: u16 = 0x400;
    const FOF_WANTNUKEWARNING: u16 = 0x4000;
    let mut from: Vec<u16> = p.as_os_str().encode_wide().collect();
    from.extend([0, 0]); // the list ends with a double NUL
    // SAFETY: zeroed struct with the fields below set; `from` outlives the call
    let r = unsafe {
        let mut op: SHFILEOPSTRUCTW = std::mem::zeroed();
        op.wFunc = FO_DELETE;
        op.pFrom = from.as_ptr();
        op.fFlags =
            FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING;
        let code = SHFileOperationW(&mut op);
        if code == 0 && op.fAnyOperationsAborted != 0 {
            1
        } else {
            code
        }
    };
    if r == 0 && !p.exists() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "could not move to the Recycle Bin (code {r})"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quoted_and_unquoted() {
        assert_eq!(
            parse_exe(r#""C:\Program Files\A\u.exe" /S"#).unwrap(),
            PathBuf::from(r"C:\Program Files\A\u.exe")
        );
        assert_eq!(
            parse_exe(r"C:\Program Files\A\u.exe,0").unwrap(),
            PathBuf::from(r"C:\Program Files\A\u.exe")
        );
        assert_eq!(
            parse_exe(r"C:\X\U.EXE /x").unwrap(),
            PathBuf::from(r"C:\X\U.EXE")
        );
    }

    #[test]
    fn skips_relative_and_unknown() {
        assert!(parse_exe("MsiExec.exe /X{GUID}").is_none());
        assert!(parse_exe("regedit").is_none());
        assert!(parse_exe("").is_none());
    }

    #[test]
    fn expands_env() {
        unsafe { std::env::set_var("CI_TEST_X", "abc") };
        assert_eq!(expand_env("%CI_TEST_X%\\y"), "abc\\y");
        assert_eq!(expand_env("%NOPE_NOT_SET%"), "%NOPE_NOT_SET%");
        assert_eq!(expand_env("50%"), "50%");
    }
}
