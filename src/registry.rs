use crate::util::{confirm, expand_env, in_windows_dir, is_missing, parse_exe};
use std::path::PathBuf;
use std::process::Command;
use winreg::RegKey;
use winreg::enums::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hive {
    Lm,
    Cu,
}

impl Hive {
    fn root(self) -> RegKey {
        RegKey::predef(match self {
            Hive::Lm => HKEY_LOCAL_MACHINE,
            Hive::Cu => HKEY_CURRENT_USER,
        })
    }
    fn name(self) -> &'static str {
        match self {
            Hive::Lm => "HKLM",
            Hive::Cu => "HKCU",
        }
    }
}

/// A registry key, or one value inside it, that should be removed.
#[derive(Clone, Debug)]
pub struct Finding {
    pub hive: Hive,
    pub key: String,
    pub value: Option<String>,
    pub why: String,
}

impl Finding {
    pub fn show(&self) -> String {
        let v = self
            .value
            .as_ref()
            .map(|v| format!("  [value: {v}]"))
            .unwrap_or_default();
        format!("{}\\{}{}", self.hive.name(), self.key, v)
    }
}

const CV: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion";
const CV32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion";

pub fn open(h: Hive, path: &str) -> Option<RegKey> {
    h.root().open_subkey_with_flags(path, KEY_READ).ok()
}

pub fn key_exists(h: Hive, path: &str) -> bool {
    open(h, path).is_some()
}

pub fn exists(f: &Finding) -> bool {
    match &f.value {
        Some(v) => open(f.hive, &f.key).is_some_and(|k| k.get_raw_value(v).is_ok()),
        None => key_exists(f.hive, &f.key),
    }
}

pub fn subkeys(h: Hive, path: &str) -> Vec<(String, RegKey)> {
    let Some(k) = open(h, path) else {
        return vec![];
    };
    k.enum_keys()
        .flatten()
        .filter_map(|n| k.open_subkey(&n).ok().map(|s| (n, s)))
        .collect()
}

/// Category names: also what the window groups the results by.
pub const CAT_UNINSTALL: &str = "Invalid uninstall entries";
pub const CAT_APPPATH: &str = "Invalid application paths";
pub const CAT_STARTUP: &str = "Invalid startup entries";
pub const CAT_SHARED: &str = "Missing shared DLLs";
pub const CAT_COM: &str = "Invalid COM / ActiveX classes";
pub const CAT_TYPELIB: &str = "Invalid type libraries";
pub const CAT_INSTALLER: &str = "Invalid installer folders";
pub const CAT_FIREWALL: &str = "Invalid firewall rules";
pub const CAT_SOUND: &str = "Invalid sound events";
pub const CAT_MUI: &str = "Obsolete MUI cache entries";

fn item(h: Hive, key: String, value: Option<String>, cat: &str) -> Finding {
    Finding {
        hive: h,
        key,
        value,
        why: cat.to_string(),
    }
}

/// A file that was installed by a program and is gone. Windows' own files are never judged:
/// 32-bit redirection (System32 vs SysWOW64) makes "missing" unreliable there.
fn gone(cmd: &str) -> bool {
    parse_exe(cmd).is_some_and(|p| !in_windows_dir(&p) && is_missing(&p))
}

fn scan_uninstall(h: Hive, base: &str, out: &mut Vec<Finding>) {
    let up = format!(r"{base}\Uninstall");
    for (name, k) in subkeys(h, &up) {
        if k.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1 {
            continue;
        }
        let (Ok(_), Ok(us)) = (
            k.get_value::<String, _>("DisplayName"),
            k.get_value::<String, _>("UninstallString"),
        ) else {
            continue;
        };
        let loc = k
            .get_value::<String, _>("InstallLocation")
            .unwrap_or_default();
        let loc_gone = loc.trim().is_empty()
            || is_missing(&PathBuf::from(expand_env(loc.trim().trim_matches('"'))));
        if gone(&us) && loc_gone {
            out.push(item(h, format!(r"{up}\{name}"), None, CAT_UNINSTALL));
        }
    }
}

