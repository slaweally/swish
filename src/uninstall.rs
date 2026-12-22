use crate::junk::{self, Leftover};
use crate::registry::{Finding, Hive};
use crate::util::{confirm, parse_exe, quiet};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::Command;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Msi,
    Inno,
    Nsis,
    Store,
    Other,
}

#[derive(Clone)]
pub struct Program {
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub location: String,
    pub uninstall: String,
    /// Silent uninstall command, if we know one.
    pub quiet: Option<String>,
    pub kind: Kind,
    /// Estimated size in KB as the installer reported it, 0 if unknown.
    pub size_kb: u64,
    /// The uninstaller file is gone: only the leftovers can be removed.
    pub installer_missing: bool,
    /// Store apps: the package full name.
    pub package: String,
    /// Store apps: the short package name, e.g. Microsoft.BingWeather.
    pub app_id: String,
    /// Where to get the icon from: a DisplayIcon value or the path of a PNG. Empty if unknown.
    pub icon: String,
    hive: Hive,
    key: String,
}

impl Program {
    pub fn uninstall_key(&self) -> Option<Finding> {
        (!self.key.is_empty()).then(|| Finding {
            hive: self.hive,
            key: self.key.clone(),
            value: None,
            why: "Uninstall entry".into(),
        })
    }

    #[cfg(test)]
    pub fn for_test(name: &str, publisher: &str, location: &str) -> Program {
        Program {
            name: name.into(),
            publisher: publisher.into(),
            version: String::new(),
            location: location.into(),
            uninstall: String::new(),
            quiet: None,
            kind: Kind::Other,
            size_kb: 0,
            installer_missing: false,
            package: String::new(),
            app_id: String::new(),
            icon: String::new(),
            hive: Hive::Cu,
            key: String::new(),
        }
    }
}

/// Looks inside the uninstaller for the name of the tool that built it.
fn sniff_kind(exe: &std::path::Path) -> Kind {
    let mut buf = Vec::new();
    if std::fs::File::open(exe)
        .and_then(|f| f.take(3 << 20).read_to_end(&mut buf))
        .is_err()
    {
        return Kind::Other;
    }
    let has = |needle: &[u8]| buf.windows(needle.len()).any(|w| w == needle);
    if has(b"Inno Setup") {
        Kind::Inno
    } else if has(b"Nullsoft") {
        Kind::Nsis
    } else {
        Kind::Other
    }
}

fn msi_guid(s: &str) -> Option<String> {
    let (a, b) = (s.find('{')?, s.find('}')?);
    (b > a).then(|| s[a..=b].to_string())
}

pub fn list_all() -> Vec<Program> {
    use winreg::{RegKey, enums::*};
    let mut out = vec![];
    for (h, root) in [
        (Hive::Lm, HKEY_LOCAL_MACHINE),
        (Hive::Cu, HKEY_CURRENT_USER),
    ] {
        for base in [
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ] {
            let Ok(k) = RegKey::predef(root).open_subkey_with_flags(base, KEY_READ) else {
                continue;
            };
            for n in k.enum_keys().flatten() {
                let Ok(s) = k.open_subkey(&n) else { continue };
                let g = |v: &str| {
                    s.get_value::<String, _>(v)
                        .unwrap_or_default()
                        .trim()
                        .to_string()
                };
                // ParentKeyName marks updates and patches of another program
                if s.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1
                    || g("DisplayName").is_empty()
                    || g("UninstallString").is_empty()
                    || !g("ParentKeyName").is_empty()
                {
                    continue;
                }
                let mut uninstall = g("UninstallString");
                let is_msi = uninstall.to_lowercase().contains("msiexec");
                let guid = msi_guid(&uninstall).or_else(|| msi_guid(&n));
                let exe = parse_exe(&uninstall);
                let installer_missing =
                    !is_msi && exe.as_ref().is_some_and(|p| crate::util::is_missing(p));
                let kind = if is_msi {
                    Kind::Msi
                } else {
                    exe.as_ref()
                        .filter(|p| p.exists())
                        .map(|p| sniff_kind(p))
                        .unwrap_or(Kind::Other)
                };
                let mut quiet_cmd = Some(g("QuietUninstallString")).filter(|q| !q.is_empty());
                match (kind, &guid, &exe) {
                    // /I opens the repair dialog, /X removes the program
                    (Kind::Msi, Some(g), _) => {
                        uninstall = format!("MsiExec.exe /X{g}");
                        quiet_cmd.get_or_insert(format!("MsiExec.exe /X{g} /qn /norestart"));
                    }
                    (Kind::Inno, _, Some(e)) => {
                        quiet_cmd.get_or_insert(format!(
                            "\"{}\" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART",
                            e.display()
                        ));
                    }
                    (Kind::Nsis, _, Some(e)) => {
                        quiet_cmd.get_or_insert(format!("\"{}\" /S", e.display()));
                    }
                    _ => {}
                }
                out.push(Program {
                    name: g("DisplayName"),
                    publisher: g("Publisher"),
                    version: g("DisplayVersion"),
                    location: g("InstallLocation"),
                    uninstall,
                    quiet: quiet_cmd,
                    kind,
                    size_kb: s.get_value::<u32, _>("EstimatedSize").unwrap_or(0) as u64,
                    installer_missing,
                    package: String::new(),
                    app_id: String::new(),
                    icon: g("DisplayIcon"),
                    hive: h,
                    key: format!(r"{base}\{n}"),
                });
            }
        }
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    out.dedup_by(|a, b| a.name == b.name && a.version == b.version);
    out
}

/// Microsoft Store (MSIX) apps that can be removed. Slow (about a second): call it in the background.
pub fn list_store() -> Vec<Program> {
    // UTF-8 output: publisher names such as "Île-de-France" are otherwise written in the console code page
    let script = r#"[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; Get-AppxPackage | Where-Object { -not $_.IsFramework -and $_.SignatureKind -ne 'System' -and -not $_.NonRemovable } | ForEach-Object { [pscustomobject]@{ n = $_.Name; f = $_.PackageFullName; p = $_.Publisher; v = [string]$_.Version; l = $_.InstallLocation } } | ConvertTo-Json -Compress"#;
    let Ok(out) = quiet(Command::new("powershell").args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        script,
    ]))
    .output() else {
        return vec![];
    };
    parse_store(&out.stdout)
}

