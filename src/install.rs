//! Installing and removing swish.exe itself (no MSI). Per user: no administrator rights needed.
//! Everything the installer creates is written to `uninstall.json` in the install folder, and the
//! uninstaller removes only what that file lists (after checking each entry is ours).
use crate::util::quiet;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use winreg::RegKey;
use winreg::enums::*;

pub const MANIFEST: &str = "uninstall.json";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Swish";
const LICENSE: &str = include_str!("../LICENSE");
const NOTICE: &str = include_str!("../NOTICE.md");

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Manifest {
    pub version: String,
    pub dir: String,
    pub files: Vec<String>,
    pub shortcuts: Vec<String>,
    /// Subkeys of HKEY_CURRENT_USER.
    pub reg: Vec<String>,
}

#[derive(Clone)]
pub struct Opts {
    pub dir: PathBuf,
    pub start_menu: bool,
    pub desktop: bool,
    pub deleter: bool,
}

impl Opts {
    pub fn new() -> Self {
        Opts {
            dir: default_dir(),
            start_menu: true,
            desktop: false,
            deleter: true,
        }
    }
}

pub fn default_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Programs")
        .join("Swish")
}

/// The manifest of the copy that is running, if it was installed by the wizard.
pub fn installed() -> Option<Manifest> {
    read_manifest(std::env::current_exe().ok()?.parent()?)
}

pub fn read_manifest(dir: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(dir.join(MANIFEST)).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

/// Why this folder cannot be used, as a translation key.
pub fn dir_problem(dir: &Path) -> Option<&'static str> {
    if let Some(k) = crate::deleter::protected_reason(dir) {
        return Some(k);
    }
    if dir.is_file() {
        return Some("install.err.is_file");
    }
    let foreign = match std::fs::read_dir(dir) {
        Ok(mut it) => it.next().is_some() && read_manifest(dir).is_none(),
        Err(_) => false,
    };
    foreign.then_some("install.err.not_empty")
}

type Progress<'a> = &'a dyn Fn(&str);

/// Installs the running exe into `o.dir`. On any failure everything created so far is removed again.
pub fn install(o: &Opts, step: Progress) -> Result<(), String> {
    if let Some(k) = dir_problem(&o.dir) {
        return Err(crate::i18n::t(k));
    }
    let mut m = Manifest {
        version: env!("CARGO_PKG_VERSION").into(),
        dir: o.dir.display().to_string(),
        ..Default::default()
    };
    let r = install_into(o, &mut m, step);
    if r.is_err() {
        let _ = remove_listed(&m, &o.dir, false);
        let _ = std::fs::remove_dir(&o.dir); // only if it is empty again
    }
    r
}

/// One-time clean-up for people who installed the old MSI (Swish 0.2.0 and earlier): removes it in the
/// background. It cannot hide Windows' own administrator prompt; if that is declined the MSI stays and
/// nothing else happens. Nothing runs when there is no old MSI, so it never repeats.
/// shortcut: delete this function, its two calls (wizard.rs, `cli` below) and its test in v0.4, when the old MSI is history.
pub fn remove_old_msi() {
    for p in crate::uninstall::list_all() {
        let ours = p.kind == crate::uninstall::Kind::Msi
            && p.name == "Swish"
            && p.publisher == "Swish contributors";
        if let (true, Some(code)) = (ours, msi_code(&p.uninstall)) {
            let script = format!(
                "Start-Process msiexec -ArgumentList '/x','{code}','/qn','/norestart' -Verb RunAs -Wait -WindowStyle Hidden"
            );
            let _ = quiet(Command::new("powershell").args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &script,
            ]))
            .status();
        }
    }
}

