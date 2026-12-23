//! Translations. A language is one flat JSON file `locales/<code>.json`:
//! `{ "_name": "Türkçe", "_author": "you", "cleaner.analyze": "Analiz et", ... }`.
//! Missing keys fall back to English, then to the key itself. Built-in files are embedded;
//! files in %LOCALAPPDATA%\swish\locales (downloaded or loaded by the user) override them.
use include_dir::{Dir, include_dir};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;

static BUILTIN: Dir = include_dir!("$CARGO_MANIFEST_DIR/locales");
type Map = HashMap<String, String>;

#[derive(Clone)]
pub struct Info {
    pub code: String,
    pub name: String,
    pub author: String,
}

static CURRENT: RwLock<Option<Map>> = RwLock::new(None);
static ENGLISH: RwLock<Option<Map>> = RwLock::new(None);

pub fn user_dir() -> PathBuf {
    crate::settings::data_dir().join("locales")
}

fn parse(json: &str) -> Result<Map, String> {
    let v: serde_json::Value =
        serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let obj = v.as_object().ok_or("not a JSON object")?;
    Ok(obj
        .iter()
        .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
        .collect())
}

fn info(code: &str, m: &Map) -> Info {
    Info {
        code: code.to_string(),
        name: m.get("_name").cloned().unwrap_or_else(|| code.to_string()),
        author: m.get("_author").cloned().unwrap_or_default(),
    }
}

/// The raw text of a language: user copy first, then the built-in one.
fn source(code: &str) -> Option<String> {
    std::fs::read_to_string(user_dir().join(format!("{code}.json")))
        .ok()
        .or_else(|| {
            BUILTIN
                .get_file(format!("{code}.json"))
                .and_then(|f| f.contents_utf8())
                .map(str::to_string)
        })
}

