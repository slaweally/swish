//! Everything that starts with Windows, with an on/off switch for each item:
//! registry Run keys, Startup folders, logon/boot scheduled tasks and third-party services.
//! Switching off keeps the entry (Windows' own "StartupApproved" flag, as Task Manager does).
use crate::registry::{self, Finding, Hive};
use crate::util::{expand_env, in_windows_dir, quiet};
use std::path::PathBuf;
use std::process::Command;
use winreg::enums::*;
use winreg::{RegKey, RegValue};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Registry,
    Folder,
    Task,
    Service,
}

#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub command: String,
    pub kind: Kind,
    /// "Current user", "All users", "System".
    pub scope: &'static str,
    pub enabled: bool,
    hive: Hive,
    /// Registry key, folder, task path+name or service key, depending on `kind`.
    loc: String,
    /// StartupApproved sub key that holds the on/off flag.
    approved: &'static str,
}

const RUN: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const SERVICES: &str = r"SYSTEM\CurrentControlSet\Services";

fn root(h: Hive) -> RegKey {
    RegKey::predef(if h == Hive::Lm {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    })
}

/// Windows stores "disabled" as a binary value whose first byte is odd (03).
fn approved_enabled(h: Hive, sub: &str, name: &str) -> bool {
    root(h)
        .open_subkey(format!(r"{APPROVED}\{sub}"))
        .and_then(|k| k.get_raw_value(name))
        .map(|v| v.bytes.first().is_none_or(|b| b % 2 == 0))
        .unwrap_or(true)
}

fn startup_folders() -> Vec<(Hive, PathBuf, &'static str)> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let tail = r"Microsoft\Windows\Start Menu\Programs\Startup";
    [
        (Hive::Cu, env("APPDATA"), "Current user"),
        (Hive::Lm, env("ProgramData"), "All users"),
    ]
    .into_iter()
    .filter_map(|(h, b, s)| b.map(|b| (h, b.join(tail), s)))
    .collect()
}

fn ps_tasks() -> Vec<Entry> {
    let script = r#"Get-ScheduledTask | Where-Object { $_.TaskPath -notlike '\Microsoft\*' -and ($_.Triggers | Where-Object { $_.CimClass.CimClassName -match 'Logon|Boot' }) } | ForEach-Object { [pscustomobject]@{ p = $_.TaskPath; n = $_.TaskName; s = [string]$_.State; c = (($_.Actions | Select-Object -First 1) | ForEach-Object { "$($_.Execute) $($_.Arguments)" }) } } | ConvertTo-Json -Compress"#;
    let Ok(out) = quiet(Command::new("powershell").args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        script,
    ]))
    .output() else {
        return vec![];
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return vec![];
    };
    let items = if v.is_array() {
        v.as_array().cloned().unwrap_or_default()
    } else {
        vec![v]
    };
    items
        .iter()
        .filter_map(|t| {
            let (path, name) = (t["p"].as_str()?, t["n"].as_str()?);
            Some(Entry {
                name: name.to_string(),
                command: t["c"].as_str().unwrap_or("").trim().to_string(),
                kind: Kind::Task,
                scope: "Scheduled task",
                enabled: t["s"].as_str() != Some("Disabled"),
                hive: Hive::Lm,
                loc: format!("{path}{name}"),
                approved: "",
            })
        })
        .collect()
}

fn services() -> Vec<Entry> {
    let Ok(all) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(SERVICES) else {
        return vec![];
    };
    all.enum_keys()
        .flatten()
        .filter_map(|key| {
            let k = all.open_subkey(&key).ok()?;
            let (ty, start) = (
                k.get_value::<u32, _>("Type").ok()?,
                k.get_value::<u32, _>("Start").ok()?,
            );
            let image = k.get_value::<String, _>("ImagePath").ok()?;
            let low = image.to_lowercase();
            // own/shared-process Win32 services only; Windows' own services are not listed
            if ty & 0x30 == 0
                || !matches!(start, 2 | 4)
                || low.contains("windows defender")
                || low.starts_with(r"\systemroot")
                || in_windows_dir(&PathBuf::from(expand_env(image.trim_matches('"'))))
            {
                return None;
            }
            let display = k
                .get_value::<String, _>("DisplayName")
                .ok()
                .filter(|d| !d.starts_with('@'))
                .unwrap_or_else(|| key.clone());
            Some(Entry {
                name: display,
                command: image,
                kind: Kind::Service,
                scope: "Service",
                enabled: start == 2,
                hive: Hive::Lm,
                loc: key,
                approved: "",
            })
        })
        .collect()
}

