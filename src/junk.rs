//! Finds what an uninstalled program left behind and says how sure it is.
//!
//! The idea of scoring every candidate (name match, depth, publisher, still used by another
//! program...) comes from Bulk Crap Uninstaller (Apache-2.0); the code and numbers are our own.
use crate::registry::{self, Finding, Hive};
use crate::uninstall::Program;
use crate::util::{expand_env, in_windows_dir, parse_exe, quiet};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub enum Item {
    Dir(PathBuf),
    Reg(Finding),
    Service(String),
}

#[derive(Clone, Debug)]
pub struct Leftover {
    pub item: Item,
    pub score: i32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Level {
    VeryGood,
    Good,
    Questionable,
    Bad,
}

impl Leftover {
    pub fn level(&self) -> Level {
        match self.score {
            12.. => Level::VeryGood,
            9..=11 => Level::Good,
            7..=8 => Level::Questionable,
            _ => Level::Bad,
        }
    }
    /// Pre-ticked in the window: Good or better.
    pub fn recommended(&self) -> bool {
        self.score >= 9
    }
    pub fn show(&self) -> String {
        match &self.item {
            Item::Dir(d) => d.display().to_string(),
            Item::Reg(f) => f.show(),
            Item::Service(s) => format!("Service {s}"),
        }
    }
    pub fn kind_label(&self) -> &'static str {
        match self.item {
            Item::Dir(_) => "Folder",
            Item::Reg(_) => "Registry",
            Item::Service(_) => "Service",
        }
    }
}

const SKIP_DIRS: [&str; 24] = [
    "microsoft",
    "microsoft games",
    "temp",
    "common",
    "common files",
    "clients",
    "downloads",
    "desktop",
    "internet explorer",
    "windows",
    "windows nt",
    "windows photo viewer",
    "windows mail",
    "windows defender",
    "windows media player",
    "uninstall information",
    "reference assemblies",
    "installshield installation information",
    "installer",
    "winsxs",
    "windowsapps",
    "directx",
    "packages",
    "modifiableinstalls",
];
const SKIP_KEYS: [&str; 9] = [
    "microsoft",
    "wow6432node",
    "windows",
    "classes",
    "clients",
    "registeredapplications",
    "policies",
    "odbc",
    "intel",
];
const QUESTIONABLE: [&str; 6] = [
    "install",
    "settings",
    "config",
    "configuration",
    "users",
    "data",
];

fn norm(s: &str) -> String {
    s.replace(['_', '-'], " ").to_lowercase().trim().to_string()
}

fn levenshtein(a: &str, b: &str, limit: usize) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > limit {
        return limit + 1;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push(
                (prev[j] + usize::from(ca != cb))
                    .min(prev[j + 1] + 1)
                    .min(cur[j] + 1),
            );
        }
        prev = cur;
    }
    prev[b.len()]
}

/// "Foo App 1.2.3 (x64)" -> also "foo app"; and without the publisher in front.
fn name_forms(p: &Program) -> Vec<String> {
    let name = norm(&p.name);
    let mut words: Vec<&str> = name.split_whitespace().collect();
    while words.len() > 1
        && words.last().is_some_and(|w| {
            w.starts_with(|c: char| c.is_ascii_digit() || c == '(' || *w == "x64" || *w == "x86")
        })
    {
        words.pop();
    }
    let mut v = vec![name.clone(), words.join(" ")];
    let publisher = norm(&p.publisher);
    if publisher.len() > 4 && name.contains(&publisher) {
        v.push(name.replace(&publisher, "").trim().to_string());
    }
    v.retain(|f| f.chars().count() > 4);
    v.dedup();
    v
}

enum Class {
    Perfect,
    Dodgy,
}

fn classify(forms: &[String], item: &str) -> Option<Class> {
    let item = norm(item);
    if item.chars().count() <= 4 {
        return None;
    }
    let mut best = None;
    for f in forms {
        let shortest = f.chars().count().min(item.chars().count());
        let d = levenshtein(f, &item, shortest / 3 + 1);
        if d <= 1 {
            return Some(Class::Perfect);
        }
        if f.contains(&item) || item.contains(f.as_str()) || d < shortest / 3 {
            best = Some(Class::Dodgy);
        }
    }
    best
}

struct Ctx<'a> {
    prog: &'a Program,
    others: &'a [Program],
    forms: Vec<String>,
    publisher: String,
    location: Option<PathBuf>,
}