pub fn available() -> Vec<Info> {
    let mut codes: Vec<String> = BUILTIN
        .files()
        .filter_map(|f| {
            f.path()
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .collect();
    if let Ok(rd) = std::fs::read_dir(user_dir()) {
        codes.extend(
            rd.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
                .filter_map(|e| {
                    e.path()
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                }),
        );
    }
    codes.sort();
    codes.dedup();
    let mut v: Vec<Info> = codes
        .iter()
        .filter_map(|c| source(c).and_then(|s| parse(&s).ok()).map(|m| info(c, &m)))
        .collect();
    v.sort_by_key(|a| a.name.to_lowercase());
    v
}

/// Windows' display language as a code we have a file for, else "en".
pub fn detect_system() -> String {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    // SAFETY: the buffer length passed is its real length
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    let name = String::from_utf16_lossy(&buf[..(n.max(1) as usize - 1)]).to_lowercase(); // "tr-tr", "pt-br"
    let have = available();
    [
        name.clone(),
        name.split('-').next().unwrap_or("en").to_string(),
    ]
    .into_iter()
    .find(|c| have.iter().any(|i| i.code.to_lowercase() == *c))
    .unwrap_or_else(|| "en".into())
}

/// Activates a language; an empty code follows Windows. Unknown codes fall back to English.
pub fn set(code: &str) {
    let code = if code.is_empty() {
        detect_system()
    } else {
        code.to_string()
    };
    if ENGLISH.read().is_ok_and(|e| e.is_none()) {
        *ENGLISH.write().expect("lock") = source("en").and_then(|s| parse(&s).ok());
    }
    *CURRENT.write().expect("lock") = if code == "en" {
        None
    } else {
        source(&code).and_then(|s| parse(&s).ok())
    };
}

pub fn t(key: &str) -> String {
    CURRENT
        .read()
        .ok()
        .and_then(|c| c.as_ref().and_then(|m| m.get(key).cloned()))
        .or_else(|| {
            ENGLISH
                .read()
                .ok()
                .and_then(|e| e.as_ref().and_then(|m| m.get(key).cloned()))
        })
        .unwrap_or_else(|| key.to_string())
}

/// Like `t`, but when no language has the key the given fallback is used (for rule files, which carry English text).
pub fn t_or(key: &str, fallback: &str) -> String {
    let s = t(key);
    if s == key { fallback.to_string() } else { s }
}

/// Lower-case letters and digits of an English rule text, the key suffix of its shared translation.
pub fn slug(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .take(60)
        .collect()
}

/// Name of a cleaner option in the user's language: its own translation, else the shared one for
/// its English label (`label.<slug>`), else the English label from the rule file.
pub fn rule_label(id: &str, english: &str) -> String {
    t_or(
        &format!("rule.{id}"),
        &t_or(&format!("label.{}", slug(english)), english),
    )
}

/// Same for the longer explanation of what an option deletes (`desc.<slug>`).
pub fn rule_desc(id: &str, english: &str) -> String {
    t_or(
        &format!("rule.{id}.desc"),
        &t_or(&format!("desc.{}", slug(english)), english),
    )
}

/// `t` with `{name}` placeholders replaced.
pub fn tf(key: &str, args: &[(&str, &str)]) -> String {
    args.iter()
        .fold(t(key), |s, (k, v)| s.replace(&format!("{{{k}}}"), v))
}

/// Validates a language file picked by the user and copies it into the user folder.
pub fn install_file(path: &std::path::Path) -> Result<Info, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    install_text(
        &path.file_stem().ok_or("bad file name")?.to_string_lossy(),
        &text,
    )
}

/// Same, from text already in memory (a downloaded file).
pub fn install_text(code: &str, text: &str) -> Result<Info, String> {
    let m = parse(text)?;
    if m.len() < 5 {
        return Err("too few translated strings".into());
    }
    let code = code.to_lowercase();
    if !code
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("the file name must be a language code such as tr.json".into());
    }
    std::fs::create_dir_all(user_dir()).map_err(|e| e.to_string())?;
    std::fs::write(user_dir().join(format!("{code}.json")), text).map_err(|e| e.to_string())?;
    Ok(info(&code, &m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_and_fallback() {
        *ENGLISH.write().unwrap() = Some(parse(r#"{"a":"Hello {who}","b":"B"}"#).unwrap());
        *CURRENT.write().unwrap() = Some(parse(r#"{"a":"Merhaba {who}"}"#).unwrap());
        assert_eq!(tf("a", &[("who", "Zeynep")]), "Merhaba Zeynep");
        assert_eq!(t("b"), "B"); // missing in the current language: English
        assert_eq!(t("zzz"), "zzz");
        assert_eq!(t_or("zzz", "fallback"), "fallback");
    }

    #[test]
    fn rejects_bad_files() {
        assert!(parse("[1,2]").is_err());
        assert!(parse("not json").is_err());
    }
}

#[cfg(test)]
mod locale_tests {
    use super::*;
    use std::collections::BTreeSet;

    fn load(code: &str) -> Map {
        let text = std::fs::read_to_string(format!(
            "{}/locales/{code}.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        parse(&text).unwrap_or_else(|e| panic!("{code}.json: {e}"))
    }

    fn placeholders(s: &str) -> BTreeSet<String> {
        s.split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(n, _)| n.to_string()))
            .collect()
    }

    #[test]
    fn every_language_has_every_key_and_placeholder() {
        let en = load("en");
        for dir in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/locales"))
            .unwrap()
            .flatten()
        {
            let path = dir.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let code = path.file_stem().unwrap().to_string_lossy().into_owned();
            let m = load(&code);
            for (k, v) in &en {
                if k.starts_with('_') {
                    continue;
                }
                let tr = m
                    .get(k)
                    .unwrap_or_else(|| panic!("{code}.json lacks \"{k}\""));
                assert_eq!(
                    placeholders(v),
                    placeholders(tr),
                    "{code}.json: placeholders of \"{k}\" differ"
                );
            }
            for k in m.keys() {
                assert!(en.contains_key(k), "{code}.json has unknown key \"{k}\"");
            }
        }
    }

    #[test]
    fn every_key_used_in_source_exists() {
        let en = load("en");
        let re = regex::Regex::new(r#"\b(?:t|tf|t_or)\("([a-z_.A-Z0-9]+)""#).unwrap();
        let mut missing = vec![];
        for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))
            .unwrap()
            .flatten()
        {
            let text = std::fs::read_to_string(f.path()).unwrap();
            let text = text.split("#[cfg(test)]").next().unwrap_or("");
            for c in re.captures_iter(text) {
                if !en.contains_key(&c[1]) && !c[1].starts_with("rule.") {
                    missing.push(format!("{}: {}", f.file_name().to_string_lossy(), &c[1]));
                }
            }
        }
        // keys built at run time
        for k in [
            "nav.dashboard",
            "nav.cleaner",
            "nav.tweaks",
            "nav.registry",
            "nav.uninstall",
            "nav.startup",
            "nav.settings",
            "update.stage.downloading",
            "update.stage.verifying",
            "update.stage.installing",
            "startup.group_startup",
            "startup.group_tasks",
            "startup.group_services",
            "startup.turned_on",
            "startup.turned_off",
            "left.level.verygood",
            "left.level.good",
            "left.level.questionable",
            "left.level.bad",
            "left.kind.folder",
            "left.kind.registry",
            "left.kind.service",
            "deleter.protected.root",
            "deleter.protected.windows",
            "deleter.protected.folder",
            "deleter.missing",
            "deleter.failed",
            "deleter.step.delete",
            "deleter.step.owner",
            "deleter.step.close",
            "deleter.step.reboot",
            "uninstall.col_name",
            "uninstall.col_publisher",
            "uninstall.col_version",
            "uninstall.col_size",
            "uninstall.col_type",
        ] {
            if !en.contains_key(k) {
                missing.push(k.to_string());
            }
        }
        for tw in crate::tweaks::all() {
            for k in [
                format!("tweak.{}", tw.id),
                format!("tweak.{}.desc", tw.id),
                format!("tweaks.group.{}", tw.group),
            ] {
                if !en.contains_key(&k) {
                    missing.push(k);
                }
            }
        }
        assert!(missing.is_empty(), "missing from en.json: {missing:#?}");
    }
}
