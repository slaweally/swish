//! Fixed drives and how full they are, for the dashboard.
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};

#[derive(Clone, Debug)]
pub struct Disk {
    /// "C:"
    pub letter: String,
    /// The volume name, e.g. "Windows". May be empty.
    pub label: String,
    pub total: u64,
    pub free: u64,
}

impl Disk {
    pub fn used_fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (1.0 - self.free as f32 / self.total as f32).clamp(0.0, 1.0)
        }
    }
}

/// Internal drives only: network and removable drives can stall for seconds when they are not ready.
pub fn list() -> Vec<Disk> {
    // made-up drives for screenshots, so no real volume names end up in public pictures
    if std::env::var_os("SWISH_DEMO").is_some() {
        const GB: u64 = 1 << 30;
        let d = |l: &str, n: &str, total: u64, free: u64| Disk {
            letter: l.into(),
            label: n.into(),
            total: total * GB,
            free: free * GB,
        };
        return vec![
            d("C:", "Windows", 476, 118),
            d("D:", "Games", 931, 612),
            d("E:", "Backup", 1862, 150),
        ];
    }
    const DRIVE_FIXED: u32 = 3;
    // SAFETY: plain queries with NUL-terminated paths and correctly sized buffers
    unsafe {
        let mask = GetLogicalDrives();
        (0..26u8)
            .filter(|i| mask & (1 << i) != 0)
            .filter_map(|i| {
                let letter = format!("{}:", (b'A' + i) as char);
                let root: Vec<u16> = format!("{letter}\\").encode_utf16().chain([0]).collect();
                if GetDriveTypeW(root.as_ptr()) != DRIVE_FIXED {
                    return None;
                }
                let (mut free, mut total, mut _avail) = (0u64, 0u64, 0u64);
                if GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, &mut _avail) == 0
                    || total == 0
                {
                    return None;
                }
                let mut name = [0u16; 261];
                let ok = GetVolumeInformationW(
                    root.as_ptr(),
                    name.as_mut_ptr(),
                    name.len() as u32,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    0,
                );
                let label = if ok != 0 {
                    String::from_utf16_lossy(&name)
                        .trim_end_matches('\0')
                        .to_string()
                } else {
                    String::new()
                };
                Some(Disk {
                    letter,
                    label,
                    total,
                    free: _avail.min(total),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_drive_is_listed_with_sane_numbers() {
        let drives = list();
        assert!(!drives.is_empty());
        // SystemRoot, not SystemDrive: another test points SystemDrive at a scratch folder while it runs
        let sys = std::env::var("SystemRoot")
            .map(|r| r[..2].to_uppercase())
            .unwrap_or_else(|_| "C:".into());
        let d = drives
            .iter()
            .find(|d| d.letter == sys)
            .expect("system drive");
        assert!(d.total > 1 << 30 && d.free <= d.total);
        assert!((0.0..=1.0).contains(&d.used_fraction()));
    }

    #[test]
    fn an_empty_size_does_not_divide_by_zero() {
        assert_eq!(
            Disk {
                letter: "X:".into(),
                label: String::new(),
                total: 0,
                free: 0
            }
            .used_fraction(),
            0.0
        );
        assert_eq!(
            Disk {
                letter: "X:".into(),
                label: String::new(),
                total: 100,
                free: 100
            }
            .used_fraction(),
            0.0
        );
    }
}
