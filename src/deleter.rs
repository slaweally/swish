//! "Swish - Deleter": removes a file or folder that Windows will not delete.
//! Order of attempts, each only if the one before failed: clear read-only flags, delete using the
//! `\\?\` path (works for names Explorer cannot handle), take ownership, close the programs that
//! lock it, and finally ask Windows to delete it at the next restart.
//! Windows itself, drive roots and the folders that hold your documents are never touched.
#![allow(non_upper_case_globals)]
use crate::util::{in_windows_dir, quiet};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub struct Locker {
    pub pid: u32,
    pub name: String,
    /// Services, the shell and system processes are never closed.
    pub protected: bool,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Deleted,
    /// Windows will remove it at the next restart.
    Scheduled,
    Failed(String),
}

/// Why a path must not be deleted, as a translation key, or None if it is allowed.
pub fn protected_reason(path: &Path) -> Option<&'static str> {
    let p = clean_path(path);
    if !p.is_absolute() || p.components().count() < 3 {
        return Some("deleter.protected.root");
    }
    if in_windows_dir(&p) {
        return Some("deleter.protected.windows");
    }
    let low = p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    let env = |k: &str| {
        std::env::var(k)
            .ok()
            .map(|v| v.trim_end_matches('\\').to_lowercase())
    };
    let home = env("USERPROFILE");
    let mut exact: Vec<String> = [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "ProgramData",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "PUBLIC",
        "SystemDrive",
    ]
    .iter()
    .filter_map(|k| env(k))
    .collect();
    if let Some(h) = &home {
        for f in [
            "Desktop",
            "Documents",
            "Downloads",
            "Pictures",
            "Videos",
            "Music",
            "OneDrive",
            "Favorites",
            "Contacts",
            "Saved Games",
            "AppData",
        ] {
            exact.push(format!(r"{h}\{f}").to_lowercase());
        }
        exact.push(
            h.rsplit_once('\\')
                .map(|(parent, _)| parent.to_string())
                .unwrap_or_default(),
        ); // C:\Users
    }
    if exact.iter().any(|e| !e.is_empty() && *e == low) {
        return Some("deleter.protected.folder");
    }
    // a folder that contains Windows or the user's profile: deleting it would delete them too
    let contains = |other: &str| !other.is_empty() && other.starts_with(&format!("{low}\\"));
    if env("WINDIR").is_some_and(|w| contains(&w)) || home.as_deref().is_some_and(contains) {
        return Some("deleter.protected.folder");
    }
    if p.components().count() == 3 {
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if [
            "system volume information",
            "$recycle.bin",
            "pagefile.sys",
            "hiberfil.sys",
            "swapfile.sys",
            "boot",
            "bootmgr",
            "efi",
            "recovery",
            "program files",
            "program files (x86)",
            "programdata",
            "windows",
            "users",
            "documents and settings",
        ]
        .contains(&name.as_str())
        {
            return Some("deleter.protected.windows");
        }
    }
    None
}

/// Resolves `..` and symbolic links in the folder part. The last part is kept as given, so a
/// link is removed itself and its target is never touched.
fn clean_path(path: &Path) -> PathBuf {
    let strip =
        |p: PathBuf| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\").to_string());
    match (
        path.parent().filter(|p| !p.as_os_str().is_empty()),
        path.file_name(),
    ) {
        (Some(parent), Some(name)) => strip(
            parent
                .canonicalize()
                .unwrap_or_else(|_| parent.to_path_buf()),
        )
        .join(name),
        _ => path.to_path_buf(),
    }
}

/// `\\?\C:\dir\file`: Windows then skips name "fixing", so names ending in a dot or space,
/// or reserved names such as `aux`, can be deleted.
fn verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if s.starts_with(r"\\?\") {
        p.to_path_buf()
    } else {
        PathBuf::from(format!(r"\\?\{s}"))
    }
}

