//! Loads cleaner definitions (BleachBit CleanerML format) embedded from `rules/`.
use crate::registry::{Finding, Hive};
use crate::special::Special;
use crate::util::expand_env;
use include_dir::{Dir, include_dir};
use regex::Regex;
use std::collections::HashMap;
use std::path::PathBuf;

static RULES: Dir = include_dir!("$CARGO_MANIFEST_DIR/rules");

/// Options with these ids are cleaned by default (BleachBit's risky ones carry a <warning>).
const SAFE_IDS: [&str; 7] = [
    "cache",
    "temp",
    "tmp",
    "logs",
    "log",
    "debug_logs",
    "crash_reports",
];

pub struct Cleaner {
    pub id: String,
    pub label: String,
    pub exes: Vec<String>,
    pub options: Vec<Opt>,
}

pub struct Opt {
    pub id: String,
    pub label: String,
    pub description: String,
    pub risky: bool,
    pub default: bool,
    pub acts: Vec<Act>,
}

#[derive(Clone, Copy)]
pub enum Search {
    File,
    Glob,
    WalkFiles,
    WalkAll,
    WalkTop,
}

#[derive(Default)]
pub struct Filter {
    pub name: Option<Regex>,
    pub not_name: Option<Regex>,
    pub path: Option<Regex>,
    pub not_path: Option<Regex>,
    pub kind: Option<char>,
    /// Files changed more recently than this are left alone (min_age_hours attribute).
    pub min_age: Option<std::time::Duration>,
}

pub enum Act {
    Delete {
        search: Search,
        paths: Vec<String>,
        filter: Filter,
    },
    /// Edits a file in place: database rows, JSON keys, INI lines.
    Special {
        kind: Special,
        search: Search,
        paths: Vec<String>,
        filter: Filter,
    },
    Reg(Finding),
    Recycle,
    /// Runs a helper program, for example `ipconfig /flushdns`.
    Exec {
        program: String,
        args: String,
        before: bool,
    },
    Clipboard,
    /// Nothing to do on our side (for example a shell refresh).
    Noop,
    /// Needs a special handler (sqlite, json, cookies...) that does not exist yet.
    Unsupported,
}

pub fn load() -> Vec<Cleaner> {
    let mut v: Vec<Cleaner> = RULES
        .files()
        .filter(|f| f.path().extension().is_some_and(|e| e == "xml"))
        .filter_map(|f| parse(f.contents_utf8()?))
        .collect();
    v.sort_by_key(|c| c.label.to_lowercase());
    v
}

fn parse(xml: &str) -> Option<Cleaner> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "cleaner" || root.attribute("os").is_some_and(|o| o != "windows") {
        return None;
    }
    let text = |n: roxmltree::Node, tag: &str| {
        n.children()
            .find(|c| c.has_tag_name(tag))
            .and_then(|c| c.text())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let for_windows = |n: &roxmltree::Node| n.attribute("os").is_none_or(|o| o == "windows");

    let mut vars: HashMap<String, Vec<String>> = HashMap::new();
    for var in root.children().filter(|c| c.has_tag_name("var")) {
        let mut vals = vec![];
        for val in var
            .children()
            .filter(|c| c.has_tag_name("value") && for_windows(c))
        {
            let s = expand_all(val.text().unwrap_or("").trim());
            if val.attribute("search") == Some("glob") {
                vals.extend(
                    glob_paths(&s)
                        .iter()
                        .map(|p| p.to_string_lossy().into_owned()),
                );
            } else {
                vals.push(s);
            }
        }
        vars.insert(var.attribute("name")?.to_lowercase(), vals);
    }

    let exes = root
        .children()
        .filter(|c| {
            c.has_tag_name("running")
                && c.attribute("type") == Some("exe")
                && c.attribute("os") == Some("windows")
        })
        .filter_map(|c| c.text().map(|t| t.trim().to_lowercase()))
        .collect();

    let options = root
        .children()
        .filter(|c| c.has_tag_name("option"))
        .map(|o| {
            let id = o.attribute("id").unwrap_or("").to_string();
            let risky = o.children().any(|c| c.has_tag_name("warning"));
            let default = o.attribute("default") == Some("true")
                || (!risky && SAFE_IDS.contains(&id.as_str()));
            let acts = o
                .children()
                .filter(|c| c.has_tag_name("action") && for_windows(c))
                .map(|a| parse_act(&a, &vars))
                .collect();
            let label = Some(text(o, "label"))
                .filter(|l| !l.is_empty())
                .unwrap_or_else(|| id.clone());
            Opt {
                label,
                description: text(o, "description"),
                id,
                risky,
                default,
                acts,
            }
        })
        .collect();

    Some(Cleaner {
        id: root.attribute("id")?.to_string(),
        label: text(root, "label"),
        exes,
        options,
    })
}

