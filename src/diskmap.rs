//! "What fills my disk?": the biggest folders and files below a folder or drive. It only reads sizes.
//! Links and junctions are listed as links and never entered, so nothing is counted twice and loops
//! cannot happen. Deleting is not done here: the page only offers "show in Explorer" and "Recycle Bin".
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const TOP: usize = 60;
/// Folders deeper than this below the start are summed into their parent and not listed on their own.
const LIST_DEPTH: usize = 4;

#[derive(Clone)]
pub struct Item {
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Default)]
pub struct Result {
    pub total: u64,
    pub folders: Vec<Item>,
    pub files: Vec<Item>,
}

#[derive(Default)]
struct Local {
    folders: Vec<(u64, PathBuf)>,
    files: BinaryHeap<Reverse<(u64, PathBuf)>>,
}

impl Local {
    fn file(&mut self, size: u64, p: PathBuf) {
        if size < (1 << 20) {
            return; // small files are never "what fills the disk"
        }
        self.files.push(Reverse((size, p)));
        if self.files.len() > TOP {
            self.files.pop();
        }
    }
}

fn walk(dir: &Path, depth: usize, out: &mut Local, seen: &AtomicU64, stop: &AtomicBool) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut sum = 0;
    for e in rd.flatten() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Ok(t) = e.file_type() else { continue };
        if t.is_symlink() {
            continue; // junctions and links: not entered, not counted
        }
        let p = e.path();
        if t.is_dir() {
            sum += walk(&p, depth + 1, out, seen, stop);
        } else if let Ok(m) = e.metadata() {
            seen.fetch_add(1, Ordering::Relaxed);
            sum += m.len();
            out.file(m.len(), p);
        }
    }
    if depth <= LIST_DEPTH && sum > 0 {
        out.folders.push((sum, dir.to_path_buf()));
    }
    sum
}

/// Scans `root` on a few threads. `seen` counts files so far (for a progress display); `stop` cancels.
pub fn scan(root: &Path, seen: &AtomicU64, stop: &AtomicBool) -> Result {
    let kids: Vec<PathBuf> = std::fs::read_dir(root)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    let queue = Mutex::new(kids);
    let merged = Mutex::new((0u64, Local::default()));
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                let mut local = Local::default();
                let mut sum = 0;
                while let Some(p) = queue.lock().ok().and_then(|mut q| q.pop()) {
                    let Ok(m) = std::fs::symlink_metadata(&p) else {
                        continue;
                    };
                    if m.file_type().is_symlink() {
                        continue;
                    }
                    if m.is_dir() {
                        sum += walk(&p, 1, &mut local, seen, stop);
                    } else {
                        seen.fetch_add(1, Ordering::Relaxed);
                        sum += m.len();
                        local.file(m.len(), p);
                    }
                }
                if let Ok(mut g) = merged.lock() {
                    g.0 += sum;
                    g.1.folders.append(&mut local.folders);
                    for f in local.files {
                        g.1.files.push(f);
                        if g.1.files.len() > TOP {
                            g.1.files.pop();
                        }
                    }
                }
            });
        }
    });
    let (total, local) = merged.into_inner().unwrap_or_default();
    let mut folders = local.folders;
    folders.sort_by_key(|f| Reverse(f.0));
    folders.truncate(TOP);
    let mut files: Vec<(u64, PathBuf)> = local.files.into_iter().map(|Reverse(x)| x).collect();
    files.sort_by_key(|f| Reverse(f.0));
    Result {
        total,
        folders: folders
            .into_iter()
            .map(|(size, path)| Item { path, size })
            .collect(),
        files: files
            .into_iter()
            .map(|(size, path)| Item { path, size })
            .collect(),
    }
}

/// True if moving `size` bytes from `path`'s drive to the Recycle Bin keeps them restorable. The bin
/// holds about 10% of a drive by default; anything bigger than 5% is refused, because Windows would
/// delete such an item for good.
pub fn fits_recycle_bin(path: &Path, size: u64) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let Some(dir) = path.parent() else {
        return false;
    };
    let w: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut total = 0u64;
    // SAFETY: NUL-terminated path; only the total is wanted
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            w.as_ptr(),
            std::ptr::null_mut(),
            &mut total,
            std::ptr::null_mut(),
        )
    };
    ok != 0 && size.saturating_mul(20) <= total
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_huge_item_is_not_offered_for_the_recycle_bin() {
        let f = std::env::temp_dir().join("swish_fits_probe.txt");
        assert!(fits_recycle_bin(&f, 1 << 20));
        assert!(!fits_recycle_bin(&f, u64::MAX / 2));
    }

    #[test]
    fn sizes_add_up_and_a_junction_is_not_followed() {
        let d = std::env::temp_dir().join("swish_diskmap_test");
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("a/b")).unwrap();
        fs::create_dir_all(d.join("other")).unwrap();
        fs::write(d.join("a/b/big.bin"), vec![1u8; 3 << 20]).unwrap();
        fs::write(d.join("a/small.txt"), "x").unwrap();
        fs::write(d.join("other/huge.bin"), vec![1u8; 5 << 20]).unwrap();
        // a loop: a junction inside a/b pointing back at the start
        let out = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(d.join("a").join("b").join("loop"))
            .arg(&d)
            .output()
            .unwrap();
        assert!(out.status.success(), "mklink failed");
        let r = scan(&d, &AtomicU64::new(0), &AtomicBool::new(false));
        assert_eq!(
            r.total,
            (3 << 20) + 1 + (5 << 20),
            "no double counting through the junction"
        );
        assert_eq!(r.files[0].size, 5 << 20, "biggest file first");
        assert!(
            r.folders
                .iter()
                .any(|f| f.path.ends_with("a") && f.size == (3 << 20) + 1)
        );
        assert!(
            d.join("other/huge.bin").exists(),
            "scanning changes nothing"
        );
        let _ = fs::remove_dir_all(&d);
    }
}
