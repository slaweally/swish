//! Finds the caches of programs that have no rule file: Chromium/Electron apps under AppData and
//! the temporary folders of Microsoft Store apps. Only folders from a fixed allow-list are ever
//! offered, and only inside a folder that has the matching signature. Nothing else is touched:
//! settings, cookies, local storage, databases, saves and documents never appear here.
use crate::i18n::{t, tf};
use crate::rules::{Act, Cleaner, Filter, Opt, Search};
use std::path::{Path, PathBuf};

/// Rebuildable Chromium/Electron folders, relative to a profile folder. Never add anything that can
/// hold user data (Local Storage, IndexedDB, Session Storage, Cookies, Network, Service Worker\Database).
const CHROMIUM_CACHES: [&str; 10] = [
    "Cache",
    "Code Cache",
    "GPUCache",
    "DawnCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "GrShaderCache",
    "ShaderCache",
    r"Service Worker\CacheStorage",
    r"Service Worker\ScriptCache",
];

/// Folders a Microsoft Store app uses for scratch data, relative to its package folder.
const STORE_TEMP: [&str; 3] = ["TempState", r"AC\INetCache", r"AC\Temp"];

/// Folder names that are caches in most programs but could be something else in a few: offered
/// separately, and not ticked by default.
/// Programs bundled inside many apps. They are not offered for closing.
const SHARED_RUNTIMES: [&str; 10] = [
    "node.exe",
    "python.exe",
    "pythonw.exe",
    "java.exe",
    "javaw.exe",
    "dotnet.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "conhost.exe",
];

const GENERIC: [&str; 4] = ["Cache", "Caches", "Temp", "Tmp"];

pub fn discovered() -> Vec<Cleaner> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    match (env("LOCALAPPDATA"), env("APPDATA")) {
        (Some(l), Some(r)) => discover_in(&l, &r),
        _ => vec![],
    }
}

/// A real folder (not a link or junction) that exists.
fn plain_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_dir())
}

fn subdirs(p: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(p)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| plain_dir(p))
                .collect()
        })
        .unwrap_or_default()
}