impl Ctx<'_> {
    fn base_score(&self, item: &str, parent: &str, level: i32) -> Option<i32> {
        let mut s = match classify(&self.forms, item)? {
            Class::Perfect => 7,
            Class::Dodgy => 3,
        };
        s += 2 - 2 * level;
        let it = norm(item);
        if self.publisher.len() > 3
            && self.publisher.contains(&it)
            && !self.forms.contains(&self.publisher)
        {
            s -= 4; // "Adobe" is a company folder, not this program's
        }
        if level > 0 && self.publisher.len() > 3 && self.publisher.contains(&norm(parent)) {
            s += 3; // inside a folder named after the publisher
        }
        if QUESTIONABLE.contains(&it.as_str()) {
            s -= 3;
        }
        // another installed program whose name contains this one: "AppX Extended" vs "AppX"
        let ours = norm(&self.prog.name);
        if self.others.iter().any(|o| {
            o.name != self.prog.name
                && norm(&o.name).contains(&it)
                && !norm(&o.name).contains(&ours)
        }) {
            s -= 4;
        }
        (s >= 5).then_some(s)
    }

    fn used_by_other(&self, dir: &Path) -> bool {
        let d = dir.to_string_lossy().to_lowercase();
        self.others.iter().any(|o| {
            o.name != self.prog.name
                && !o.location.is_empty()
                && expand_env(o.location.trim_matches('"'))
                    .to_lowercase()
                    .starts_with(&d)
        })
    }

    fn under_location(&self, path: &str) -> bool {
        let Some(loc) = &self.location else {
            return false;
        };
        parse_exe(path)
            .unwrap_or_else(|| PathBuf::from(expand_env(path.trim_matches('"'))))
            .to_string_lossy()
            .to_lowercase()
            .starts_with(&loc.to_string_lossy().to_lowercase())
    }
}

fn scan_dirs(c: &Ctx, out: &mut Vec<Leftover>) {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut roots: Vec<PathBuf> = [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "APPDATA",
        "LOCALAPPDATA",
    ]
    .iter()
    .filter_map(|k| env(k))
    .collect();
    if let Some(l) = env("LOCALAPPDATA") {
        roots.push(l.join("Programs"));
        roots.extend(l.parent().map(|p| p.join("LocalLow")));
    }
    for k in ["APPDATA", "ProgramData"] {
        roots.extend(env(k).map(|p| p.join(r"Microsoft\Windows\Start Menu\Programs")));
    }
    roots.retain(|r| r.is_dir());
    roots.sort();
    roots.dedup();
    for root in &roots {
        walk(c, root, 0, out);
    }
}

fn walk(c: &Ctx, dir: &Path, level: i32, out: &mut Vec<Leftover>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let parent = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    for e in rd.flatten() {
        let p = e.path();
        // junctions and links are never entered or listed
        if !e.file_type().is_ok_and(|t| t.is_dir()) || in_windows_dir(&p) {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let low = name.to_lowercase();
        if SKIP_DIRS.contains(&low.as_str()) {
            continue;
        }
        if let Some(mut s) = c.base_score(&name, &parent, level) {
            let (files, subdirs): (Vec<_>, Vec<_>) = std::fs::read_dir(&p)
                .map(|d| {
                    d.flatten()
                        .partition(|x| x.file_type().is_ok_and(|t| t.is_file()))
                })
                .unwrap_or_default();
            if files.is_empty() && subdirs.is_empty() {
                s += 3;
            }
            if files.iter().any(|f| {
                f.path()
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("exe"))
            }) {
                s -= 3; // still looks like a program
            }
            if c.used_by_other(&p) {
                s -= 8;
            }
            out.push(Leftover {
                item: Item::Dir(p.clone()),
                score: s,
            });
        }
        if level < 2 {
            walk(c, &p, level + 1, out);
        }
    }
}

fn scan_software_keys(c: &Ctx, out: &mut Vec<Leftover>) {
    for h in [Hive::Cu, Hive::Lm] {
        for base in [r"SOFTWARE", r"SOFTWARE\WOW6432Node"] {
            walk_key(c, h, base, 0, out);
        }
    }
}

fn walk_key(c: &Ctx, h: Hive, path: &str, level: i32, out: &mut Vec<Leftover>) {
    for (name, k) in registry::subkeys(h, path) {
        if SKIP_KEYS.contains(&name.to_lowercase().as_str()) {
            continue;
        }
        let full = format!(r"{path}\{name}");
        if let Some(mut s) = c.base_score(&name, path.rsplit('\\').next().unwrap_or(""), level) {
            // a value that names the install folder is a strong hint
            if c.location.is_some()
                && k.enum_values().flatten().any(|(n, _)| {
                    k.get_value::<String, _>(&n)
                        .is_ok_and(|v| c.under_location(&v))
                })
            {
                s += 4;
            }
            out.push(Leftover {
                item: Item::Reg(Finding {
                    hive: h,
                    key: full.clone(),
                    value: None,
                    why: "Left by the program".into(),
                }),
                score: s,
            });
        }
        if level < 2 {
            walk_key(c, h, &full, level + 1, out);
        }
    }
}