fn scan_values(
    h: Hive,
    key: &str,
    cat: &str,
    out: &mut Vec<Finding>,
    bad: impl Fn(&str, &str) -> bool,
) {
    let Some(k) = open(h, key) else { return };
    for (name, _) in k.enum_values().flatten() {
        let data = k.get_value::<String, _>(&name).unwrap_or_default();
        if bad(&name, &data) {
            out.push(item(h, key.to_string(), Some(name), cat));
        }
    }
}

pub fn scan() -> Vec<Finding> {
    let mut out = vec![];
    for h in [Hive::Lm, Hive::Cu] {
        for base in [CV, CV32] {
            scan_uninstall(h, base, &mut out);
            let ap = format!(r"{base}\App Paths");
            for (name, k) in subkeys(h, &ap) {
                if k.get_value::<String, _>("").is_ok_and(|v| gone(&v)) {
                    out.push(item(h, format!(r"{ap}\{name}"), None, CAT_APPPATH));
                }
            }
            scan_values(h, &format!(r"{base}\Run"), CAT_STARTUP, &mut out, |_, v| {
                gone(v)
            });
        }
    }
    scan_values(
        Hive::Lm,
        &format!(r"{CV}\SharedDLLs"),
        CAT_SHARED,
        &mut out,
        |n, _| {
            let p = PathBuf::from(expand_env(n));
            p.is_absolute() && is_missing(&p)
        },
    );
    scan_values(
        Hive::Lm,
        &format!(r"{CV}\Installer\Folders"),
        CAT_INSTALLER,
        &mut out,
        |n, _| {
            let p = PathBuf::from(expand_env(n));
            p.is_absolute() && !in_windows_dir(&p) && is_missing(&p)
        },
    );
    scan_values(
        Hive::Cu,
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache",
        CAT_MUI,
        &mut out,
        |n, _| {
            // value names look like "C:\path\app.exe.FriendlyAppName"
            n.starts_with(|c: char| c.is_ascii_alphabetic())
                && n.get(1..3) == Some(":\\")
                && gone(n)
        },
    );
    scan_values(
        Hive::Lm,
        r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules",
        CAT_FIREWALL,
        &mut out,
        |_, rule| {
            rule.split('|')
                .find_map(|f| f.strip_prefix("App="))
                .is_some_and(|app| !app.is_empty() && gone(app))
        },
    );
    // sound events whose .wav was deleted
    for (app, k) in subkeys(Hive::Cu, r"AppEvents\Schemes\Apps") {
        for (ev, ek) in k
            .enum_keys()
            .flatten()
            .filter_map(|n| k.open_subkey(&n).ok().map(|s| (n, s)))
        {
            for (scheme, sk) in ek
                .enum_keys()
                .flatten()
                .filter_map(|n| ek.open_subkey(&n).ok().map(|s| (n, s)))
            {
                if sk
                    .get_value::<String, _>("")
                    .is_ok_and(|v| !v.is_empty() && gone(&v))
                {
                    out.push(item(
                        Hive::Cu,
                        format!(r"AppEvents\Schemes\Apps\{app}\{ev}\{scheme}"),
                        None,
                        CAT_SOUND,
                    ));
                }
            }
        }
    }
    // COM classes and type libraries whose file is gone
    for h in [Hive::Lm, Hive::Cu] {
        let classes = r"SOFTWARE\Classes";
        for (guid, k) in subkeys(h, &format!(r"{classes}\CLSID")) {
            let server = ["InprocServer32", "LocalServer32"]
                .iter()
                .find_map(|s| k.open_subkey(s).ok());
            if server
                .and_then(|s| s.get_value::<String, _>("").ok())
                .is_some_and(|v| gone(&v))
            {
                out.push(item(h, format!(r"{classes}\CLSID\{guid}"), None, CAT_COM));
            }
        }
        for (guid, k) in subkeys(h, &format!(r"{classes}\TypeLib")) {
            let missing = k
                .enum_keys()
                .flatten()
                .filter_map(|ver| k.open_subkey(&ver).ok())
                .all(|v| {
                    let paths: Vec<String> = v
                        .enum_keys()
                        .flatten()
                        .filter_map(|lcid| v.open_subkey(&lcid).ok())
                        .flat_map(|l| {
                            ["win32", "win64"]
                                .iter()
                                .filter_map(|a| l.open_subkey(a).ok())
                                .filter_map(|a| a.get_value::<String, _>("").ok())
                                .collect::<Vec<_>>()
                        })
                        .collect();
                    !paths.is_empty() && paths.iter().all(|p| gone(p))
                });
            if missing && k.enum_keys().next().is_some() {
                out.push(item(
                    h,
                    format!(r"{classes}\TypeLib\{guid}"),
                    None,
                    CAT_TYPELIB,
                ));
            }
        }
    }
    out
}