fn name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn slug(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

fn act(dir: &Path) -> Act {
    Act::Delete {
        search: Search::WalkAll,
        // a folder name with [ ] must not be read as a pattern
        paths: vec![glob::Pattern::escape(&dir.to_string_lossy())],
        filter: Filter::default(),
    }
}

/// True if the folder may be offered: a real folder that Windows or we do not protect.
fn offerable(p: &Path) -> bool {
    plain_dir(p) && crate::deleter::protected_reason(p).is_none()
}

pub fn discover_in(local: &Path, roaming: &Path) -> Vec<Cleaner> {
    let mut out: Vec<Cleaner> = vec![];
    let mut used_ids = std::collections::HashSet::new();
    for base in [local, roaming] {
        for app in subdirs(base) {
            let app_name = name(&app);
            let id = format!("found_{}", slug(&app_name));
            // our own folder and folders Windows manages (they have their own rules)
            if ["swish", "packages", "temp", "microsoft", "programs"]
                .iter()
                .any(|n| app_name.eq_ignore_ascii_case(n))
                || id == "found_"
                || !used_ids.insert(id.clone())
            {
                continue;
            }
            if let Some(c) = chromium_app(&app, &app_name, id) {
                out.push(c);
            }
        }
    }
    out.extend(store_apps(local));
    out.sort_by_key(|c| c.label.to_lowercase());
    out
}

/// Profile folders of a Chromium/Electron app: the app folder itself (Electron) and the profiles
/// inside `User Data` (Chrome style). A folder only counts with the Chromium signature: `GPUCache`
/// plus `Code Cache` or `Local State`.
fn chromium_profiles(app: &Path) -> Vec<PathBuf> {
    let mut roots = vec![app.to_path_buf()];
    let ud = app.join("User Data");
    if plain_dir(&ud) {
        roots.push(ud);
    }
    let mut out = vec![];
    for r in roots {
        let mut dirs = vec![r.clone()];
        dirs.extend(subdirs(&r).into_iter().filter(|d| {
            let n = name(d);
            n == "Default"
                || n.strip_prefix("Profile ")
                    .is_some_and(|x| x.parse::<u32>().is_ok())
        }));
        for d in dirs {
            let sig = plain_dir(&d.join("GPUCache"))
                && (plain_dir(&d.join("Code Cache"))
                    || d.join("Local State").is_file()
                    || r.join("Local State").is_file());
            if sig {
                out.push(d);
            }
        }
    }
    out
}

fn chromium_app(app: &Path, app_name: &str, id: String) -> Option<Cleaner> {
    let mut acts = vec![];
    let mut shown: Vec<String> = vec![];
    for p in chromium_profiles(app) {
        for rel in CHROMIUM_CACHES {
            let d = p.join(rel);
            if offerable(&d) {
                acts.push(act(&d));
                shown.push(d.display().to_string());
            }
        }
    }
    let mut options = vec![];
    if !acts.is_empty() {
        options.push(Opt {
            id: "cache".into(),
            label: t("found.cache"),
            description: tf("found.cache.desc", &[("folders", &shown.join("\n"))]),
            risky: false,
            default: true,
            acts,
        });
    }
    // plain "Cache"/"Temp" folders of a program that is not Chromium based: user decides
    let generic: Vec<PathBuf> = subdirs(app)
        .into_iter()
        .filter(|d| GENERIC.iter().any(|g| name(d).eq_ignore_ascii_case(g)))
        .filter(|d| offerable(d))
        .filter(|d| !shown.contains(&d.display().to_string()))
        .collect();
    if !generic.is_empty() {
        options.push(Opt {
            id: "folders".into(),
            label: t("found.generic"),
            description: tf(
                "found.generic.desc",
                &[(
                    "folders",
                    &generic
                        .iter()
                        .map(|d| d.display().to_string())
                        .collect::<Vec<_>>()
                        .join("\n"),
                )],
            ),
            risky: true,
            default: false,
            acts: generic.iter().map(|d| act(d)).collect(),
        });
    }
    if options.is_empty() {
        return None;
    }
    // programs that may be running from here, so the cleaner waits until they are closed
    let mut exes: Vec<String> = vec![format!("{}.exe", app_name.to_lowercase())];
    let mut look = vec![app.to_path_buf()];
    look.extend(
        subdirs(app)
            .into_iter()
            .filter(|d| name(d).starts_with("app-")),
    );
    for d in look {
        if let Ok(rd) = std::fs::read_dir(d) {
            exes.extend(
                rd.flatten()
                    .map(|e| name(&e.path()).to_lowercase())
                    .filter(|n| {
                        n.ends_with(".exe")
                            && !n.contains("uninst")
                            && !n.starts_with("update")
                            // shared runtimes serve many programs: closing them would hit unrelated work
                            && !SHARED_RUNTIMES.contains(&n.as_str())
                    }),
            );
        }
    }
    exes.sort();
    exes.dedup();
    Some(Cleaner {
        id,
        label: tf("found.label", &[("name", app_name)]),
        exes,
        options,
    })
}

/// One option for the scratch folders of every Store app.
fn store_apps(local: &Path) -> Option<Cleaner> {
    let mut acts = vec![];
    let mut shown = vec![];
    for pkg in subdirs(&local.join("Packages")) {
        for rel in STORE_TEMP {
            let d = pkg.join(rel);
            if offerable(&d) {
                acts.push(act(&d));
                shown.push(d.display().to_string());
            }
        }
    }
    (!acts.is_empty()).then(|| Cleaner {
        id: "found_store".into(),
        label: t("found.store"),
        exes: vec![],
        options: vec![Opt {
            id: "temp".into(),
            label: t("found.store.temp"),
            description: tf("found.store.temp.desc", &[("folders", &shown.join("\n"))]),
            risky: false,
            default: true,
            acts,
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clean;
    use std::collections::HashSet;
    use std::fs;

    fn put(root: &Path, rel: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "x").unwrap();
    }

    /// A fake profile in TEMP: a Chromium-style app, a plain app and a Store app, each with a cache
    /// and with data that must never go.
    fn fake(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let sb = std::env::temp_dir().join(format!("swish_discover_{name}"));
        let _ = fs::remove_dir_all(&sb);
        let (l, r) = (sb.join("Local"), sb.join("Roaming"));
        for f in [
            r"Roaming\Chatty\GPUCache\a",
            r"Roaming\Chatty\Code Cache\js\b",
            r"Roaming\Chatty\Cache\Cache_Data\c",
            r"Roaming\Chatty\Service Worker\CacheStorage\d",
            r"Roaming\Chatty\Local Storage\leveldb\KEEP1",
            r"Roaming\Chatty\IndexedDB\KEEP2",
            r"Roaming\Chatty\Cookies",
            r"Roaming\Chatty\Service Worker\Database\KEEP3",
            r"Roaming\Chatty\Local State",
            r"Local\Plain\Cache\e",
            r"Local\Plain\Saves\game.sav",
            r"Local\NoSignature\GPUCache\f",
            r"Local\NoSignature\Documents\a.docx",
            r"Local\Packages\Some.App_abc\TempState\g",
            r"Local\Packages\Some.App_abc\LocalState\KEEP4",
            r"Local\Packages\Some.App_abc\AC\INetCache\h",
        ] {
            put(&sb, f);
        }
        (sb, l, r)
    }

    #[test]
    fn only_signed_caches_are_offered_and_data_stays() {
        let (sb, l, r) = fake("offer");
        let found = discover_in(&l, &r);
        let ids: Vec<&str> = found.iter().map(|c| c.id.as_str()).collect();
        assert!(
            ids.contains(&"found_chatty") && ids.contains(&"found_plain"),
            "{ids:?}"
        );
        assert!(ids.contains(&"found_store"), "{ids:?}");
        assert!(
            !ids.contains(&"found_nosignature"),
            "GPUCache alone is not a signature"
        );
        // plain "Cache" of a non-Chromium app is offered but not ticked
        let plain = found.iter().find(|c| c.id == "found_plain").unwrap();
        assert!(plain.options.iter().all(|o| !o.default && o.risky));
        let sel = clean::selection(&found, true);
        let plan = clean::scan(&found, &sel, &|_| {});
        let files: Vec<String> = plan.files_for_test();
        for keep in [
            "KEEP1",
            "KEEP2",
            "KEEP3",
            "KEEP4",
            "Cookies",
            "game.sav",
            "a.docx",
            "Local State",
        ] {
            assert!(
                !files.iter().any(|f| f.ends_with(keep)),
                "{keep} must not be offered: {files:?}"
            );
        }
        for gone in [
            r"GPUCache\a",
            r"js\b",
            r"Cache_Data\c",
            r"CacheStorage\d",
            r"Cache\e",
            r"TempState\g",
            r"INetCache\h",
        ] {
            assert!(
                files.iter().any(|f| f.ends_with(gone)),
                "{gone} should be found: {files:?}"
            );
        }
        let _ = fs::remove_dir_all(&sb);
    }

    #[test]
    fn cleaning_removes_the_caches_and_leaves_everything_else() {
        let (sb, l, r) = fake("apply");
        let found = discover_in(&l, &r);
        let sel: HashSet<String> = clean::selection(&found, true);
        let plan = clean::scan(&found, &sel, &|_| {});
        let rep = clean::apply(&plan, &|_| {});
        assert_eq!(rep.failed, 0);
        // the action log names exactly what was deleted, and never a kept file
        let log = fs::read_to_string(rep.log.as_ref().expect("a log is written")).unwrap();
        assert!(
            log.contains("deleted\t") && log.contains("Cache_Data"),
            "{log}"
        );
        assert!(!log.contains("KEEP1") && !log.contains("game.sav"), "{log}");
        for gone in [
            r"Roaming\Chatty\Cache\Cache_Data\c",
            r"Roaming\Chatty\GPUCache\a",
            r"Local\Plain\Cache\e",
            r"Local\Packages\Some.App_abc\TempState\g",
        ] {
            assert!(!sb.join(gone).exists(), "{gone} should be gone");
        }
        for keep in [
            r"Roaming\Chatty\Local Storage\leveldb\KEEP1",
            r"Roaming\Chatty\IndexedDB\KEEP2",
            r"Roaming\Chatty\Cookies",
            r"Roaming\Chatty\Service Worker\Database\KEEP3",
            r"Roaming\Chatty\Local State",
            r"Local\Plain\Saves\game.sav",
            r"Local\NoSignature\Documents\a.docx",
            r"Local\NoSignature\GPUCache\f",
            r"Local\Packages\Some.App_abc\LocalState\KEEP4",
        ] {
            assert!(sb.join(keep).exists(), "{keep} must still exist");
        }
        let _ = fs::remove_dir_all(&sb);
    }

    #[test]
    fn a_junction_inside_a_cache_folder_is_not_followed() {
        let (sb, l, r) = fake("junction");
        let keep = sb.join("outside");
        put(&sb, r"outside\precious.txt");
        let link = r.join(r"Chatty\Cache\link");
        let out = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(&keep)
            .output()
            .unwrap();
        assert!(out.status.success(), "mklink failed");
        let found = discover_in(&l, &r);
        let plan = clean::scan(&found, &clean::selection(&found, true), &|_| {});
        clean::apply(&plan, &|_| {});
        assert!(
            keep.join("precious.txt").exists(),
            "target of the junction untouched"
        );
        let _ = fs::remove_dir_all(&sb);
    }
}