fn files_below(path: &Path, limit: usize) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![path.to_path_buf()];
    while let Some(p) = stack.pop() {
        let Ok(m) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if m.file_type().is_dir() {
            stack.extend(
                std::fs::read_dir(&p)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path()),
            );
        } else if out.len() < limit {
            out.push(p);
        }
    }
    out
}

/// Programs that currently hold the file (or a file inside the folder) open.
pub fn lockers(path: &Path) -> Vec<Locker> {
    use windows_sys::Win32::System::RestartManager::*;
    let wide: Vec<Vec<u16>> = files_below(&verbatim(&clean_path(path)), 3000)
        .iter()
        .map(|f| f.as_os_str().encode_wide().chain([0]).collect())
        .collect();
    if wide.is_empty() {
        return vec![];
    }
    let ptrs: Vec<*const u16> = wide.iter().map(|w| w.as_ptr()).collect();
    let mut out = vec![];
    // SAFETY: standard Restart Manager call sequence; every pointer outlives the calls
    unsafe {
        let mut session = 0u32;
        let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        if RmStartSession(&mut session, 0, key.as_mut_ptr()) != 0 {
            return out;
        }
        if RmRegisterResources(
            session,
            ptrs.len() as u32,
            ptrs.as_ptr(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
        ) == 0
        {
            let (mut needed, mut count, mut reasons) = (0u32, 0u32, 0u32);
            RmGetList(
                session,
                &mut needed,
                &mut count,
                std::ptr::null_mut(),
                &mut reasons,
            );
            if needed > 0 {
                let mut info: Vec<RM_PROCESS_INFO> = vec![std::mem::zeroed(); needed as usize];
                count = needed;
                if RmGetList(
                    session,
                    &mut needed,
                    &mut count,
                    info.as_mut_ptr(),
                    &mut reasons,
                ) == 0
                {
                    for i in info.iter().take(count as usize) {
                        let name = String::from_utf16_lossy(&i.strAppName)
                            .trim_end_matches('\0')
                            .to_string();
                        let protected =
                            matches!(i.ApplicationType, RmService | RmExplorer | RmCritical)
                                || i.Process.dwProcessId <= 4
                                || i.Process.dwProcessId == std::process::id();
                        out.push(Locker {
                            pid: i.Process.dwProcessId,
                            name,
                            protected,
                        });
                    }
                }
            }
        }
        RmEndSession(session);
    }
    out
}

fn kill(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    // SAFETY: the handle is closed again; TerminateProcess on a pid we just listed
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if h.is_null() {
            return false;
        }
        let ok = TerminateProcess(h, 1) != 0;
        CloseHandle(h);
        ok
    }
}

fn clear_flags(p: &Path) {
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_NORMAL, SetFileAttributesW};
    let w: Vec<u16> = p.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: NUL-terminated path; this only clears read-only/hidden/system flags
    unsafe { SetFileAttributesW(w.as_ptr(), FILE_ATTRIBUTE_NORMAL) };
}

fn remove_once(p: &Path) -> std::io::Result<()> {
    let Ok(m) = std::fs::symlink_metadata(p) else {
        return Ok(());
    }; // already gone
    clear_flags(p);
    if m.file_type().is_dir() {
        for e in std::fs::read_dir(p)?.flatten() {
            let _ = remove_once(&e.path());
        }
        std::fs::remove_dir(p)
    } else {
        std::fs::remove_file(p).or_else(|e| std::fs::remove_dir(p).map_err(|_| e)) // dir symlinks / junctions
    }
}

/// Gives Administrators full control of `p` (and everything below it) so it can be deleted.
/// takeown and icacls follow junctions, even with /L, and would change the permissions of whatever
/// the junction points to. So every link inside the tree is removed first; if that cannot be done
/// for the whole tree, nothing below `p` is changed.
pub fn take_ownership(p: &Path) {
    let Ok(m) = std::fs::symlink_metadata(p) else {
        return;
    };
    if is_link(&m) {
        return; // a link is removed as a link, its target is never touched
    }
    let recurse = m.file_type().is_dir();
    if recurse && !unlink_inside(p) {
        return;
    }
    let s = p.to_string_lossy().into_owned();
    let mut t = Command::new("takeown");
    t.arg("/F").arg(&s);
    let mut i = Command::new("icacls");
    i.arg(&s)
        .args(["/grant", "*S-1-5-32-544:F", "/C", "/L", "/Q"]);
    if recurse {
        t.args(["/R", "/D", "Y"]);
        i.arg("/T");
    }
    let _ = quiet(&mut t).output();
    let _ = quiet(&mut i).output();
}

