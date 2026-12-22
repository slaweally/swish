//! Checks GitHub Releases for a newer version and installs it.
//! Uses the curl.exe that ships with Windows 10+, so the app needs no HTTP library of its own.
//! The only servers contacted are api.github.com and github.com.
use crate::util::quiet;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const REPO: &str = "slaweally/swish";
const AGENT: &str = concat!("swish/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Debug)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub exe: Option<Asset>,
    pub msi: Option<Asset>,
    /// SHA-256 file of the asset that will be installed, published next to it.
    pub sha: Vec<Asset>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    Downloading,
    Verifying,
    Installing,
}

fn curl() -> Command {
    let sys = std::env::var_os("SystemRoot")
        .map(|r| PathBuf::from(r).join(r"System32\curl.exe"))
        .filter(|p| p.exists());
    let mut c = Command::new(sys.unwrap_or_else(|| "curl.exe".into()));
    // revocation servers are unreachable behind some proxies; the certificate is still verified
    c.args([
        "-sSL",
        "--fail",
        "--ssl-revoke-best-effort",
        "--max-time",
        "600",
        "-A",
        AGENT,
    ]);
    c
}

fn get(url: &str) -> Result<String, String> {
    let out = quiet(curl().args([
        "--max-time",
        "15",
        "-H",
        "Accept: application/vnd.github+json",
        url,
    ]))
    .output()
    .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// "v1.2.3" -> [1,2,3]; None for pre-releases and anything unparseable.
fn parse_version(v: &str) -> Option<Vec<u64>> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    if v.contains('-') {
        return None;
    }
    v.split('.').map(|p| p.parse().ok()).collect()
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

fn asset(a: &serde_json::Value) -> Option<Asset> {
    Some(Asset {
        name: a["name"].as_str()?.to_string(),
        url: a["browser_download_url"].as_str()?.to_string(),
        size: a["size"].as_u64().unwrap_or(0),
    })
}

fn parse_release(json: &str, current: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let tag = v["tag_name"].as_str()?;
    if v["prerelease"].as_bool().unwrap_or(false) || !is_newer(tag, current) {
        return None;
    }
    let assets: Vec<Asset> = v["assets"].as_array()?.iter().filter_map(asset).collect();
    Some(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        notes: v["body"].as_str().unwrap_or("").to_string(),
        exe: assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("swish.exe"))
            .cloned(),
        msi: assets
            .iter()
            .find(|a| a.name.to_lowercase().ends_with(".msi"))
            .cloned(),
        sha: assets
            .iter()
            .filter(|a| a.name.to_lowercase().ends_with(".sha256"))
            .cloned()
            .collect(),
    })
}

/// Ok(None) means up to date. A repository without releases counts as up to date.
pub fn check() -> Result<Option<Release>, String> {
    match get(&format!(
        "https://api.github.com/repos/{REPO}/releases/latest"
    )) {
        Ok(json) => Ok(parse_release(&json, env!("CARGO_PKG_VERSION"))),
        Err(e) if e.contains("404") => Ok(None),
        Err(e) => Err(e),
    }
}

/// Languages published in the repository: (file name, download url).
pub fn list_remote_languages() -> Result<Vec<(String, String)>, String> {
    let json = get(&format!(
        "https://api.github.com/repos/{REPO}/contents/locales"
    ))?;
    let v: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    Ok(v.as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|f| {
            Some((
                f["name"].as_str()?.to_string(),
                f["download_url"].as_str()?.to_string(),
            ))
        })
        .filter(|(n, _)| n.ends_with(".json"))
        .collect())
}

/// Downloads every language file of the repository into the user's language folder.
/// Files that do not parse are skipped, so a broken contribution cannot break the app.
pub fn download_languages() -> Result<usize, String> {
    let mut n = 0;
    for (name, url) in list_remote_languages()? {
        let code = name.trim_end_matches(".json");
        if get(&url)
            .and_then(|text| crate::i18n::install_text(code, &text))
            .is_ok()
        {
            n += 1;
        }
    }
    Ok(n)
}

fn sha256_of(file: &Path) -> Result<String, String> {
    let out = quiet(
        Command::new("certutil")
            .arg("-hashfile")
            .arg(file)
            .arg("SHA256"),
    )
    .output()
    .map_err(|e| e.to_string())?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.replace(' ', "").to_lowercase())
        .find(|l| l.len() == 64 && l.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or_else(|| "could not compute the checksum".to_string())
}

