//! Small Windows helpers: console for CLI mode, administrator check and relaunch.
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Console::*;
use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// The exe is a GUI program, so a terminal gives it no console by default.
/// Attach to the parent one and wire up stdin/stdout/stderr unless they are redirected.
pub fn attach_console() {
    // SAFETY: plain Win32 calls; the opened console handles are leaked on purpose because
    // the process uses them until it exits.
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        for (id, name, write) in [
            (STD_INPUT_HANDLE, "CONIN$", false),
            (STD_OUTPUT_HANDLE, "CONOUT$", true),
            (STD_ERROR_HANDLE, "CONOUT$", true),
        ] {
            let h = GetStdHandle(id);
            if (h.is_null() || h == INVALID_HANDLE_VALUE)
                && let Ok(f) = std::fs::OpenOptions::new()
                    .read(!write)
                    .write(write)
                    .open(name)
            {
                SetStdHandle(id, f.as_raw_handle() as _);
                std::mem::forget(f);
            }
        }
    }
}

pub fn is_admin() -> bool {
    // SAFETY: no arguments, no state
    unsafe { IsUserAnAdmin() != 0 }
}

/// Starts this exe again with a UAC prompt. True if Windows accepted the request.
pub fn relaunch_as_admin() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (verb, file) = (wide("runas".as_ref()), wide(exe.as_os_str()));
    // SAFETY: all strings are NUL-terminated and outlive the call
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    r as usize > 32
}
