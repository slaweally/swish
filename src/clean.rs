use crate::registry::{self, Finding};
use crate::rules::{self, Act, Cleaner, Filter, Search};
use crate::special::Special;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

// shortcut: process-wide counters, because one scan runs at a time; a second scan at the same time would blur them.
static TOO_NEW_N: AtomicUsize = AtomicUsize::new(0);
static TOO_NEW_BYTES: AtomicU64 = AtomicU64::new(0);

/// path -> (is_dir, size)
type Entries = BTreeMap<PathBuf, (bool, u64)>;

/// One selectable line in the result list, e.g. "Google Chrome: Cache".
pub struct Group {
    pub id: String,
    pub items: usize,
    pub size: u64,
    /// Up to four folders this line cleans, to show the user where.
    pub places: Vec<String>,
}

/// What a scan found. Nothing is changed until `apply`.
#[derive(Default)]
pub struct Plan {
    pub groups: Vec<Group>,
    /// Cleaners not scanned because their program is open.
    /// (cleaner id, program name): not scanned because the program is open.
    pub skipped: Vec<(String, String)>,
    pub unsupported: usize,
    pub unknown: Vec<String>,
    /// Files left alone because they changed in the last hours (count, bytes).
    pub too_new: (usize, u64),
    /// The Recycle Bin has files but its option is not ticked (items, bytes).
    pub recycle_unticked: Option<(i64, i64)>,
    files: Vec<(PathBuf, bool, u64)>,
    regs: Vec<Finding>,
    recycle: bool,
    clipboard: bool,
    execs: Vec<(String, String)>,
    /// Commands that must run before any file is deleted (taking ownership, stopping a service).
    execs_before: Vec<(String, String)>,
    tasks: Vec<(Special, PathBuf)>,
}

#[derive(Default)]
pub struct Report {
    pub freed: u64,
    pub failed: usize,
    pub reg_ok: usize,
    pub reg_bad: usize,
    pub backup: Option<PathBuf>,
    pub recycle: Option<bool>,
    pub rows: usize,
    /// Databases that were rewritten and how many bytes that saved.
    pub db_count: usize,
    pub db_saved: u64,
    /// The action log of this run.
    pub log: Option<PathBuf>,
}

impl Plan {
    pub fn file_count(&self) -> usize {
        self.files.len()
    }
    pub fn total_size(&self) -> u64 {
        self.groups.iter().map(|g| g.size).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
            && self.regs.is_empty()
            && self.tasks.is_empty()
            && !self.recycle
            && !self.clipboard
            && self.execs.is_empty()
            && self.execs_before.is_empty()
    }
}

/// Ids ("cleaner.option") cleaned by default, or all of them.
pub fn selection(cleaners: &[Cleaner], all: bool) -> HashSet<String> {
    cleaners
        .iter()
        .flat_map(|c| {
            c.options
                .iter()
                .filter(|o| all || o.default)
                .map(|o| format!("{}.{}", c.id, o.id))
        })
        .collect()
}

pub(crate) fn running_exes() -> HashSet<String> {
    let Ok(o) = crate::util::quiet(Command::new("tasklist").args(["/FO", "CSV", "/NH"])).output()
    else {
        return HashSet::new();
    };
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| {
            l.trim_start_matches('"')
                .split('"')
                .next()
                .map(str::to_lowercase)
        })
        .collect()
}

fn passes(f: &Filter, p: &Path, is_dir: bool) -> bool {
    let name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let full = p.to_string_lossy();
    f.name.as_ref().is_none_or(|r| r.is_match(&name))
        && f.not_name.as_ref().is_none_or(|r| !r.is_match(&name))
        && f.path.as_ref().is_none_or(|r| r.is_match(&full))
        && f.not_path.as_ref().is_none_or(|r| !r.is_match(&full))
        && match f.kind {
            Some('f') => !is_dir,
            Some('d') => is_dir,
            _ => true,
        }
}

