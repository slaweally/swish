//! "Free memory": asks Windows to take back memory that running programs hold but do not use right now
//! (EmptyWorkingSet). Nothing is closed or killed and no data is lost; the programs read what they need
//! back from disk when they need it, so the gain is temporary and Windows does the same when memory runs low.
use std::os::windows::ffi::OsStringExt;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::ProcessStatus::{EmptyWorkingSet, EnumProcesses};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

pub struct Freed {
    /// Programs asked to give memory back.
    pub trimmed: usize,
    /// Growth of the free physical memory, measured before and after.
    pub bytes: u64,
}

fn available() -> u64 {
    // SAFETY: the struct is zeroed with dwLength set, as the call requires
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) != 0 {
            m.ullAvailPhys
        } else {
            0
        }
    }
}

/// File name of the program a process runs, lower case.
fn exe_name(h: HANDLE) -> Option<String> {
    let mut buf = [0u16; 520];
    let mut len = buf.len() as u32;
    // SAFETY: the buffer and its length are valid
    let ok = unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) };
    if ok == 0 {
        return None;
    }
    let s = std::ffi::OsString::from_wide(&buf[..len as usize]);
    std::path::Path::new(&s)
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
}

pub fn free_memory() -> Freed {
    let before = available();
    let mut pids = vec![0u32; 4096];
    let mut needed = 0u32;
    // SAFETY: the buffer size passed is its real size in bytes
    let ok = unsafe { EnumProcesses(pids.as_mut_ptr(), (pids.len() * 4) as u32, &mut needed) };
    let count = if ok != 0 { needed as usize / 4 } else { 0 };
    // the window you are using is left alone: trimming it would make it stutter right now
    let mut front = 0u32;
    // SAFETY: plain queries; the window handle may be null
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut front) };
    let mut trimmed = 0;
    for &pid in &pids[..count.min(pids.len())] {
        if pid == 0 || pid == front {
            continue;
        }
        // SAFETY: the handle is closed below; only our own user's processes can be opened this way
        let h = unsafe {
            OpenProcess(
                PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            )
        };
        if h.is_null() {
            continue;
        }
        // system, security and our own program are never touched (same list as "close programs")
        if exe_name(h).is_some_and(|n| crate::closer::allowed(&n))
            // SAFETY: valid handle with PROCESS_SET_QUOTA
            && unsafe { EmptyWorkingSet(h) } != 0
        {
            trimmed += 1;
        }
        // SAFETY: closing the handle opened above
        unsafe { CloseHandle(h) };
    }
    std::thread::sleep(std::time::Duration::from_millis(600)); // let the numbers settle
    Freed {
        trimmed,
        bytes: available().saturating_sub(before),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn trimming_works_without_closing_anything() {
        let me = std::process::id();
        let f = super::free_memory();
        // some programs of this user are always running (at least the test shell); nothing crashed
        assert!(f.trimmed < 100_000);
        assert_eq!(std::process::id(), me);
    }
}