fn parse_act(a: &roxmltree::Node, vars: &HashMap<String, Vec<String>>) -> Act {
    let at = |n: &str| a.attribute(n).unwrap_or("");
    let cmd = at("command");
    let special = Special::from_command(cmd, a);
    if cmd == "delete" || cmd == "cookie" || special.is_some() {
        {
            let search = match at("search") {
                "file" => Search::File,
                "glob" => Search::Glob,
                "walk.files" => Search::WalkFiles,
                "walk.all" => Search::WalkAll,
                "walk.top" => Search::WalkTop,
                _ => return Act::Unsupported,
            };
            let re = |n: &str| {
                let s = at(n);
                if s.is_empty() {
                    Ok(None)
                } else {
                    Regex::new(&format!("(?i){s}")).map(Some)
                }
            };
            let (Ok(name), Ok(not_name), Ok(path), Ok(not_path)) = (
                re("regex"),
                re("nregex"),
                re("wholeregex"),
                re("nwholeregex"),
            ) else {
                return Act::Unsupported; // regex syntax Rust lacks, such as lookaround
            };
            let filter = Filter {
                name,
                not_name,
                path,
                not_path,
                kind: at("type").chars().next(),
                min_age: at("min_age_hours")
                    .parse::<u64>()
                    .ok()
                    .map(|h| std::time::Duration::from_secs(h * 3600)),
            };
            let paths = expand_path(at("path"), vars, 0);
            return match special {
                Some(kind) => Act::Special {
                    kind,
                    search,
                    paths,
                    filter,
                },
                None => Act::Delete {
                    search,
                    paths,
                    filter,
                },
            };
        }
    }
    match cmd {
        "winreg" => {
            let Some((root, key)) = at("path").split_once('\\') else {
                return Act::Unsupported;
            };
            let hive = match root {
                "HKCU" => Hive::Cu,
                "HKLM" => Hive::Lm,
                _ => return Act::Unsupported,
            };
            let value = a.attribute("name").map(str::to_string);
            Act::Reg(Finding {
                hive,
                key: key.to_string(),
                value,
                why: "cleaner rule".into(),
            })
        }
        "recycle_bin" => Act::Recycle,
        "clipboard" => Act::Clipboard,
        "exec" => Act::Exec {
            program: at("program").to_string(),
            args: at("args").to_string(),
            before: at("when") == "before",
        },
        "win.shell.change.notify" => Act::Noop,
        _ => Act::Unsupported,
    }
}

fn replace_ci(s: &str, from: &str, to: &str) -> String {
    let (ls, lf) = (s.to_ascii_lowercase(), from.to_ascii_lowercase());
    match ls.find(&lf) {
        Some(i) => format!(
            "{}{}{}",
            &s[..i],
            to,
            replace_ci(&s[i + from.len()..], from, to)
        ),
        None => s.to_string(),
    }
}

/// %VAR%, $VAR and ~ expansion. `$$name$$` markers are left for expand_path.
fn expand_all(s: &str) -> String {
    let profile = std::env::var("USERPROFILE").unwrap_or_default();
    let s = replace_ci(s, "%CommonAppData%", "%ProgramData%");
    let s = replace_ci(
        &s,
        "%LocalAppDataLow%",
        &format!(r"{profile}\AppData\LocalLow"),
    );
    let s = replace_ci(&s, "%Documents%", &format!(r"{profile}\Documents"));
    let s = expand_env(&s);
    let c: Vec<char> = s.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < c.len() {
        if c[i] != '$' {
            out.push(c[i]);
            i += 1;
        } else if c.get(i + 1) == Some(&'$') {
            out.push_str("$$");
            i += 2;
        } else {
            let mut j = i + 1;
            while j < c.len() && (c[j].is_alphanumeric() || c[j] == '_') {
                j += 1;
            }
            let name: String = c[i + 1..j].iter().collect();
            match std::env::var(&name) {
                Ok(v) if j > i + 1 => {
                    out.push_str(&v);
                    i = j;
                }
                _ => {
                    out.push('$');
                    i += 1;
                }
            }
        }
    }
    match out.strip_prefix('~') {
        Some(rest) => format!("{profile}{rest}"),
        None => out,
    }
}

