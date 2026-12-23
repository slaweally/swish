//! "What fills my disk?": the biggest folders and files below a folder or drive. It only reads sizes.
//! Links and junctions are listed as links and never entered, so nothing is counted twice and loops
//! cannot happen. Deleting is not done here: the page only offers "show in Explorer" and "Recycle Bin".
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const TOP: usize = 60;
/// How many direct children the treemap shows before the rest is merged into one block.
const CHILDREN: usize = 40;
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
    /// Direct children of the scanned folder, biggest first; the rest is one item with an empty path.
    pub children: Vec<Item>,
    pub folders: Vec<Item>,
    pub files: Vec<Item>,
}

#[derive(Default)]
struct Local {
    kids: Vec<(u64, PathBuf)>,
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
                        let n = walk(&p, 1, &mut local, seen, stop);
                        sum += n;
                        local.kids.push((n, p));
                    } else {
                        seen.fetch_add(1, Ordering::Relaxed);
                        sum += m.len();
                        local.kids.push((m.len(), p.clone()));
                        local.file(m.len(), p);
                    }
                }
                if let Ok(mut g) = merged.lock() {
                    g.0 += sum;
                    g.1.folders.append(&mut local.folders);
                    g.1.kids.append(&mut local.kids);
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
    let mut kids = local.kids;
    kids.retain(|k| k.0 > 0);
    kids.sort_by_key(|k| Reverse(k.0));
    let mut children: Vec<Item> = kids
        .drain(..kids.len().min(CHILDREN))
        .map(|(size, path)| Item { path, size })
        .collect();
    let rest: u64 = kids.iter().map(|k| k.0).sum();
    if rest > 0 {
        children.push(Item {
            path: PathBuf::new(),
            size: rest,
        });
    }
    let mut folders = local.folders;
    folders.sort_by_key(|f| Reverse(f.0));
    folders.truncate(TOP);
    let mut files: Vec<(u64, PathBuf)> = local.files.into_iter().map(|Reverse(x)| x).collect();
    files.sort_by_key(|f| Reverse(f.0));
    Result {
        total,
        children,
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

/// Squarified treemap: one rectangle `[x, y, w, h]` per size (biggest first, all above zero) inside a
/// `w` x `h` area, each with an area proportional to its size.
pub fn layout(sizes: &[u64], w: f32, h: f32) -> Vec<[f32; 4]> {
    let total: f64 = sizes.iter().map(|&s| s as f64).sum();
    if total <= 0.0 || w <= 0.0 || h <= 0.0 {
        return vec![[0.0; 4]; sizes.len()];
    }
    let scale = f64::from(w) * f64::from(h) / total;
    let areas: Vec<f64> = sizes.iter().map(|&s| s as f64 * scale).collect();
    let (mut x, mut y, mut rw, mut rh) = (0.0, 0.0, f64::from(w), f64::from(h));
    let mut out = Vec::with_capacity(sizes.len());
    let mut i = 0;
    while i < areas.len() {
        let side = rw.min(rh).max(1e-9);
        // worst aspect ratio of a row laid along the short side
        let worst = |row: &[f64]| {
            let s: f64 = row.iter().sum();
            let big = row.iter().cloned().fold(0.0, f64::max);
            let small = row.iter().cloned().fold(f64::MAX, f64::min).max(1e-9);
            (side * side * big / (s * s)).max(s * s / (side * side * small))
        };
        let mut j = i + 1;
        while j < areas.len() && worst(&areas[i..=j]) <= worst(&areas[i..j]) {
            j += 1;
        }
        let row = &areas[i..j];
        let thick = row.iter().sum::<f64>() / side;
        if rw >= rh {
            let mut yy = y;
            for a in row {
                let hh = a / thick;
                out.push([x as f32, yy as f32, thick as f32, hh as f32]);
                yy += hh;
            }
            x += thick;
            rw -= thick;
        } else {
            let mut xx = x;
            for a in row {
                let ww = a / thick;
                out.push([xx as f32, y as f32, ww as f32, thick as f32]);
                xx += ww;
            }
            y += thick;
            rh -= thick;
        }
        i = j;
    }
    out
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
    fn the_treemap_covers_the_area_in_proportion() {
        let sizes = [600u64, 300, 200, 100, 50, 50];
        let r = layout(&sizes, 400.0, 200.0);
        assert_eq!(r.len(), sizes.len());
        let total: u64 = sizes.iter().sum();
        let mut sum = 0.0;
        for (rect, &s) in r.iter().zip(&sizes) {
            let area = rect[2] * rect[3];
            let want = 400.0 * 200.0 * s as f32 / total as f32;
            assert!((area - want).abs() < 1.0, "area {area} want {want}");
            assert!(rect[0] >= -0.01 && rect[1] >= -0.01);
            assert!(rect[0] + rect[2] <= 400.01 && rect[1] + rect[3] <= 200.01);
            sum += area;
        }
        assert!((sum - 80000.0).abs() < 1.0, "the rectangles fill the area");
        assert!(layout(&[], 10.0, 10.0).is_empty());
    }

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
        assert_eq!(r.children[0].size, 5 << 20, "children are biggest first");
        assert_eq!(r.children.len(), 2);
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