fn add(out: &mut Entries, f: &Filter, p: &Path) {
    // never touch a drive root or a top-level folder such as C:\Windows
    if p.components().count() < 3 {
        return;
    }
    let Ok(m) = fs::symlink_metadata(p) else {
        return;
    };
    let is_dir = m.file_type().is_dir();
    if !passes(f, p, is_dir) {
        return;
    }
    if let Some(age) = f.min_age {
        let old = m
            .modified()
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|e| e >= age);
        if !is_dir && !old {
            // too new or age unknown: it may belong to a running program. Counted so the user is told.
            TOO_NEW_N.fetch_add(1, Ordering::Relaxed);
            TOO_NEW_BYTES.fetch_add(m.len(), Ordering::Relaxed);
            return;
        }
    }
    out.insert(p.to_path_buf(), (is_dir, if is_dir { 0 } else { m.len() }));
}

/// Every file (and with `dirs`, folder) below `top`. Links and junctions are listed, never entered.
fn walk(top: &Path, dirs: bool, f: &Filter, out: &mut Entries) {
    let Ok(rd) = fs::read_dir(top) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            walk(&p, dirs, f, out);
            if dirs {
                add(out, f, &p);
            }
        } else {
            add(out, f, &p);
        }
    }
}

fn collect(search: Search, paths: &[String], f: &Filter, out: &mut Entries) {
    for base in paths.iter().flat_map(|p| rules::glob_paths(p)) {
        match search {
            Search::File | Search::Glob => add(out, f, &base),
            Search::WalkFiles => walk(&base, false, f, out),
            Search::WalkAll => walk(&base, true, f, out),
            Search::WalkTop => {
                walk(&base, true, f, out);
                add(out, f, &base);
            }
        }
    }
}

/// Empty folders only: a folder that still has files means something was in use.
#[allow(clippy::permissions_set_readonly_false)] // Windows-only crate: this just clears the read-only attribute
fn delete_entry(p: &Path, is_dir: bool) -> std::io::Result<()> {
    if is_dir {
        return fs::remove_dir(p);
    }
    fs::remove_file(p).or_else(|e| {
        if fs::remove_dir(p).is_ok() {
            return Ok(()); // a folder link or junction: removes the link, not the target
        }
        // read-only files are common in temp folders
        let mut perm = fs::symlink_metadata(p)?.permissions();
        perm.set_readonly(false);
        fs::set_permissions(p, perm)?;
        fs::remove_file(p).map_err(|_| e)
    })
}

fn recycle_bin() -> (i64, i64) {
    use windows_sys::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};
    let mut i = SHQUERYRBINFO {
        cbSize: size_of::<SHQUERYRBINFO>() as u32,
        i64Size: 0,
        i64NumItems: 0,
    };
    // SAFETY: valid struct with cbSize set; a null root path means all drives
    let hr = unsafe { SHQueryRecycleBinW(std::ptr::null(), &mut i) };
    if hr >= 0 {
        (i.i64NumItems, i.i64Size)
    } else {
        (0, 0)
    }
}

fn empty_recycle_bin() -> bool {
    use windows_sys::Win32::UI::Shell::{
        SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW,
    };
    // SAFETY: null window and root path are allowed; flags are plain constants
    unsafe {
        SHEmptyRecycleBinW(
            std::ptr::null_mut(),
            std::ptr::null(),
            SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
        ) >= 0
    }
}

