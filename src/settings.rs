//! User settings, stored as JSON in %LOCALAPPDATA%\swish\settings.json.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    /// Language code such as "tr"; empty means "follow Windows".
    pub language: String,
    pub check_updates: bool,
    /// A version the user chose to skip in the update dialog.
    pub skipped_version: String,
    /// Extra files/folders the user wants the Cleaner to remove (CCleaner's "Custom Files and Folders").
    pub custom_folders: Vec<String>,
    /// "system" (follow Windows), "dark" or "light".
    pub theme: String,
    /// The first-start screen has been shown.
    pub welcomed: bool,
    /// The setup window was shown and "run portable" was chosen, so it does not come back.
    pub install_asked: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: String::new(),
            check_updates: true,
            skipped_version: String::new(),
            custom_folders: vec![],
            theme: "system".into(),
            welcomed: false,
            install_asked: false,
        }
    }
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("swish")
}

fn file() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn load() -> Settings {
    std::fs::read_to_string(file())
        .ok()
        .and_then(|s| parse(&s))
        .unwrap_or_default()
}

/// Notepad and PowerShell add a byte-order mark; JSON parsers reject it.
fn parse(s: &str) -> Option<Settings> {
    serde_json::from_str(s.trim_start_matches('\u{feff}')).ok()
}

impl Settings {
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(data_dir());
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(file(), s);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_byte_order_mark_does_not_reset_the_settings() {
        let s = super::parse("\u{feff}{\"theme\":\"dark\"}").expect("parsed");
        assert_eq!(s.theme, "dark");
    }
}