pub fn list() -> Vec<Entry> {
    let mut out = vec![];
    for (h, key, sub, scope) in [
        (Hive::Cu, RUN, "Run", "Current user"),
        (Hive::Lm, RUN, "Run", "All users"),
        (Hive::Lm, RUN32, "Run32", "All users"),
    ] {
        let Ok(k) = root(h).open_subkey_with_flags(key, KEY_READ) else {
            continue;
        };
        for (name, _) in k.enum_values().flatten() {
            let command = k.get_value::<String, _>(&name).unwrap_or_default();
            out.push(Entry {
                enabled: approved_enabled(h, sub, &name),
                name,
                command,
                kind: Kind::Registry,
                scope,
                hive: h,
                loc: key.to_string(),
                approved: sub,
            });
        }
    }
    for (h, dir, scope) in startup_folders() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            out.push(Entry {
                enabled: approved_enabled(h, "StartupFolder", &name),
                command: e.path().to_string_lossy().into_owned(),
                name,
                kind: Kind::Folder,
                scope,
                hive: h,
                loc: dir.to_string_lossy().into_owned(),
                approved: "StartupFolder",
            });
        }
    }
    out.extend(ps_tasks());
    out.extend(services());
    out.sort_by_key(|e| (e.kind as u8, e.name.to_lowercase()));
    out
}

fn schtasks(args: &[&str]) -> Result<(), String> {
    let o = quiet(Command::new("schtasks").args(args))
        .output()
        .map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
    }
}

/// Turns an entry on or off. System-wide items need administrator rights.
pub fn set_enabled(e: &Entry, enabled: bool) -> Result<(), String> {
    match e.kind {
        Kind::Registry | Kind::Folder => {
            let (k, _) = root(e.hive)
                .create_subkey(format!(r"{APPROVED}\{}", e.approved))
                .map_err(|e| e.to_string())?;
            let mut bytes = vec![0u8; 12];
            bytes[0] = if enabled { 2 } else { 3 };
            k.set_raw_value(
                &e.name,
                &RegValue {
                    bytes: bytes.into(),
                    vtype: REG_BINARY,
                },
            )
            .map_err(|e| e.to_string())
        }
        Kind::Task => schtasks(&[
            "/Change",
            "/TN",
            &e.loc,
            if enabled { "/ENABLE" } else { "/DISABLE" },
        ]),
        // only 2 (automatic) and 4 (disabled) are ever listed, so this can always be undone
        Kind::Service => root(Hive::Lm)
            .open_subkey_with_flags(format!(r"{SERVICES}\{}", e.loc), KEY_SET_VALUE)
            .and_then(|k| k.set_value("Start", &(if enabled { 2u32 } else { 4u32 })))
            .map_err(|e| e.to_string()),
    }
}

pub fn can_delete(e: &Entry) -> bool {
    e.kind != Kind::Service
}

/// Removes the entry for good. Registry values are backed up first.
pub fn delete(e: &Entry) -> Result<(), String> {
    match e.kind {
        Kind::Registry => {
            let a = registry::apply(&[Finding {
                hive: e.hive,
                key: e.loc.clone(),
                value: Some(e.name.clone()),
                why: "Startup entry".into(),
            }]);
            if a.ok == 1 {
                Ok(())
            } else {
                Err(
                    "could not back up or delete it (administrator needed for system-wide entries)"
                        .into(),
                )
            }
        }
        // to the Recycle Bin, so a shortcut can be restored
        Kind::Folder => {
            crate::util::recycle(&PathBuf::from(&e.loc).join(&e.name)).map_err(|e| e.to_string())
        }
        Kind::Task => {
            // keep the task definition so it can be re-imported with schtasks /Create /XML
            let xml = quiet(Command::new("schtasks").args(["/Query", "/TN", &e.loc, "/XML"]))
                .output()
                .map_err(|e| e.to_string())?;
            let dir = crate::settings::data_dir().join("backups").join("tasks");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let file = dir.join(format!(
                "{}.xml",
                e.loc.trim_matches('\\').replace(['\\', '/', ':'], "_")
            ));
            if !xml.status.success() || std::fs::write(&file, &xml.stdout).is_err() {
                return Err("could not back up the task, so it was not deleted".into());
            }
            schtasks(&["/Delete", "/TN", &e.loc, "/F"])
        }
        Kind::Service => Err("services can only be switched off".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disable_and_enable_roundtrip() {
        let name = "SwishTestEntry";
        let (run, _) = root(Hive::Cu).create_subkey(RUN).unwrap();
        run.set_value(name, &r"C:\nonexistent\swish-test.exe")
            .unwrap();
        let find = || {
            list()
                .into_iter()
                .find(|e| e.name == name && e.kind == Kind::Registry)
                .expect("entry listed")
        };
        assert!(find().enabled);
        set_enabled(&find(), false).unwrap();
        assert!(!find().enabled);
        set_enabled(&find(), true).unwrap();
        assert!(find().enabled);
        // cleanup, whatever happened above
        run.delete_value(name).ok();
        root(Hive::Cu)
            .open_subkey_with_flags(format!(r"{APPROVED}\Run"), KEY_SET_VALUE)
            .and_then(|k| k.delete_value(name))
            .ok();
    }
}