/// Items that name the install folder directly: startup entries, services, firewall rules.
fn scan_explicit(c: &Ctx, out: &mut Vec<Leftover>) {
    if c.location.is_none() {
        return;
    }
    let mut push_val = |h: Hive, key: &str, name: String, score: i32| {
        out.push(Leftover {
            item: Item::Reg(Finding {
                hive: h,
                key: key.to_string(),
                value: Some(name),
                why: "Left by the program".into(),
            }),
            score,
        });
    };
    let cv = r"SOFTWARE\Microsoft\Windows\CurrentVersion";
    for (h, key) in [
        (Hive::Cu, format!(r"{cv}\Run")),
        (Hive::Lm, format!(r"{cv}\Run")),
        (
            Hive::Lm,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run".to_string(),
        ),
    ] {
        if let Some(k) = registry::open(h, &key) {
            for (n, _) in k.enum_values().flatten() {
                if k.get_value::<String, _>(&n)
                    .is_ok_and(|v| c.under_location(&v))
                {
                    push_val(h, &key, n, 12);
                }
            }
        }
    }
    let fw =
        r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";
    if let Some(k) = registry::open(Hive::Lm, fw) {
        for (n, _) in k.enum_values().flatten() {
            let rule = k.get_value::<String, _>(&n).unwrap_or_default();
            if rule
                .split('|')
                .find_map(|f| f.strip_prefix("App="))
                .is_some_and(|a| c.under_location(a))
            {
                push_val(Hive::Lm, fw, n, 12);
            }
        }
    }
    for h in [Hive::Cu, Hive::Lm] {
        let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
        if let Some(k) = registry::open(h, key) {
            for (n, _) in k.enum_values().flatten() {
                if c.under_location(&n) {
                    push_val(h, key, n, 10);
                }
            }
        }
    }
    for (name, k) in registry::subkeys(Hive::Lm, r"SYSTEM\CurrentControlSet\Services") {
        if k.get_value::<String, _>("ImagePath")
            .is_ok_and(|i| c.under_location(&i))
        {
            out.push(Leftover {
                item: Item::Service(name),
                score: 12,
            });
        }
    }
}

/// Everything the program seems to have left behind, best matches first.
pub fn find(p: &Program, others: &[Program]) -> Vec<Leftover> {
    let loc = PathBuf::from(expand_env(p.location.trim().trim_matches('"')));
    let base_dirs: Vec<PathBuf> = [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "APPDATA",
        "LOCALAPPDATA",
        "USERPROFILE",
        "SystemDrive",
    ]
    .iter()
    .filter_map(|k| std::env::var_os(k).map(PathBuf::from))
    .collect();
    // too shallow or shared: never treated as "the install folder"
    let safe_loc = loc.is_absolute()
        && loc.components().count() >= 3
        && loc.exists()
        && !base_dirs.contains(&loc)
        && !in_windows_dir(&loc);
    let c = Ctx {
        prog: p,
        others,
        forms: name_forms(p),
        publisher: norm(&p.publisher),
        location: safe_loc.then(|| loc.clone()),
    };
    let mut out = vec![];
    if safe_loc && !c.used_by_other(&loc) {
        out.push(Leftover {
            item: Item::Dir(loc),
            score: 20,
        });
    }
    if let Some(k) = p.uninstall_key().filter(registry::exists) {
        out.push(Leftover {
            item: Item::Reg(k),
            score: 20,
        });
    }
    scan_explicit(&c, &mut out);
    scan_dirs(&c, &mut out);
    scan_software_keys(&c, &mut out);
    finish(out)
}

/// Sorts best first, drops duplicates and anything inside an item that is already listed.
fn finish(mut v: Vec<Leftover>) -> Vec<Leftover> {
    v.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.show().cmp(&b.show())));
    let mut kept: Vec<Leftover> = vec![];
    for l in v {
        let inside = kept.iter().any(|k| match (&k.item, &l.item) {
            (Item::Dir(a), Item::Dir(b)) => b.starts_with(a),
            (Item::Reg(a), Item::Reg(b)) => {
                a.hive == b.hive
                    && a.value.is_none()
                    && b.key
                        .to_lowercase()
                        .starts_with(&format!("{}\\", a.key.to_lowercase()))
                    || (a.hive == b.hive
                        && a.key.eq_ignore_ascii_case(&b.key)
                        && a.value == b.value)
            }
            (Item::Service(a), Item::Service(b)) => a == b,
            _ => false,
        });
        if !inside {
            kept.push(l);
        }
    }
    kept
}