fn is_link(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const REPARSE_POINT: u32 = 0x400;
    m.file_type().is_symlink() || m.file_attributes() & REPARSE_POINT != 0
}

/// Opens `dir` for reading (taking ownership of just that folder if Windows refuses), removes every
/// link below it, and goes on into the real folders. False if any folder or link could not be handled.
fn unlink_inside(dir: &Path) -> bool {
    let list = match std::fs::read_dir(dir) {
        Ok(l) => l,
        Err(_) => {
            let s = dir.to_string_lossy().into_owned();
            let _ = quiet(Command::new("takeown").args(["/F", &s])).output();
            let _ = quiet(Command::new("icacls").args([
                &s,
                "/grant",
                "*S-1-5-32-544:F",
                "/C",
                "/L",
                "/Q",
            ]))
            .output();
            match std::fs::read_dir(dir) {
                Ok(l) => l,
                Err(_) => return false,
            }
        }
    };
    for e in list.flatten() {
        let path = e.path();
        let Ok(m) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if is_link(&m) {
            clear_flags(&path);
            if std::fs::remove_dir(&path)
                .or_else(|_| std::fs::remove_file(&path))
                .is_err()
            {
                return false;
            }
        } else if m.file_type().is_dir() && !unlink_inside(&path) {
            return false;
        }
    }
    true
}

/// Asks Windows to delete what is left at the next restart (needs administrator rights).
fn schedule_at_reboot(p: &Path) -> bool {
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
    let mut all = files_below(p, usize::MAX);
    // folders must go after their files, deepest first
    let mut dirs: Vec<PathBuf> = vec![];
    let mut stack = vec![p.to_path_buf()];
    while let Some(d) = stack.pop() {
        if std::fs::symlink_metadata(&d).is_ok_and(|m| m.file_type().is_dir()) {
            dirs.push(d.clone());
            stack.extend(
                std::fs::read_dir(&d)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path()),
            );
        }
    }
    dirs.sort_by_key(|d| std::cmp::Reverse(d.as_os_str().len()));
    all.extend(dirs);
    if all.is_empty() {
        all.push(p.to_path_buf());
    }
    all.iter().all(|f| {
        let w: Vec<u16> = f.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: NUL-terminated path; a null destination means "delete"
        unsafe { MoveFileExW(w.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) != 0 }
    })
}