/// Reads the JSON the listing script prints. A stray non-UTF-8 byte must not hide the whole list.
fn parse_store(bytes: &[u8]) -> Vec<Program> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&String::from_utf8_lossy(bytes)) else {
        return vec![];
    };
    let items = if v.is_array() {
        v.as_array().cloned().unwrap_or_default()
    } else {
        vec![v]
    };
    let mut out: Vec<Program> = items
        .iter()
        .filter_map(|a| {
            let publisher = a["p"]
                .as_str()
                .unwrap_or("")
                .split(',')
                .next()
                .unwrap_or("")
                .trim_start_matches("CN=")
                .to_string();
            // some publishers are only an id such as 14D52771-DE3C-...: that tells the user nothing
            let publisher = if publisher.len() >= 30
                && publisher.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
            {
                String::new()
            } else {
                publisher
            };
            let id = a["n"].as_str()?.to_string();
            let location = a["l"].as_str().unwrap_or("").to_string();
            Some(Program {
                name: crate::debloat::title(&id),
                publisher,
                version: a["v"].as_str().unwrap_or("").into(),
                icon: store_icon(&location),
                location,
                uninstall: String::new(),
                quiet: None,
                kind: Kind::Store,
                size_kb: 0,
                installer_missing: false,
                package: a["f"].as_str()?.to_string(),
                app_id: id,
                hive: Hive::Cu,
                key: String::new(),
            })
        })
        .collect();
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

/// The logo file named in the app's manifest, or an empty string.
fn store_icon(install_dir: &str) -> String {
    if install_dir.is_empty() {
        return String::new();
    }
    let dir = std::path::Path::new(install_dir);
    let Ok(text) = std::fs::read_to_string(dir.join("AppxManifest.xml")) else {
        return String::new();
    };
    let Ok(doc) = roxmltree::Document::parse(&text) else {
        return String::new();
    };
    let logo = doc
        .descendants()
        .find_map(|n| n.attribute("Square44x44Logo"))
        .or_else(|| {
            doc.descendants()
                .find(|n| n.has_tag_name("Logo"))
                .and_then(|n| n.text())
        });
    logo.and_then(|l| crate::icons::pick_store_logo(dir, l))
        .map(|p| p.display().to_string())
        .unwrap_or_default()
}

pub fn leftovers(p: &Program, all: &[Program]) -> Vec<Leftover> {
    if p.kind == Kind::Store {
        vec![]
    } else {
        junk::find(p, all)
    }
}

/// Runs the program's own uninstaller and waits for it. `silent` uses the quiet command when one is known.
/// Remove-AppxPackage reports failure through its exit code; that must not look like success.
fn store_result(s: std::process::ExitStatus) -> Result<std::process::ExitStatus, String> {
    if s.success() {
        Ok(s)
    } else {
        Err(format!(
            "Windows could not remove the app (exit code {})",
            s.code().unwrap_or(-1)
        ))
    }
}