/// Looks for what the selected options would clean. Changes nothing.
pub fn scan(cleaners: &[Cleaner], selected: &HashSet<String>, progress: &dyn Fn(&str)) -> Plan {
    TOO_NEW_N.store(0, Ordering::Relaxed);
    TOO_NEW_BYTES.store(0, Ordering::Relaxed);
    let running = running_exes();
    let mut plan = Plan::default();
    let mut seen = Entries::new();
    let mut task_keys = HashSet::new();
    let known: HashSet<String> = cleaners
        .iter()
        .flat_map(|c| c.options.iter().map(|o| format!("{}.{}", c.id, o.id)))
        .collect();
    plan.unknown = selected
        .iter()
        .filter(|s| !known.contains(*s))
        .cloned()
        .collect();

    for c in cleaners {
        if !c
            .options
            .iter()
            .any(|o| selected.contains(&format!("{}.{}", c.id, o.id)))
        {
            continue;
        }
        if let Some(exe) = c.exes.iter().find(|e| running.contains(*e)) {
            plan.skipped.push((c.id.clone(), exe.clone()));
            continue;
        }
        for opt in &c.options {
            let id = format!("{}.{}", c.id, opt.id);
            if !selected.contains(&id) {
                continue;
            }
            progress(&format!("{}: {}", c.label, opt.label));
            let mut found = Entries::new();
            let (mut extra_items, mut extra_size) = (0usize, 0u64);
            let mut execs: Vec<(bool, String, String)> = vec![];
            let has_delete = opt.acts.iter().any(|a| matches!(a, Act::Delete { .. }));
            for a in &opt.acts {
                match a {
                    Act::Delete {
                        search,
                        paths,
                        filter,
                    } => collect(*search, paths, filter, &mut found),
                    Act::Special {
                        kind,
                        search,
                        paths,
                        filter,
                    } => {
                        let mut files = Entries::new();
                        collect(*search, paths, filter, &mut files);
                        for (p, (is_dir, _)) in files {
                            if is_dir || !task_keys.insert(format!("{kind:?}|{}", p.display())) {
                                continue;
                            }
                            if let Ok(n) = kind.preview(&p) {
                                extra_items += n;
                                plan.tasks.push((kind.clone(), p));
                            }
                        }
                    }
                    Act::Reg(f) if registry::exists(f) => {
                        plan.regs.push(f.clone());
                        extra_items += 1;
                    }
                    Act::Reg(_) | Act::Noop => {}
                    Act::Recycle => {
                        let (n, s) = recycle_bin();
                        if n > 0 {
                            plan.recycle = true;
                            extra_items += n as usize;
                            extra_size += s as u64;
                        }
                    }
                    Act::Clipboard => {
                        // SAFETY: plain query with no arguments
                        if unsafe {
                            windows_sys::Win32::System::DataExchange::CountClipboardFormats()
                        } > 0
                        {
                            plan.clipboard = true;
                            extra_items += 1;
                        }
                    }
                    Act::Exec {
                        program,
                        args,
                        before,
                    } => execs.push((*before, program.clone(), args.clone())),
                    Act::Unsupported => plan.unsupported += 1,
                }
            }
            // commands that support a delete (taking ownership, stopping a service) only run if something was found
            if !has_delete || !found.is_empty() {
                for (before, program, args) in execs {
                    let list = if before {
                        &mut plan.execs_before
                    } else {
                        &mut plan.execs
                    };
                    if !list.iter().any(|(p, a)| *p == program && *a == args) {
                        list.push((program, args));
                    }
                    if !has_delete {
                        extra_items += 1;
                    }
                }
            }
            // an item matched by two options is counted once
            found.retain(|p, _| !seen.contains_key(p));
            let size = found.values().map(|v| v.1).sum::<u64>() + extra_size;
            let items = found.len() + extra_items;
            seen.extend(found);
            if items > 0 {
                let places = places_of(&opt.acts);
                plan.groups.push(Group {
                    id,
                    items,
                    size,
                    places,
                });
            }
        }
    }
    // files first, then folders deepest first so each folder is empty when its turn comes
    plan.files = seen.into_iter().map(|(p, (d, s))| (p, d, s)).collect();
    plan.files
        .sort_by_key(|(p, d, _)| (*d, std::cmp::Reverse(p.as_os_str().len())));
    plan.too_new = (
        TOO_NEW_N.load(Ordering::Relaxed),
        TOO_NEW_BYTES.load(Ordering::Relaxed),
    );
    if !plan.recycle && !selected.contains("system.recycle_bin") {
        let (n, s) = recycle_bin();
        if n > 0 {
            plan.recycle_unticked = Some((n, s));
        }
    }
    plan
}