/// Expands `$$var$$` (multi-valued), environment variables and slashes.
/// Anything unresolved or not absolute is dropped: never guess a path to delete.
pub fn expand_path(raw: &str, vars: &HashMap<String, Vec<String>>, depth: u8) -> Vec<String> {
    if let Some(a) = raw.find("$$") {
        let Some(b) = raw[a + 2..].find("$$").filter(|_| depth < 5) else {
            return vec![];
        };
        let Some(vals) = vars.get(&raw[a + 2..a + 2 + b].to_lowercase()) else {
            return vec![];
        };
        return vals
            .iter()
            .flat_map(|v| {
                expand_path(
                    &format!("{}{}{}", &raw[..a], v, &raw[a + 2 + b + 2..]),
                    vars,
                    depth + 1,
                )
            })
            .collect();
    }
    let e = expand_all(raw).replace('/', "\\");
    if e.contains('%') || !PathBuf::from(&e).is_absolute() {
        return vec![];
    }
    vec![e]
}

/// Expands wildcards, case-insensitively. A pattern without wildcards is returned as is.
pub fn glob_paths(pattern: &str) -> Vec<PathBuf> {
    if !pattern.contains(['*', '?', '[']) {
        return vec![PathBuf::from(pattern)];
    }
    let opts = glob::MatchOptions {
        case_sensitive: false,
        ..Default::default()
    };
    glob::glob_with(pattern, opts)
        .map(|g| g.flatten().collect())
        .unwrap_or_default()
}

