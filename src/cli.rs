use crate::util::{confirm, fmt_size};
use crate::{clean, registry, rules, startup, uninstall};

const USAGE: &str = "swish - free Windows cleaner, registry cleaner and uninstaller

  (no arguments)          open the window
  scan                    find junk: Windows, browsers, Recycle Bin, app caches and logs (preview)
  registry                find orphan registry entries (preview)
  list [filter]           list installed programs
  uninstall <name>        uninstall a program and find its leftovers (preview)
  startup                 list programs that start with Windows
  delete <path>           force-delete a file or folder that Windows will not delete (--kill closes programs that hold it)
  context-menu add|remove add or remove the Swish Deleter right-click entry in Explorer

  --apply                 really delete / uninstall (default is preview only)
  --yes                   do not ask for confirmation
  --all                   scan: also include history, cookies, passwords and other personal data
  --only=a.b,c.d          scan: only these options (ids are shown in the scan output)";

pub fn run(args: Vec<String>) {
    crate::i18n::set(&crate::settings::load().language);
    let flag = |f: &str| args.iter().any(|a| a == f);
    let (apply, yes) = (flag("--apply"), flag("--yes"));
    let only: Vec<String> = args
        .iter()
        .find_map(|a| a.strip_prefix("--only="))
        .map(|s| s.split(',').map(str::to_string).collect())
        .unwrap_or_default();
    let pos: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    match pos.first().map(|s| s.as_str()) {
        Some("scan") => scan(apply, yes, flag("--all"), only),
        Some("registry") => registry::run(apply, yes),
        Some("list") => uninstall::list_cmd(pos.get(1).copied()),
        Some("uninstall") => uninstall::run(pos.get(1).copied(), apply, yes, flag("--silent")),
        Some("delete") => delete(pos.get(1).copied(), yes, flag("--kill")),
        Some("context-menu") => context_menu(pos.get(1).map(|s| s.as_str())),
        Some("startup") => startup::list().iter().for_each(|e| {
            println!(
                "{:<9} {:<32} {}",
                if e.enabled { "enabled" } else { "disabled" },
                e.name,
                e.command
            )
        }),
        _ if flag("--version") => println!("swish {}", env!("CARGO_PKG_VERSION")),
        _ => println!("{USAGE}"),
    }
}

fn scan(apply: bool, yes: bool, all: bool, only: Vec<String>) {
    let mut cleaners = rules::load();
    cleaners.extend(crate::discover::discovered());
    cleaners.extend(rules::custom_cleaner(
        &crate::settings::load().custom_folders,
    ));
    let sel = if only.is_empty() {
        clean::selection(&cleaners, all)
    } else {
        only.into_iter().collect()
    };
    let plan = clean::scan(&cleaners, &sel, &|_| {});
    plan.skipped
        .iter()
        .for_each(|(id, exe)| println!("skipped: {id} is open ({exe}). Close it to clean it."));
    plan.unknown
        .iter()
        .for_each(|u| println!("unknown option: {u}"));
    for g in &plan.groups {
        println!("{:<44} {:>7} items {:>10}", g.id, g.items, fmt_size(g.size));
    }
    println!("\nTotal: {}", fmt_size(plan.total_size()));
    if plan.too_new.0 > 0 {
        println!(
            "{} file(s) ({}) changed in the last 24 hours and were left alone.",
            plan.too_new.0,
            fmt_size(plan.too_new.1)
        );
    }
    if let Some((n, s)) = plan.recycle_unticked {
        println!(
            "The Recycle Bin holds {n} item(s) ({}) and was not emptied (not ticked).",
            fmt_size(s.max(0) as u64)
        );
    }
    if plan.unsupported > 0 {
        println!(
            "{} rule(s) use features that are not supported yet and were skipped.",
            plan.unsupported
        );
    }
    if !apply {
        println!(
            "Preview only. Add --apply to delete. Add --all to include history, cookies and other personal data."
        );
        return;
    }
    if plan.is_empty() || (!yes && !confirm("Delete all of the above?")) {
        return;
    }
    let r = clean::apply(&plan, &|_| {});
    println!(
        "Freed {}. {} item(s) skipped (in use or access denied).",
        fmt_size(r.freed),
        r.failed
    );
    if r.rows > 0 {
        println!("Removed {} database/settings entries.", r.rows);
    }
    if let Some(dir) = r.backup {
        println!(
            "Registry: {} deleted, {} skipped. Backups: {}",
            r.reg_ok,
            r.reg_bad,
            dir.display()
        );
    }
    if let Some(ok) = r.recycle {
        println!(
            "Recycle Bin: {}",
            if ok {
                "emptied"
            } else {
                "could not be emptied"
            }
        );
    }
}

fn delete(path: Option<&String>, yes: bool, kill: bool) {
    use crate::deleter::{self, Outcome};
    let Some(path) = path else {
        return println!("usage: swish delete <path> [--yes] [--kill]");
    };
    let path = std::path::Path::new(path);
    if let Some(why) = deleter::protected_reason(path) {
        return println!("refused: {}", crate::i18n::t(why));
    }
    for l in deleter::lockers(path) {
        println!(
            "held by: {} (PID {}){}",
            l.name,
            l.pid,
            if l.protected {
                " - cannot be closed"
            } else {
                ""
            }
        );
    }
    if !yes && !confirm(&format!("Permanently delete {}?", path.display())) {
        return;
    }
    match deleter::delete(path, kill, &|s| println!("{}", crate::i18n::t(s))) {
        Outcome::Deleted => println!("Deleted."),
        Outcome::Scheduled => println!("Windows will delete it at the next restart."),
        Outcome::Failed(k) => println!("Failed: {}", crate::i18n::t_or(&k, &k)),
    }
}

fn context_menu(what: Option<&str>) {
    let r = match what {
        Some("add") => crate::shell::install(&crate::i18n::t("menu.deleter")),
        Some("remove") => crate::shell::remove(),
        _ => return println!("usage: swish context-menu add|remove"),
    };
    println!(
        "{}",
        r.map(|_| "done".to_string())
            .unwrap_or_else(|e| e.to_string())
    );
}