pub fn run_uninstaller(p: &Program, silent: bool) -> Result<std::process::ExitStatus, String> {
    if p.kind == Kind::Store {
        if crate::debloat::is_protected(&p.app_id) {
            return Err("Windows or other apps need this app".into());
        }
        let q = |s: &str| s.replace('\'', "''");
        let mut cmd = format!(
            "$ErrorActionPreference='Stop'; Remove-AppxPackage -Package '{}'",
            q(&p.package)
        );
        // as administrator, also drop the copy that new user accounts would get
        if crate::sys::is_admin() && !p.app_id.is_empty() {
            cmd += &format!(
                "; try {{ Get-AppxProvisionedPackage -Online | Where-Object {{ $_.DisplayName -eq '{}' }} | Remove-AppxProvisionedPackage -Online | Out-Null }} catch {{}}",
                q(&p.app_id)
            );
        }
        return quiet(Command::new("powershell").args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &cmd,
        ]))
        .status()
        .map_err(|e| e.to_string())
        .and_then(store_result);
    }
    if p.installer_missing {
        return Err("the uninstaller file no longer exists".into());
    }
    let cmd = if silent {
        p.quiet.as_deref().unwrap_or(&p.uninstall)
    } else {
        &p.uninstall
    };
    // /S makes cmd strip exactly the outer quotes; raw_arg keeps the publisher's own quoting
    Command::new("cmd")
        .raw_arg(format!("/S /C \"{cmd}\""))
        .status()
        .map_err(|e| e.to_string())
}

pub fn list_cmd(filter: Option<&String>) {
    let f = filter.map(|s| s.to_lowercase());
    for p in list_all()
        .iter()
        .filter(|p| f.as_ref().is_none_or(|f| p.name.to_lowercase().contains(f)))
    {
        println!("{:<50} {:<14} {}", p.name, p.version, p.publisher);
    }
}

fn pick(name: Option<&String>, all: &[Program]) -> Option<Program> {
    let q = name?.to_lowercase();
    if let Some(p) = all.iter().find(|p| p.name.to_lowercase() == q) {
        return Some(p.clone());
    }
    let m: Vec<&Program> = all
        .iter()
        .filter(|p| p.name.to_lowercase().contains(&q))
        .collect();
    if m.len() == 1 {
        return Some(m[0].clone());
    }
    println!("{} programs match, be more specific:", m.len());
    m.iter().for_each(|p| println!("  {}", p.name));
    None
}

fn print_left(l: &[Leftover]) {
    for x in l {
        println!("  [{:>2}] {:<9} {}", x.score, x.kind_label(), x.show());
    }
}

pub fn run(name: Option<&String>, apply: bool, yes: bool, silent: bool) {
    let all = list_all();
    let Some(p) = pick(name, &all) else {
        println!("Usage: swish uninstall <program name> [--apply] [--silent]");
        return;
    };
    println!(
        "Program: {} {}\nUninstaller: {}",
        p.name,
        p.version,
        p.quiet.as_ref().filter(|_| silent).unwrap_or(&p.uninstall)
    );
    if p.installer_missing {
        println!("The uninstaller file is missing: only the leftovers can be removed.");
    }
    println!(
        "Currently on disk/registry (score: 9+ is recommended, re-scanned after the uninstaller finishes):"
    );
    print_left(&leftovers(&p, &all));
    if !apply {
        println!("\nPreview only. Run again with --apply to uninstall and remove leftovers.");
        return;
    }
    if !yes && !confirm(&format!("Run the uninstaller for {}?", p.name)) {
        return;
    }
    if !p.installer_missing {
        match run_uninstaller(&p, silent) {
            Ok(s) if s.success() => {}
            Ok(s) => println!("Uninstaller exited with {s}. Scanning leftovers anyway."),
            Err(e) => return println!("Could not start the uninstaller: {e}"),
        }
    }
    let left: Vec<Leftover> = leftovers(&p, &all);
    if left.is_empty() {
        return println!("No leftovers found.");
    }
    println!("\nLeftovers:");
    print_left(&left);
    let chosen: Vec<Leftover> = left.into_iter().filter(Leftover::recommended).collect();
    if chosen.is_empty()
        || (!yes
            && !confirm(&format!(
                "Delete the {} recommended leftovers (registry is backed up first)?",
                chosen.len()
            )))
    {
        return;
    }
    let r = junk::remove(&chosen);
    println!(
        "Registry: {} deleted, {} skipped. Folders: {} deleted, {} skipped.",
        r.reg.ok, r.reg.bad, r.folders_ok, r.folders_bad
    );
}

#[cfg(test)]
mod store_tests {
    use super::*;

    #[test]
    fn a_stray_byte_does_not_empty_the_store_list() {
        // 0x8F is "Î" in the OEM code page: not valid UTF-8
        let mut json = br#"[{"n":"Microsoft.BingWeather","f":"Microsoft.BingWeather_1_x64__abc","p":"CN=X, S=)"#.to_vec();
        json.push(0x8F);
        json.extend_from_slice(br#"le","v":"1.0","l":""}]"#);
        let v = parse_store(&json);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "Bing Weather");
        assert_eq!(v[0].app_id, "Microsoft.BingWeather");
        assert!(v[0].icon.is_empty());
        assert!(parse_store(b"not json").is_empty());
    }

    #[test]
    fn a_failed_store_removal_is_an_error() {
        use std::os::windows::process::ExitStatusExt;
        assert!(store_result(std::process::ExitStatus::from_raw(0)).is_ok());
        assert!(store_result(std::process::ExitStatus::from_raw(1)).is_err());
    }
}