fn dir_writable(dir: &Path) -> bool {
    let probe = dir.join(".swish-write-test");
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// Downloads `a` to `dest`, reporting 0.0..=1.0 by watching the file grow.
fn download(a: &Asset, dest: &Path, progress: &dyn Fn(Stage, f32)) -> Result<(), String> {
    let _ = std::fs::remove_file(dest);
    let mut child = quiet(curl().arg("-o").arg(dest).arg(&a.url))
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if !status.success() {
                let mut err = String::new();
                if let Some(mut s) = child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut s, &mut err);
                }
                let _ = std::fs::remove_file(dest);
                return Err(err.trim().to_string());
            }
            return Ok(());
        }
        let got = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
        progress(
            Stage::Downloading,
            if a.size > 0 {
                (got as f32 / a.size as f32).min(1.0)
            } else {
                0.0
            },
        );
        std::thread::sleep(std::time::Duration::from_millis(120));
    }
}

fn verify(rel: &Release, a: &Asset, file: &Path) -> Result<(), String> {
    let sha = rel
        .sha
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(&format!("{}.sha256", a.name)))
        .ok_or("the release has no checksum file")?;
    let expected = get(&sha.url)?
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_lowercase();
    let got = sha256_of(file)?;
    if got == expected {
        Ok(())
    } else {
        Err("the downloaded file does not match its checksum".into())
    }
}

/// Downloads, verifies and installs the release, then starts the new version and returns.
/// The caller should close the app after Ok. Installing in place needs a writable folder;
/// a program installed by the MSI lives in Program Files, so the MSI is used there.
pub fn install(rel: &Release, progress: &dyn Fn(Stage, f32)) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("no install folder")?.to_path_buf();
    if dir_writable(&dir) {
        let a = rel.exe.as_ref().ok_or("the release has no swish.exe")?;
        let new = dir.join("swish.exe.new");
        download(a, &new, progress)?;
        progress(Stage::Verifying, 1.0);
        verify(rel, a, &new).inspect_err(|_| {
            let _ = std::fs::remove_file(&new);
        })?;
        progress(Stage::Installing, 1.0);
        let old = dir.join("swish.exe.old");
        let _ = std::fs::remove_file(&old);
        // a running exe cannot be overwritten, but it can be renamed
        std::fs::rename(&exe, &old).map_err(|e| e.to_string())?;
        if let Err(e) = std::fs::rename(&new, &exe) {
            let _ = std::fs::rename(&old, &exe);
            return Err(e.to_string());
        }
        Command::new(&exe).spawn().map_err(|e| e.to_string())?;
        Ok(())
    } else {
        let a = rel
            .msi
            .as_ref()
            .ok_or("this folder is read-only and the release has no installer (.msi)")?;
        let msi = std::env::temp_dir().join(&a.name);
        download(a, &msi, progress)?;
        progress(Stage::Verifying, 1.0);
        verify(rel, a, &msi)?;
        progress(Stage::Installing, 1.0);
        Command::new("msiexec")
            .arg("/i")
            .arg(&msi)
            .arg("/passive")
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Removes the previous version left behind by an in-place update.
pub fn cleanup_after_update() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_file_name("swish.exe.old"));
        let _ = std::fs::remove_file(exe.with_file_name("swish.exe.new"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_order() {
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(is_newer("1.0.0", "0.9.99"));
        assert!(is_newer("v0.10.0", "0.9.0")); // numeric, not text, comparison
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.1.0", "0.2.0"));
        assert!(!is_newer("v0.3.0-beta.1", "0.1.0")); // pre-releases are ignored
        assert!(!is_newer("nightly", "0.1.0"));
    }

    #[test]
    fn picks_assets_and_ignores_old_or_pre_releases() {
        let json = r#"{"tag_name":"v0.2.0","html_url":"https://x/r","body":"notes","prerelease":false,"assets":[
          {"name":"swish.exe","browser_download_url":"https://x/swish.exe","size":100},
          {"name":"swish.exe.sha256","browser_download_url":"https://x/swish.exe.sha256","size":70},
          {"name":"swish-0.2.0-x64.msi","browser_download_url":"https://x/s.msi","size":200}]}"#;
        let r = parse_release(json, "0.1.0").unwrap();
        assert_eq!(r.version, "0.2.0");
        assert_eq!(r.exe.unwrap().size, 100);
        assert!(r.msi.is_some());
        assert_eq!(r.sha.len(), 1);
        assert!(parse_release(json, "0.2.0").is_none());
        assert!(
            parse_release(
                &json.replace("\"prerelease\":false", "\"prerelease\":true"),
                "0.1.0"
            )
            .is_none()
        );
    }
}