/// Deletes `path` for good. With `close_programs`, programs that lock it are closed first.
pub fn delete(path: &Path, close_programs: bool, progress: &dyn Fn(&str)) -> Outcome {
    if let Some(why) = protected_reason(path) {
        return Outcome::Failed(why.to_string());
    }
    let target = verbatim(&clean_path(path));
    if std::fs::symlink_metadata(&target).is_err() {
        return Outcome::Failed("deleter.missing".into());
    }
    progress("deleter.step.delete");
    if remove_once(&target).is_ok() {
        return Outcome::Deleted;
    }
    progress("deleter.step.owner");
    take_ownership(&target);
    if remove_once(&target).is_ok() {
        return Outcome::Deleted;
    }
    if close_programs {
        progress("deleter.step.close");
        for l in lockers(&target).iter().filter(|l| !l.protected) {
            kill(l.pid);
        }
        for _ in 0..5 {
            std::thread::sleep(std::time::Duration::from_millis(300));
            if remove_once(&target).is_ok() {
                return Outcome::Deleted;
            }
        }
    }
    progress("deleter.step.reboot");
    if schedule_at_reboot(&target) {
        Outcome::Scheduled
    } else {
        Outcome::Failed("deleter.failed".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("swish_del_{name}"));
        let _ = remove_once(&verbatim(&d));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn protects_windows_roots_and_user_folders() {
        let home = PathBuf::from(std::env::var("USERPROFILE").unwrap());
        for p in [
            PathBuf::from(r"C:\"),
            PathBuf::from(r"C:\Windows"),
            PathBuf::from(r"C:\Windows\System32\drivers"),
            PathBuf::from(r"C:\Program Files"),
            PathBuf::from(r"C:\Users"),
            home.clone(),
            home.join("Documents"),
            home.join("Desktop"),
            home.join("Downloads"),
            home.join("Documents").join("..").join("Pictures"),
            PathBuf::from(r"C:\ProgramData"),
            PathBuf::from(r"C:\pagefile.sys"),
        ] {
            assert!(
                protected_reason(&p).is_some(),
                "{} must be protected",
                p.display()
            );
        }
        // a folder that contains the user profile or Windows is protected too
        assert!(protected_reason(Path::new(r"C:\Users\..\Users")).is_some());
        // ordinary things are allowed
        assert!(protected_reason(&home.join("Documents").join("old-project")).is_none());
        assert!(protected_reason(&std::env::temp_dir().join("x.tmp")).is_none());
    }

    #[test]
    fn deletes_read_only_files_and_folders() {
        let d = scratch("plain");
        let f = d.join("sub").join("ro.txt");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, "x").unwrap();
        let mut p = std::fs::metadata(&f).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&f, p).unwrap();
        assert_eq!(delete(&d, false, &|_| {}), Outcome::Deleted);
        assert!(!d.exists());
    }

    #[test]
    fn deletes_names_windows_cannot_handle() {
        let d = scratch("weird");
        // a file called "aux." cannot be created or removed by normal APIs
        let weird = verbatim(&d).join("aux.");
        std::fs::write(&weird, "x").unwrap();
        assert!(
            std::fs::remove_file(d.join("aux.")).is_err() || !weird.exists(),
            "normal API usually fails here"
        );
        assert_eq!(delete(&d.join("aux."), false, &|_| {}), Outcome::Deleted);
        assert!(!weird.exists());
        let _ = remove_once(&verbatim(&d));
    }

    #[test]
    fn link_is_removed_but_target_survives() {
        let d = scratch("link");
        let target = d.join("target");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("precious.txt"), "keep").unwrap();
        let junction = d.join("junc");
        let ok = quiet(
            Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&junction)
                .arg(&target),
        )
        .output()
        .unwrap()
        .status
        .success();
        assert!(ok);
        assert_eq!(delete(&junction, false, &|_| {}), Outcome::Deleted);
        assert!(!junction.exists());
        assert!(target.join("precious.txt").exists());
        let _ = remove_once(&verbatim(&d));
    }

    #[test]
    fn closes_the_program_that_locks_a_file() {
        let d = scratch("locked");
        let f = d.join("locked.txt");
        std::fs::write(&f, "x").unwrap();
        // a child process opens the file with no sharing and holds it
        let script = format!(
            "$f=[IO.File]::Open('{}','Open','ReadWrite','None'); Start-Sleep 60",
            f.display()
        );
        let mut child = quiet(Command::new("powershell").args(["-NoProfile", "-Command", &script]))
            .spawn()
            .unwrap();
        let mut seen = vec![];
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            seen = lockers(&f);
            if !seen.is_empty() {
                break;
            }
        }
        assert!(
            seen.iter().any(|l| l.pid == child.id() && !l.protected),
            "powershell should be reported as the locker: {seen:?}"
        );
        assert!(
            std::fs::remove_file(&f).is_err(),
            "the file really is locked"
        );
        assert_eq!(delete(&f, true, &|_| {}), Outcome::Deleted);
        assert!(!f.exists());
        let _ = child.kill();
        let _ = child.wait();
        let _ = remove_once(&verbatim(&d));
    }
}
