//! What this PC is made of, for the dashboard. Everything comes from the registry and a few
//! Windows calls: no WMI, no PowerShell, nothing is sent anywhere.
use winreg::RegKey;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};

#[derive(Clone, Default)]
pub struct Specs {
    pub os: String,
    pub cpu: String,
    pub threads: usize,
    pub gpu: String,
    pub board: String,
    pub ram_total: u64,
}

fn text(key: &RegKey, name: &str) -> String {
    key.get_value::<String, _>(name)
        .map(|s| s.trim().trim_matches('\0').to_string())
        .unwrap_or_default()
}

/// OEMs leave template text in the firmware when they do not fill it in.
fn is_placeholder(s: &str) -> bool {
    let l = s.to_lowercase();
    s.is_empty()
        || [
            "to be filled",
            "default string",
            "system product name",
            "system manufacturer",
            "o.e.m",
            "not specified",
            "none",
        ]
        .iter()
        .any(|p| l.contains(p))
}

/// Joins maker and model, dropping the parts that are placeholders.
pub fn join_board(maker: &str, model: &str) -> String {
    let parts: Vec<&str> = [maker, model]
        .into_iter()
        .filter(|s| !is_placeholder(s))
        .collect();
    parts.join(" ")
}

/// Windows 11 still says "Windows 10" in ProductName; the build number tells them apart.
pub fn os_name(product: &str, version: &str, build: u32) -> String {
    let product = if build >= 22000 {
        product.replacen("Windows 10", "Windows 11", 1)
    } else {
        product.to_string()
    };
    if version.is_empty() {
        product
    } else {
        format!("{product} {version}")
    }
}

/// "3d 4h", "5h 12m" or "9m".
pub fn fmt_uptime(secs: u64, d: &str, h: &str, m: &str) -> String {
    let (days, hours, mins) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60);
    if days > 0 {
        format!("{days}{d} {hours}{h}")
    } else if hours > 0 {
        format!("{hours}{h} {mins}{m}")
    } else {
        format!("{mins}{m}")
    }
}

pub fn specs() -> Specs {
    if std::env::var_os("SWISH_DEMO").is_some() {
        // for screenshots: made-up hardware instead of the real machine
        return Specs {
            os: "Windows 11 Pro 24H2".into(),
            cpu: "Sample CPU 8-Core Processor".into(),
            threads: 16,
            gpu: "Sample Graphics Card".into(),
            board: "Sample Board B650".into(),
            ram_total: 32 << 30,
        };
    }
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut s = Specs {
        threads: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
        ..Specs::default()
    };
    if let Ok(k) =
        hklm.open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", KEY_READ)
    {
        let build: u32 = text(&k, "CurrentBuildNumber").parse().unwrap_or(0);
        let mut ver = text(&k, "DisplayVersion");
        if ver.is_empty() {
            ver = text(&k, "ReleaseId");
        }
        s.os = os_name(&text(&k, "ProductName"), &ver, build);
    }
    if let Ok(k) =
        hklm.open_subkey_with_flags(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", KEY_READ)
    {
        s.cpu = text(&k, "ProcessorNameString")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
    }
    if let Ok(k) = hklm.open_subkey_with_flags(r"HARDWARE\DESCRIPTION\System\BIOS", KEY_READ) {
        s.board = join_board(
            &text(&k, "BaseBoardManufacturer"),
            &text(&k, "BaseBoardProduct"),
        );
        if s.board.is_empty() {
            s.board = join_board(
                &text(&k, "SystemManufacturer"),
                &text(&k, "SystemProductName"),
            );
        }
    }
    // display adapters live under the display device class; each numbered subkey is one adapter
    if let Ok(class) = hklm.open_subkey_with_flags(
        r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}",
        KEY_READ,
    ) {
        let mut names: Vec<String> = vec![];
        for sub in class
            .enum_keys()
            .flatten()
            .filter(|n| n.len() == 4 && n.bytes().all(|b| b.is_ascii_digit()))
        {
            if let Ok(k) = class.open_subkey_with_flags(&sub, KEY_READ) {
                let n = text(&k, "DriverDesc");
                if !n.is_empty() && !names.contains(&n) {
                    names.push(n);
                }
            }
        }
        s.gpu = names.join(" / ");
    }
    s.ram_total = memory().0;
    s
}