fn backup_dir() -> PathBuf {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("swish").join("backups").join(t.to_string())
}

/// Exports the key to a .reg file; deletion must not happen if this fails.
pub fn export(f: &Finding, dir: &std::path::Path, n: usize) -> bool {
    let file = dir.join(format!("{n:04}.reg"));
    crate::util::quiet(
        Command::new("reg")
            .args(["export", &format!("{}\\{}", f.hive.name(), f.key)])
            .arg(&file)
            .arg("/y"),
    )
    .output()
    .map(|o| o.status.success())
    .unwrap_or(false)
}

fn delete(f: &Finding) -> std::io::Result<()> {
    match &f.value {
        Some(v) => f
            .hive
            .root()
            .open_subkey_with_flags(&f.key, KEY_SET_VALUE)?
            .delete_value(v),
        None => {
            let (parent, name) = f.key.rsplit_once('\\').expect("key path has a parent");
            f.hive
                .root()
                .open_subkey_with_flags(parent, KEY_ALL_ACCESS)?
                .delete_subkey_all(name)
        }
    }
}

pub struct Applied {
    pub ok: usize,
    pub bad: usize,
    pub dir: PathBuf,
    /// Items left alone because the backup or the delete failed (usually: not admin).
    pub failed: Vec<String>,
}

/// Backs up each key to a .reg file, then deletes it. Nothing is deleted without its backup.
pub fn apply(items: &[Finding]) -> Applied {
    let dir = backup_dir();
    let mut a = Applied {
        ok: 0,
        bad: 0,
        dir,
        failed: vec![],
    };
    if std::fs::create_dir_all(&a.dir).is_err() {
        a.bad = items.len();
        a.failed = items.iter().map(Finding::show).collect();
        return a;
    }
    for (i, f) in items.iter().enumerate() {
        if export(f, &a.dir, i) && delete(f).is_ok() {
            a.ok += 1;
        } else {
            a.bad += 1;
            a.failed.push(f.show());
        }
    }
    a
}

pub fn run(do_apply: bool, yes: bool) {
    let found = scan();
    for f in &found {
        println!("{}\n    -> {}", f.show(), f.why);
    }
    println!("\n{} orphan registry item(s).", found.len());
    if !do_apply {
        println!(
            "Preview only. Run again with --apply to back up and delete (use an admin terminal for HKLM)."
        );
        return;
    }
    if found.is_empty() || (!yes && !confirm("Back up and delete all of the above?")) {
        return;
    }
    let a = apply(&found);
    a.failed
        .iter()
        .for_each(|f| println!("  skipped (needs admin?): {f}"));
    println!(
        "Deleted {}, skipped {}. Backups: {} (double-click a .reg file to restore)",
        a.ok,
        a.bad,
        a.dir.display()
    );
}