/// The product code in `MsiExec.exe /X{GUID}`, only if it is a plain GUID (it goes into a command line).
fn msi_code(uninstall: &str) -> Option<String> {
    let c = uninstall.rsplit_once("/X")?.1.trim();
    let inner = c.strip_prefix('{')?.strip_suffix('}')?;
    (inner.len() == 36 && inner.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-'))
        .then(|| c.to_string())
}

fn install_into(o: &Opts, m: &mut Manifest, step: Progress) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let e = |x: std::io::Error| x.to_string();
    step("install.step.copy");
    std::fs::create_dir_all(&o.dir).map_err(e)?;
    let exe = o.dir.join("swish.exe");
    m.files.push(exe.display().to_string());
    std::fs::copy(&me, &exe).map_err(e)?;
    for (name, text) in [("LICENSE", LICENSE), ("NOTICE.md", NOTICE)] {
        let p = o.dir.join(name);
        m.files.push(p.display().to_string());
        std::fs::write(&p, text).map_err(e)?;
    }
    step("install.step.shortcuts");
    for (want, kind) in [(o.start_menu, "Programs"), (o.desktop, "DesktopDirectory")] {
        if want {
            m.shortcuts.push(make_shortcut(kind, &exe, &o.dir)?);
        }
    }
    step("install.step.register");
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (k, _) = hkcu.create_subkey(UNINSTALL_KEY).map_err(e)?;
    m.reg.push(UNINSTALL_KEY.into());
    let size_kb = (std::fs::metadata(&exe).map(|x| x.len()).unwrap_or(0) / 1024) as u32;
    for (n, v) in [
        ("DisplayName", "Swish".to_string()),
        ("DisplayVersion", m.version.clone()),
        ("Publisher", "Swish contributors".into()),
        ("DisplayIcon", exe.display().to_string()),
        ("InstallLocation", o.dir.display().to_string()),
        (
            "UninstallString",
            format!("\"{}\" --uninstall", exe.display()),
        ),
        ("URLInfoAbout", "https://github.com/slaweally/swish".into()),
    ] {
        k.set_value(n, &v).map_err(e)?;
    }
    k.set_value("EstimatedSize", &size_kb).map_err(e)?;
    k.set_value("NoModify", &1u32).map_err(e)?;
    k.set_value("NoRepair", &1u32).map_err(e)?;
    if o.deleter {
        crate::shell::install_for(&crate::i18n::t("menu.deleter"), &exe).map_err(e)?;
        m.reg
            .extend(crate::shell::KEYS.iter().map(|s| s.to_string()));
    }
    step("install.step.manifest");
    m.files.push(o.dir.join(MANIFEST).display().to_string());
    let json = serde_json::to_string_pretty(m).map_err(|x| x.to_string())?;
    std::fs::write(o.dir.join(MANIFEST), json).map_err(e)?;
    Ok(())
}

/// Creates `Swish.lnk` in a Windows special folder ("Programs" or "DesktopDirectory") and returns its path.
fn make_shortcut(kind: &str, exe: &Path, dir: &Path) -> Result<String, String> {
    // values travel in environment variables so no quoting can break the script
    let script = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; $p=Join-Path ([Environment]::GetFolderPath($env:SW_KIND)) 'Swish.lnk'; $s=(New-Object -ComObject WScript.Shell).CreateShortcut($p); $s.TargetPath=$env:SW_EXE; $s.WorkingDirectory=$env:SW_DIR; $s.IconLocation=$env:SW_EXE; $s.Description='Swish'; $s.Save(); [Console]::Out.Write($p)";
    let out = quiet(
        Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("SW_KIND", kind)
            .env("SW_EXE", exe)
            .env("SW_DIR", dir),
    )
    .output()
    .map_err(|e| e.to_string())?;
    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() && p.to_lowercase().ends_with("swish.lnk") && Path::new(&p).is_file() {
        Ok(p)
    } else {
        Err(crate::i18n::t("install.err.shortcut"))
    }
}