/// (total bytes, bytes in use)
fn memory() -> (u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: the struct is plain data and dwLength is set as the API requires
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) == 0 {
            return (0, 0);
        }
        (
            m.ullTotalPhys,
            m.ullTotalPhys.saturating_sub(m.ullAvailPhys),
        )
    }
}

#[derive(Clone, Copy, Default)]
pub struct Live {
    pub cpu: f32, // 0..1
    pub ram_used: u64,
    pub ram_total: u64,
    pub uptime_secs: u64,
}

/// Samples the live numbers. CPU load needs two samples, so the first one reads 0.
#[derive(Default)]
pub struct Sampler {
    last: Option<(u64, u64, u64)>,
}

fn filetime(f: &windows_sys::Win32::Foundation::FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}

impl Sampler {
    pub fn sample(&mut self) -> Live {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::SystemInformation::GetTickCount64;
        use windows_sys::Win32::System::Threading::GetSystemTimes;
        let z = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut idle, mut kernel, mut user) = (z, z, z);
        // SAFETY: three valid out pointers
        let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0;
        let mut cpu = 0.0;
        if ok {
            let now = (filetime(&idle), filetime(&kernel), filetime(&user));
            if let Some(prev) = self.last {
                let (di, dk, du) = (
                    now.0.wrapping_sub(prev.0),
                    now.1.wrapping_sub(prev.1),
                    now.2.wrapping_sub(prev.2),
                );
                let busy = (dk + du).saturating_sub(di); // kernel time includes idle time
                if dk + du > 0 {
                    cpu = (busy as f32 / (dk + du) as f32).clamp(0.0, 1.0);
                }
            }
            self.last = Some(now);
        }
        let (ram_total, ram_used) = memory();
        // SAFETY: no arguments
        let uptime_secs = unsafe { GetTickCount64() } / 1000;
        Live {
            cpu,
            ram_used,
            ram_total,
            uptime_secs,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_11_is_named_by_its_build() {
        assert_eq!(
            os_name("Windows 10 Pro", "24H2", 26100),
            "Windows 11 Pro 24H2"
        );
        assert_eq!(
            os_name("Windows 10 Pro", "22H2", 19045),
            "Windows 10 Pro 22H2"
        );
        assert_eq!(os_name("Windows 10 Home", "", 22631), "Windows 11 Home");
    }

    #[test]
    fn firmware_placeholders_are_dropped() {
        assert_eq!(
            join_board("ASUSTeK COMPUTER INC.", "PRIME B650-PLUS"),
            "ASUSTeK COMPUTER INC. PRIME B650-PLUS"
        );
        assert_eq!(join_board("To Be Filled By O.E.M.", "B450M"), "B450M");
        assert_eq!(join_board("Default string", "System Product Name"), "");
    }

    #[test]
    fn uptime_reads_naturally() {
        assert_eq!(fmt_uptime(59, "d", "h", "m"), "0m");
        assert_eq!(fmt_uptime(3 * 3600 + 125 * 60 / 5, "d", "h", "m"), "3h 25m");
        assert_eq!(
            fmt_uptime(2 * 86400 + 5 * 3600 + 59, "g", "s", "dk"),
            "2g 5s"
        );
    }

    #[test]
    fn this_pc_reports_something() {
        let s = specs();
        assert!(!s.cpu.is_empty(), "processor name");
        assert!(s.os.starts_with("Windows"), "{}", s.os);
        assert!(s.ram_total > 1 << 30);
        let mut sampler = Sampler::default();
        sampler.sample();
        let live = sampler.sample();
        assert!((0.0..=1.0).contains(&live.cpu));
        assert!(live.ram_used <= live.ram_total && live.uptime_secs > 0);
    }
}