/// The user's own "Custom files and folders" as a cleaner. Entries that could remove too much
/// (a drive, the user profile, Windows) are ignored.
pub fn custom_cleaner(entries: &[String]) -> Option<Cleaner> {
    let protected: Vec<String> = [
        "USERPROFILE",
        "WINDIR",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "APPDATA",
        "LOCALAPPDATA",
        "SystemDrive",
    ]
    .iter()
    .filter_map(|k| std::env::var(k).ok())
    .map(|p| p.trim_end_matches('\\').to_lowercase())
    .collect();
    let acts: Vec<Act> = entries
        .iter()
        .filter_map(|e| expand_path(e.trim(), &HashMap::new(), 0).into_iter().next())
        .filter(|p| {
            let low = p.trim_end_matches('\\').to_lowercase();
            // for a wildcard, judge the folder in front of it
            let fixed: PathBuf = PathBuf::from(p)
                .components()
                .take_while(|c| !c.as_os_str().to_string_lossy().contains(['*', '?']))
                .collect();
            fixed.components().count() >= 4
                && !protected.contains(&low)
                && !crate::util::in_windows_dir(&fixed)
                && crate::deleter::protected_reason(&fixed).is_none()
        })
        .map(|p| {
            let (search, filter) = if p.contains(['*', '?']) {
                (Search::Glob, Filter::default())
            } else if PathBuf::from(&p).is_dir() {
                (Search::WalkAll, Filter::default())
            } else {
                (Search::File, Filter::default())
            };
            Act::Delete {
                search,
                paths: vec![p],
                filter,
            }
        })
        .collect();
    (!acts.is_empty()).then(|| Cleaner {
        id: "custom".into(),
        label: crate::i18n::t("custom.title"),
        exes: vec![],
        options: vec![Opt {
            id: "folders".into(),
            label: crate::i18n::t("custom.option"),
            description: String::new(),
            risky: false,
            default: true,
            acts,
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Safety net for every delete rule: a mistyped path must break the build, not delete a user's files.
    /// The folder in front of the first wildcard must be deep enough and may not be a drive, a
    /// profile, a program folder or one of the user's own folders (Documents, Desktop, ...).
    #[test]
    fn no_rule_can_delete_a_users_own_folders() {
        let env = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|v| v.trim_end_matches('\\').to_lowercase())
        };
        let home = env("USERPROFILE").unwrap();
        let exact: Vec<String> = [
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramData",
            "WINDIR",
            "SystemDrive",
            "PUBLIC",
        ]
        .iter()
        .filter_map(|k| env(k))
        .collect();
        let user_dirs = [
            "documents",
            "desktop",
            "downloads",
            "pictures",
            "videos",
            "music",
            "onedrive",
            "saved games",
            "favorites",
            "contacts",
        ]
        .map(|d| format!(r"{home}\{d}"));
        // Windows leftovers that live at the drive root on purpose (system folders, not user data)
        let root_ok = ["system.windows_old", "system.upgrade_leftovers"];
        let mut bad = vec![];
        for c in load() {
            for o in &c.options {
                if root_ok.contains(&format!("{}.{}", c.id, o.id).as_str()) {
                    continue;
                }
                for a in &o.acts {
                    let (Act::Delete { paths, .. } | Act::Special { paths, .. }) = a else {
                        continue;
                    };
                    for p in paths {
                        let fixed: PathBuf = PathBuf::from(p)
                            .components()
                            .take_while(|c| {
                                !c.as_os_str().to_string_lossy().contains(['*', '?', '['])
                            })
                            .collect();
                        let low = fixed
                            .to_string_lossy()
                            .trim_end_matches('\\')
                            .to_lowercase();
                        let under_user_dir = user_dirs
                            .iter()
                            .any(|d| low == *d || low.starts_with(&format!("{d}\\")));
                        if fixed.components().count() < 4 || exact.contains(&low) || under_user_dir
                        {
                            bad.push(format!("{}.{}: {p}", c.id, o.id));
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "rules that could reach user data: {bad:#?}");
    }

    #[test]
    fn dollar_names_survive_and_custom_folders_are_guarded() {
        let v = HashMap::new();
        assert_eq!(
            expand_path(r"C:\$Windows.~BT", &v, 0),
            vec![r"C:\$Windows.~BT"]
        );
        let home = std::env::var("USERPROFILE").unwrap();
        let bad = [
            r"C:\".to_string(),
            r"C:\Windows\Temp".into(),
            home.clone(),
            format!(r"{home}\Documents"),
            format!(r"{home}\Desktop"),
            format!(r"{home}\Downloads"),
            format!(r"{home}\Documents\*"),
            format!(r"{home}\Pictures\*.jpg"),
        ];
        assert!(
            custom_cleaner(&bad).is_none(),
            "every one of these must be refused"
        );
        let ok = custom_cleaner(&[format!(r"{home}\Documents\old-cache")])
            .expect("a subfolder is allowed");
        assert_eq!(ok.options[0].acts.len(), 1);
    }

    #[test]
    fn expands_multi_value_vars() {
        let mut v = HashMap::new();
        v.insert(
            "p".to_string(),
            vec![r"C:\a".to_string(), r"C:\b".to_string()],
        );
        assert_eq!(expand_path("$$p$$/x", &v, 0), vec![r"C:\a\x", r"C:\b\x"]);
        assert!(expand_path("$$nope$$/x", &v, 0).is_empty());
        assert!(expand_path(r"%NO_SUCH_VAR_X%\x", &v, 0).is_empty());
        assert!(expand_path(r"relative\x", &v, 0).is_empty());
    }

    #[test]
    fn glob_handles_backslash_paths_case_insensitively() {
        let d = std::env::temp_dir().join("ci_glob_test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Profiles\\abc.default\\cache2")).unwrap();
        let pat = format!(r"{}\profiles\*\CACHE2", d.display());
        assert_eq!(glob_paths(&pat).len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn every_rule_file_parses() {
        for f in RULES
            .files()
            .filter(|f| f.path().extension().is_some_and(|e| e == "xml"))
        {
            let xml = f.contents_utf8().unwrap();
            roxmltree::Document::parse(xml)
                .unwrap_or_else(|e| panic!("{}: {e}", f.path().display()));
        }
    }

    #[test]
    fn all_embedded_rules_load_with_absolute_paths() {
        let cleaners = load();
        assert!(
            cleaners.len() >= 30,
            "only {} cleaners parsed",
            cleaners.len()
        );
        assert!(cleaners.iter().any(|c| c.id == "firefox"));
        for a in cleaners
            .iter()
            .flat_map(|c| &c.options)
            .flat_map(|o| &o.acts)
        {
            if let Act::Delete { paths, .. } = a {
                assert!(paths.iter().all(|p| PathBuf::from(p).is_absolute()));
            }
        }
    }
}
