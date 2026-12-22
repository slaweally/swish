//! Lifetime totals for the dashboard, kept in `%LOCALAPPDATA%\swish\stats.json`.
//! Only counters, nothing about which files or programs were touched. Never sent anywhere.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Stats {
    /// Unix time of the first start.
    pub since: u64,
    pub freed_bytes: u64,
    pub files_removed: u64,
    pub registry_fixed: u64,
    pub programs_removed: u64,
    pub leftovers_removed: u64,
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn file() -> PathBuf {
    crate::settings::data_dir().join("stats.json")
}

fn read(path: &Path) -> Stats {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

/// Applies `change`, saves, and returns the new totals. A write that fails loses only the counters.
fn update(path: &Path, change: impl FnOnce(&mut Stats)) -> Stats {
    let mut s = read(path);
    if s.since == 0 {
        s.since = now();
    }
    change(&mut s);
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(text) = serde_json::to_string_pretty(&s) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
    s
}

/// The totals so far. The first call also records the day Swish was first used.
pub fn load() -> Stats {
    update(&file(), |_| {})
}

pub fn record(change: impl FnOnce(&mut Stats)) -> Stats {
    update(&file(), change)
}

/// Whole days since the first start.
pub fn days_since(since: u64) -> u64 {
    now().saturating_sub(since) / 86_400
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_add_up_and_survive_a_restart() {
        let p = std::env::temp_dir()
            .join("swish_stats_test")
            .join("stats.json");
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
        let a = update(&p, |s| s.freed_bytes += 100);
        assert!(a.since > 0);
        let b = update(&p, |s| {
            s.freed_bytes += 50;
            s.registry_fixed += 3;
        });
        assert_eq!(
            (b.freed_bytes, b.registry_fixed, b.since),
            (150, 3, a.since),
            "the first-start day never changes"
        );
        assert_eq!(read(&p), b);
        std::fs::write(&p, "{ broken").unwrap();
        assert_eq!(
            read(&p),
            Stats::default(),
            "a damaged file starts again from zero instead of crashing"
        );
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn days_are_counted_from_the_first_start() {
        assert_eq!(days_since(now()), 0);
        assert_eq!(days_since(now() - 3 * 86_400 - 5), 3);
        assert_eq!(days_since(now() + 1000), 0);
    }
}