/// Removes what the manifest lists, nothing else. Entries that do not look like ours are skipped,
/// because the manifest is a plain file the user (or another program) could have edited.
fn remove_listed(m: &Manifest, dir: &Path, strict: bool) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let mut failed = vec![];
    for f in &m.files {
        let p = PathBuf::from(f);
        if p.parent() == Some(dir) && p.exists() && !remove_file_retry(&p) {
            failed.push(f.clone());
        }
    }
    // left behind by the in-place updater
    for n in ["swish.exe.old", "swish.exe.new"] {
        let _ = std::fs::remove_file(dir.join(n));
    }
    for s in &m.shortcuts {
        let p = Path::new(s);
        if p.file_name().is_some_and(|n| n == "Swish.lnk") {
            let _ = std::fs::remove_file(p);
        }
    }
    for k in &m.reg {
        let ours = k == UNINSTALL_KEY || crate::shell::KEYS.contains(&k.as_str());
        if ours {
            match hkcu.delete_subkey_all(k) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => failed.push(k.clone()),
                _ => {}
            }
        }
    }
    if strict && !failed.is_empty() {
        return Err(format!(
            "{}: {}",
            crate::i18n::t("install.err.left"),
            failed.join(", ")
        ));
    }
    Ok(())
}

/// A file that is still in use (Swish itself closing down) gets a few seconds.
fn remove_file_retry(p: &Path) -> bool {
    for _ in 0..20 {
        if std::fs::remove_file(p).is_ok() || !p.exists() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    false
}

/// Removes an installed copy. `dir` must hold a manifest.
pub fn uninstall(dir: &Path, remove_settings: bool, step: Progress) -> Result<(), String> {
    if crate::deleter::protected_reason(dir).is_some() {
        return Err(crate::i18n::t("install.err.not_ours"));
    }
    let m = read_manifest(dir).ok_or_else(|| crate::i18n::t("install.err.not_ours"))?;
    step("uninstall.step.files");
    remove_listed(&m, dir, true)?;
    let _ = std::fs::remove_dir(dir); // only if it is empty: files that are not ours stay
    if remove_settings {
        step("uninstall.step.settings");
        let _ = std::fs::remove_dir_all(crate::settings::data_dir());
    }
    Ok(())
}

/// Keeps the Settings > Apps entry in step after the in-place updater replaced the exe.
pub fn refresh_version() {
    let Some(mut m) = installed() else { return };
    let now = env!("CARGO_PKG_VERSION");
    if m.version == now {
        return;
    }
    if let Ok(k) =
        RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(UNINSTALL_KEY, KEY_SET_VALUE)
    {
        let _ = k.set_value("DisplayVersion", &now);
    }
    m.version = now.into();
    if let (Some(dir), Ok(j)) = (
        std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(Path::to_path_buf)),
        serde_json::to_string_pretty(&m),
    ) {
        let _ = std::fs::write(dir.join(MANIFEST), j);
    }
}

