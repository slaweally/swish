//! The "Swish - Deleter" entry in Explorer's right-click menu (per user, no admin rights needed).
use winreg::RegKey;
use winreg::enums::*;

pub const KEYS: [&str; 2] = [
    r"Software\Classes\*\shell\SwishDeleter",
    r"Software\Classes\Directory\shell\SwishDeleter",
];

pub fn is_installed() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(KEYS[0])
        .is_ok()
}

pub fn install(label: &str) -> std::io::Result<()> {
    install_for(label, &std::env::current_exe()?)
}

/// Registers the menu entry for `exe` (the installer points it at the installed copy).
pub fn install_for(label: &str, exe: &std::path::Path) -> std::io::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    for key in KEYS {
        let (k, _) = hkcu.create_subkey(key)?;
        k.set_value("", &label)?;
        k.set_value("Icon", &format!("\"{}\"", exe.display()))?;
        let (c, _) = k.create_subkey("command")?;
        c.set_value("", &format!("\"{}\" --delete \"%1\"", exe.display()))?;
    }
    Ok(())
}

pub fn remove() -> std::io::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    for key in KEYS {
        match hkcu.delete_subkey_all(key) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}