pub struct Removed {
    pub folders_ok: usize,
    pub folders_bad: usize,
    pub reg: registry::Applied,
}

/// Deletes the chosen leftovers. Registry keys are backed up first.
pub fn remove(items: &[Leftover]) -> Removed {
    let regs: Vec<Finding> = items
        .iter()
        .filter_map(|l| {
            if let Item::Reg(f) = &l.item {
                Some(f.clone())
            } else {
                None
            }
        })
        .collect();
    let reg = registry::apply(&regs);
    let (mut ok, mut bad, mut services) = (0, 0, 0);
    for l in items {
        match &l.item {
            Item::Dir(d) => {
                // recoverable on purpose: app folders can hold settings or saved games
                // never a drive, Windows or a personal folder, whatever the scan said
                if crate::deleter::protected_reason(d).is_some() || crate::util::in_windows_dir(d) {
                    bad += 1;
                    continue;
                }
                if crate::util::recycle(d).is_ok() {
                    ok += 1
                } else {
                    bad += 1
                }
            }
            Item::Service(s) => {
                // a deleted service cannot be recreated by hand: keep a .reg copy of its key first,
                // and leave the service alone if the name looks odd or the copy fails
                let key = format!(r"SYSTEM\CurrentControlSet\Services\{s}");
                let f = Finding {
                    hive: Hive::Lm,
                    key,
                    value: None,
                    why: "Service".into(),
                };
                let plain = !s.is_empty()
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '));
                if plain && registry::export(&f, &reg.dir, 1000 + services) {
                    services += 1;
                    let _ = quiet(Command::new("sc").args(["delete", s])).status();
                } else {
                    bad += 1;
                }
            }
            Item::Reg(_) => {}
        }
    }
    Removed {
        folders_ok: ok,
        folders_bad: bad,
        reg,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Neither service is touched: one name is odd, the other does not exist so no backup can be made.
    #[test]
    fn a_service_is_only_deleted_after_its_backup() {
        let svc = |n: &str| Leftover {
            item: Item::Service(n.into()),
            score: 12,
        };
        let r = remove(&[svc("bad & name\\x"), svc("swish_no_such_service_xyz")]);
        assert_eq!(r.folders_bad, 2);
        assert_eq!(r.folders_ok, 0);
        let _ = std::fs::remove_dir_all(&r.reg.dir);
    }

    fn prog(name: &str, publisher: &str, location: &str) -> Program {
        Program::for_test(name, publisher, location)
    }

    #[test]
    fn distance_and_matching() {
        assert_eq!(levenshtein("kitten", "sitting", 10), 3);
        let c = |n: &str| {
            classify(
                &name_forms(&prog("Foo Editor 2.1.0 (x64)", "Foo Inc", "")),
                n,
            )
        };
        assert!(matches!(c("Foo Editor"), Some(Class::Perfect)));
        assert!(matches!(c("foo_editor"), Some(Class::Perfect)));
        assert!(c("Notepad").is_none());
        assert!(c("Foo").is_none()); // too short to trust
    }

    #[test]
    fn scoring_prefers_exact_shallow_matches_and_penalises_company_folders() {
        let p = prog("Foo Editor", "Foo Editor Software", "");
        let others = vec![prog("Foo Editor Pro", "Foo", "")];
        let c = Ctx {
            prog: &p,
            others: &others,
            forms: name_forms(&p),
            publisher: norm(&p.publisher),
            location: None,
        };
        let exact = c.base_score("Foo Editor", "AppData", 0).unwrap();
        assert!(exact >= 5);
        // the other installed program "Foo Editor Pro" also matches this name, so it must lose points
        assert!(exact < 9);
        assert!(c.base_score("Totally Different", "AppData", 0).is_none());
    }

    #[test]
    fn nested_items_are_dropped() {
        let v = finish(vec![
            Leftover {
                item: Item::Dir(PathBuf::from(r"C:\a\b\c")),
                score: 8,
            },
            Leftover {
                item: Item::Dir(PathBuf::from(r"C:\a\b")),
                score: 20,
            },
        ]);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].score, 20);
    }

    #[test]
    fn levels() {
        let l = |s| {
            Leftover {
                item: Item::Service("x".into()),
                score: s,
            }
            .level()
        };
        assert_eq!(
            (l(20), l(9), l(7), l(5)),
            (
                Level::VeryGood,
                Level::Good,
                Level::Questionable,
                Level::Bad
            )
        );
    }
}