/// The folders a delete option works in (at most four), for the result list.
fn places_of(acts: &[Act]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for a in acts {
        let Act::Delete { paths, .. } = a else {
            continue;
        };
        for p in paths.iter().flat_map(|p| rules::glob_paths(p)).take(40) {
            let dir = if p.is_dir() {
                p
            } else {
                p.parent().map(Path::to_path_buf).unwrap_or(p)
            };
            let s = dir.display().to_string();
            if !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out.truncate(4);
    out
}

/// True only when the path is really gone. "Access denied" also fails the lookup but means it is still there.
fn is_gone(p: &std::path::Path) -> bool {
    matches!(std::fs::symlink_metadata(p), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// Cleans everything in the plan. Registry keys are backed up first.
/// Splits on spaces but keeps "quoted text" together.
fn split_args(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted) = (vec![], String::new(), false);
    for c in s.chars() {
        match c {
            '"' => quoted = !quoted,
            ' ' if !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Runs one rule command. "swish-own" is our own permission step (see deleter::take_ownership):
/// it refuses protected paths, and removes links before any permission is changed.
fn run_exec(program: &str, args: &str) {
    let args = split_args(&crate::util::expand_env(args));
    if program == "swish-own" {
        if let Some(p) = args.first().map(std::path::Path::new)
            && crate::deleter::protected_reason(p).is_none()
        {
            crate::deleter::take_ownership(p);
        }
        return;
    }
    let _ = crate::util::quiet(Command::new(program).args(args)).status();
}

/// Where the action logs go: %LOCALAPPDATA%\swish\logs.
pub fn log_dir() -> PathBuf {
    // tests must not write into (or prune) the real logs
    #[cfg(test)]
    return std::env::temp_dir().join("swish_test_logs");
    #[cfg(not(test))]
    crate::settings::data_dir().join("logs")
}

/// Local time as ("20261223-141502", "2026-12-23 14:15:02").
fn local_time() -> (String, String) {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: GetLocalTime fills the struct we pass
    let t = unsafe {
        let mut t: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    (
        format!(
            "{:04}{:02}{:02}-{:02}{:02}{:02}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        ),
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        ),
    )
}

/// Writes the action log of one cleaning run and keeps only the newest 30. A failure to write the log
/// never stops or undoes the cleaning.
fn write_log(dir: &Path, header: &str, lines: &[String], footer: &str) -> Option<PathBuf> {
    fs::create_dir_all(dir).ok()?;
    let (stamp, _) = local_time();
    let path = dir.join(format!("clean-{stamp}.log"));
    let mut text = String::with_capacity(lines.len() * 80 + 512);
    text.push_str(header);
    text.push('\n');
    for l in lines {
        text.push_str(l);
        text.push('\n');
    }
    text.push_str(footer);
    text.push('\n');
    fs::write(&path, text).ok()?;
    let mut old: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("clean-"))
        })
        .collect();
    old.sort();
    let extra = old.len().saturating_sub(30);
    for p in old.into_iter().take(extra) {
        let _ = fs::remove_file(p);
    }
    Some(path)
}

pub fn apply(plan: &Plan, progress: &dyn Fn(&str)) -> Report {
    let mut r = Report::default();
    let mut log: Vec<String> = vec![];
    let mut failed_items: Vec<(&std::path::PathBuf, u64)> = vec![];
    for (i, (kind, p)) in plan.tasks.iter().enumerate() {
        progress(&format!(
            "Cleaning databases and settings ({}/{})",
            i + 1,
            plan.tasks.len()
        ));
        let before = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        match kind.apply(p) {
            Ok(n) => {
                r.rows += n;
                // measured from the file system, not estimated
                let after = fs::metadata(p).map(|m| m.len()).unwrap_or(before);
                r.db_count += 1;
                r.db_saved += before.saturating_sub(after);
            }
            Err(_) => r.failed += 1, // in use or damaged: left as it was
        }
    }
    for (program, args) in &plan.execs_before {
        progress(&format!("Preparing: {program}"));
        run_exec(program, args);
    }
    for (i, (p, is_dir, size)) in plan.files.iter().enumerate() {
        if i % 200 == 0 {
            progress(&format!("Deleting files ({}/{})", i + 1, plan.files.len()));
        }
        match delete_entry(p, *is_dir) {
            Ok(()) => {
                r.freed += size;
                log.push(format!("deleted\t{}", p.display()));
            }
            Err(e) => {
                failed_items.push((p, *size)); // in use or access denied
                log.push(format!("skipped ({e})\t{}", p.display()));
            }
        }
    }
    r.failed += failed_items.len();
    if !plan.regs.is_empty() {
        progress("Cleaning the registry");
        let a = registry::apply(&plan.regs);
        (r.reg_ok, r.reg_bad, r.backup) = (a.ok, a.bad, Some(a.dir));
    }
    for (program, args) in &plan.execs {
        progress(&format!("Running {program}"));
        run_exec(program, args);
    }
    // a command (e.g. rmdir for Windows.old) may have finished what the file step could not
    for (p, size) in failed_items {
        if is_gone(p) {
            r.failed -= 1;
            r.freed += size;
        }
    }
    if plan.clipboard {
        use windows_sys::Win32::System::DataExchange::{
            CloseClipboard, EmptyClipboard, OpenClipboard,
        };
        // SAFETY: the clipboard is closed again right after it is emptied
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                EmptyClipboard();
                CloseClipboard();
            }
        }
    }
    if plan.recycle {
        progress("Emptying the Recycle Bin");
        r.recycle = Some(empty_recycle_bin());
    }
    if plan.groups.iter().any(|g| g.id == "system.thumbnails") {
        use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
        // tells Explorer to redraw its icons and thumbnails now (it is not restarted)
        // SAFETY: this notification takes no item arguments
        unsafe {
            SHChangeNotify(
                SHCNE_ASSOCCHANGED as i32,
                SHCNF_IDLIST,
                std::ptr::null(),
                std::ptr::null(),
            )
        };
    }
    let header = format!(
        "Swish {} cleaning log, started {}\nOnly the paths listed here were touched. Deleted files are not kept.",
        env!("CARGO_PKG_VERSION"),
        local_time().1
    );
    let footer = format!(
        "Freed {} bytes, {} item(s) skipped, registry {} fixed and {} failed, recycle bin emptied: {:?}, database rows changed: {}",
        r.freed, r.failed, r.reg_ok, r.reg_bad, r.recycle, r.rows
    );
    r.log = write_log(&log_dir(), &header, &log, &footer);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_quoted_arguments() {
        assert_eq!(
            split_args(r#"-NoProfile -Command "a b | c" /x"#),
            ["-NoProfile", "-Command", "a b | c", "/x"]
        );
        assert!(split_args("   ").is_empty());
    }
}

#[cfg(test)]
mod windows_old_tests {
    use super::*;

    /// The Windows.old rule, pointed at a scratch "system drive": it must be found and removed
    /// completely, including a read-only file, and a neighbouring folder must survive.
    #[test]
    fn windows_old_is_removed_and_neighbours_survive() {
        let sb = std::env::temp_dir().join("swish_sysdrive_test");
        let _ = fs::remove_dir_all(&sb);
        fs::create_dir_all(sb.join(r"Windows.old\Windows\System32")).unwrap();
        fs::create_dir_all(sb.join(r"Windows.old\Users\x")).unwrap();
        fs::create_dir_all(sb.join("keepme")).unwrap();
        fs::write(sb.join(r"Windows.old\Windows\System32\a.dll"), "a").unwrap();
        let ro = sb.join(r"Windows.old\Users\x\b.txt");
        fs::write(&ro, "b").unwrap();
        let mut perm = fs::metadata(&ro).unwrap().permissions();
        perm.set_readonly(true);
        fs::set_permissions(&ro, perm).unwrap();
        fs::write(sb.join(r"keepme\precious.txt"), "keep").unwrap();
        // a junction inside Windows.old pointing at a neighbour: it must be removed as a link,
        // and what it points to must be left alone
        let out = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(sb.join(r"Windows.old\link"))
            .arg(sb.join("keepme"))
            .output()
            .unwrap();
        assert!(out.status.success(), "mklink failed");
        // SAFETY: this test is the only one that touches SystemDrive
        unsafe { std::env::set_var("SystemDrive", &sb) };
        let cleaners = rules::load();
        let sel: HashSet<String> = ["system.windows_old".to_string()].into();
        let plan = scan(&cleaners, &sel, &|_| {});
        assert!(
            plan.files.iter().any(|(p, _, _)| p.ends_with("a.dll")),
            "a.dll found: {:?}",
            plan.files
        );
        assert!(!plan.execs_before.is_empty(), "takeown must be queued");
        let r = apply(&plan, &|_| {});
        assert_eq!(r.failed, 0);
        assert!(
            !sb.join("Windows.old").exists(),
            "Windows.old fully removed"
        );
        assert!(
            sb.join(r"keepme\precious.txt").exists(),
            "neighbour untouched"
        );
        let _ = fs::remove_dir_all(&sb);
    }

    #[test]
    fn only_a_missing_path_counts_as_gone() {
        let dir = std::env::temp_dir().join("swish_gone_test");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!is_gone(&dir));
        assert!(is_gone(&dir.join("nothing-here")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
impl Plan {
    /// The paths a scan found, for tests in other modules.
    pub fn files_for_test(&self) -> Vec<String> {
        self.files
            .iter()
            .map(|(p, _, _)| p.display().to_string())
            .collect()
    }
}