/// `swish.exe --uninstall`: a running exe cannot delete itself, so it copies itself to %TEMP% and
/// runs the removal from there (`--uninstall-run <dir>`).
pub fn start_uninstall(silent: bool) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = me.parent().ok_or("no folder")?.to_path_buf();
    read_manifest(&dir).ok_or_else(|| crate::i18n::t("install.err.not_ours"))?;
    let tmp = std::env::temp_dir().join(format!("swish-uninstall-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let copy = tmp.join("swish.exe");
    std::fs::copy(&me, &copy).map_err(|e| e.to_string())?;
    let mut c = Command::new(&copy);
    c.arg("--uninstall-run").arg(&dir);
    if silent {
        c.arg("--silent");
    }
    c.spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// Deletes the temporary copy after this process has ended.
pub fn delete_temp_copy_later() {
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    let Some(tmp) = me.parent() else { return };
    let named = tmp
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with("swish-uninstall-"));
    if named && tmp.parent() == Some(std::env::temp_dir().as_path()) {
        let _ = quiet(
            Command::new("cmd")
                .args(["/c", "ping -n 4 127.0.0.1 >nul & rmdir /s /q"])
                .arg(tmp),
        )
        .spawn();
    }
}

/// Command-line install and uninstall (`--install`, `--uninstall`, with `--silent`). None if `args`
/// are not an installer command; Some(exit code) when they were and no window is needed.
pub fn cli(args: &[String]) -> Option<i32> {
    let silent = args
        .iter()
        .any(|a| a == "--silent" || a.eq_ignore_ascii_case("/S"));
    let report = |r: Result<(), String>| match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    };
    match args.first().map(String::as_str) {
        Some("--install") if silent => {
            let mut o = Opts::new();
            if let Some(i) = args.iter().position(|a| a == "--dir")
                && let Some(d) = args.get(i + 1)
            {
                o.dir = d.into();
            }
            remove_old_msi();
            Some(report(install(&o, &|_| {})))
        }
        Some("--uninstall") if silent => Some(report(start_uninstall(true))),
        Some("--uninstall-run") if args.len() >= 2 && silent => {
            let r = uninstall(Path::new(&args[1]), true, &|_| {});
            delete_temp_copy_later();
            Some(report(r))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("swish_inst_{name}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn only_a_plain_product_code_is_taken_from_the_msi_command() {
        let g = "{6B0F6F3E-3A52-4D0E-9A0E-5C1D6B7A2F41}";
        assert_eq!(msi_code(&format!("MsiExec.exe /X{g}")), Some(g.into()));
        assert_eq!(msi_code("MsiExec.exe /X{x'; calc}"), None);
        assert_eq!(msi_code("C:\\a.exe /uninstall"), None);
    }

    #[test]
    fn protected_and_foreign_folders_are_refused() {
        assert!(dir_problem(Path::new(r"C:\")).is_some());
        assert!(
            dir_problem(&PathBuf::from(std::env::var("USERPROFILE").unwrap()).join("Documents"))
                .is_some()
        );
        let d = scratch("foreign");
        std::fs::write(d.join("mine.docx"), "x").unwrap();
        assert_eq!(dir_problem(&d), Some("install.err.not_empty"));
        std::fs::remove_file(d.join("mine.docx")).unwrap();
        assert_eq!(dir_problem(&d), None); // empty is fine
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_uninstaller_removes_only_what_the_manifest_lists() {
        let d = scratch("remove");
        let (ours, theirs, outside) = (
            d.join("swish.exe"),
            d.join("user-notes.txt"),
            scratch("outside").join("x.txt"),
        );
        for p in [&ours, &theirs, &outside] {
            std::fs::write(p, "x").unwrap();
        }
        let m = Manifest {
            version: "0".into(),
            dir: d.display().to_string(),
            // a tampered manifest naming a file in another folder and a registry key that is not ours
            files: vec![ours.display().to_string(), outside.display().to_string()],
            shortcuts: vec![],
            reg: vec![r"Software\Microsoft".into()],
        };
        std::fs::write(d.join(MANIFEST), serde_json::to_string(&m).unwrap()).unwrap();
        remove_listed(&m, &d, true).unwrap();
        assert!(!ours.exists(), "listed file removed");
        assert!(theirs.exists(), "unlisted file kept");
        assert!(outside.exists(), "file outside the install folder kept");
        std::fs::remove_dir(&d).unwrap_err(); // not empty, so the folder stays
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(outside.parent().unwrap());
    }

    #[test]
    fn install_then_uninstall_leaves_nothing_behind() {
        // this test writes the real Settings > Apps entry: never run over a real installation
        if RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(UNINSTALL_KEY)
            .is_ok()
        {
            return;
        }
        let d = scratch("roundtrip").join("Swish");
        let o = Opts {
            dir: d.clone(),
            start_menu: false,
            desktop: false,
            deleter: false,
        };
        install(&o, &|_| {}).unwrap();
        let m = read_manifest(&d).expect("manifest written");
        assert!(d.join("swish.exe").is_file() && d.join("LICENSE").is_file());
        assert!(m.files.iter().any(|f| f.ends_with(MANIFEST)));
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        assert!(hkcu.open_subkey(UNINSTALL_KEY).is_ok());
        uninstall(&d, false, &|_| {}).unwrap();
        assert!(!d.exists(), "folder gone");
        assert!(
            hkcu.open_subkey(UNINSTALL_KEY).is_err(),
            "registry entry gone"
        );
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
    }
}
