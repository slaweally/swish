//! Fine-tuning: privacy, telemetry, ads and Explorer settings that are plain registry values.
//! The values come from the Win11Debloat project (MIT, see NOTICE.md).
//!
//! Before a tweak changes anything, the values it will replace are saved in
//! `%LOCALAPPDATA%\swish\tweaks.json`. Turning the tweak off puts exactly those back, so a setting
//! the user had changed by hand is not lost. Without a saved copy the Windows default is used.
use crate::registry::Hive;
use std::path::{Path, PathBuf};
use winreg::{RegKey, enums::*};

#[derive(Clone, Copy)]
pub enum On {
    Dword(u32),
    Str(&'static str),
}

/// What "off" means when no saved copy exists.
#[derive(Clone, Copy)]
pub enum Off {
    /// Remove the value: Windows then uses its default.
    Delete,
    Dword(u32),
    /// Remove the key the tweak created, up to this ancestor, as long as each one is empty.
    RemoveKey(&'static str),
}

pub struct Set {
    pub hive: Hive,
    pub key: &'static str,
    pub name: &'static str,
    pub on: On,
    pub off: Off,
}

pub struct Tweak {
    pub id: &'static str,
    pub group: &'static str,
    /// Needs an administrator (writes under HKEY_LOCAL_MACHINE).
    pub admin: bool,
    /// Takes full effect after a restart or after Explorer restarts.
    pub restart: bool,
    pub sets: &'static [Set],
}

const fn cu(key: &'static str, name: &'static str, v: u32) -> Set {
    Set {
        hive: Hive::Cu,
        key,
        name,
        on: On::Dword(v),
        off: Off::Delete,
    }
}
const fn lm(key: &'static str, name: &'static str, v: u32) -> Set {
    Set {
        hive: Hive::Lm,
        key,
        name,
        on: On::Dword(v),
        off: Off::Delete,
    }
}
/// A service start type (4 = disabled) with the Windows default to go back to.
const fn svc(name: &'static str, default_start: u32) -> Set {
    Set {
        hive: Hive::Lm,
        key: name,
        name: "Start",
        on: On::Dword(4),
        off: Off::Dword(default_start),
    }
}

const CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const EDGE: &str = r"SOFTWARE\Policies\Microsoft\Edge";
const AI_POL: &str = r"Software\Policies\Microsoft\Windows\WindowsAI";
const AI_POL_LM: &str = r"SOFTWARE\Policies\Microsoft\Windows\WindowsAI";
const DATA_POL: &str = r"SOFTWARE\Policies\Microsoft\Windows\DataCollection";
const CLASSIC_A: &str = r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}";
const CLASSIC_B: &str = r"Software\Classes\CLSID\{51668040-5e31-4023-bbe3-149163bd80f1}";

static TWEAKS: &[Tweak] = &[
    // ---- privacy
    Tweak {
        id: "telemetry",
        group: "privacy",
        admin: true,
        restart: true,
        sets: &[
            lm(
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection",
                "AllowTelemetry",
                0,
            ),
            lm(DATA_POL, "DoNotShowFeedbackNotifications", 1),
            lm(
                r"SOFTWARE\Policies\Microsoft\Windows\AppCompat",
                "AITEnable",
                0,
            ),
            svc(r"SYSTEM\CurrentControlSet\Services\DiagTrack", 2),
        ],
    },
    Tweak {
        id: "error_reporting",
        group: "privacy",
        admin: true,
        restart: true,
        sets: &[svc(r"SYSTEM\CurrentControlSet\Services\WerSvc", 3)],
    },
    Tweak {
        id: "ad_id",
        group: "privacy",
        admin: false,
        restart: false,
        sets: &[
            cu(
                r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo",
                "Enabled",
                0,
            ),
            cu(
                r"Software\Microsoft\Windows\CurrentVersion\Privacy",
                "TailoredExperiencesWithDiagnosticDataEnabled",
                0,
            ),
            cu(
                r"Control Panel\International\User Profile",
                "HttpAcceptLanguageOptOut",
                1,
            ),
            cu(ADV, "Start_TrackProgs", 0),
        ],
    },
    Tweak {
        id: "activity_history",
        group: "privacy",
        admin: true,
        restart: false,
        sets: &[
            lm(
                r"SOFTWARE\Policies\Microsoft\Windows\System",
                "PublishUserActivities",
                0,
            ),
            lm(
                r"SOFTWARE\Policies\Microsoft\Windows\System",
                "UploadUserActivities",
                0,
            ),
        ],
    },
    Tweak {
        id: "bing_search",
        group: "privacy",
        admin: false,
        restart: true,
        sets: &[cu(
            r"Software\Policies\Microsoft\Windows\Explorer",
            "DisableSearchBoxSuggestions",
            1,
        )],
    },
    Tweak {
        id: "game_dvr",
        group: "privacy",
        admin: false,
        restart: false,
        sets: &[
            cu(r"System\GameConfigStore", "GameDVR_Enabled", 0),
            cu(
                r"Software\Microsoft\Windows\CurrentVersion\GameDVR",
                "AppCaptureEnabled",
                0,
            ),
        ],
    },
    // ---- ads and suggestions
    Tweak {
        id: "suggestions",
        group: "ads",
        admin: false,
        restart: false,
        sets: &[
            cu(CDM, "SubscribedContent-310093Enabled", 0),
            cu(CDM, "SubscribedContent-338388Enabled", 0),
            cu(CDM, "SystemPaneSuggestionsEnabled", 0),
            cu(ADV, "Start_IrisRecommendations", 0),
            cu(CDM, "SubscribedContent-338389Enabled", 0),
            cu(CDM, "SoftLandingEnabled", 0),
            cu(CDM, "SubscribedContent-338393Enabled", 0),
            cu(CDM, "SubscribedContent-353694Enabled", 0),
            cu(CDM, "SubscribedContent-353696Enabled", 0),
            cu(CDM, "SubscribedContent-353698Enabled", 0),
            cu(
                r"Software\Microsoft\Windows\CurrentVersion\SystemSettings\AccountNotifications",
                "EnableAccountNotifications",
                0,
            ),
            cu(
                r"Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement",
                "ScoobeSystemSettingEnabled",
                0,
            ),
            cu(ADV, "ShowSyncProviderNotifications", 0),
            cu(CDM, "SilentInstalledAppsEnabled", 0),
            cu(CDM, "PreInstalledAppsEnabled", 0),
            cu(CDM, "OemPreInstalledAppsEnabled", 0),
            cu(
                r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\Windows.SystemToast.Suggested",
                "Enabled",
                0,
            ),
            cu(
                r"Software\Microsoft\Windows\CurrentVersion\Mobility",
                "OptedIn",
                0,
            ),
            cu(ADV, "Start_AccountNotifications", 0),
            cu(
                r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\Windows.SystemToast.BackupReminder",
                "Enabled",
                0,
            ),
            cu(
                r"Software\Microsoft\Windows\CurrentVersion\CDP",
                "EnablePromotionalAppsForShare",
                0,
            ),
        ],
    },
    Tweak {
        id: "suggestions_system",
        group: "ads",
        admin: true,
        restart: false,
        sets: &[
            lm(
                r"SOFTWARE\Policies\Microsoft\Windows\CloudContent",
                "DisableCopilotPinScreen",
                1,
            ),
            lm(
                r"SOFTWARE\Policies\Microsoft\Windows\CloudContent",
                "DisableGetStarted",
                1,
            ),
            lm(
                r"SOFTWARE\Policies\Microsoft\Windows\Explorer",
                "HideRecommendedPersonalizedSites",
                1,
            ),
        ],
    },
    Tweak {
        id: "lockscreen_tips",
        group: "ads",
        admin: false,
        restart: false,
        sets: &[
            cu(CDM, "SubscribedContent-338387Enabled", 0),
            cu(CDM, "RotatingLockScreenOverlayEnabled", 0),
        ],
    },
    Tweak {
        id: "desktop_spotlight",
        group: "ads",
        admin: false,
        restart: true,
        sets: &[cu(
            r"Software\Policies\Microsoft\Windows\CloudContent",
            "DisableSpotlightCollectionOnDesktop",
            1,
        )],
    },
    Tweak {
        id: "edge_ads",
        group: "ads",
        admin: true,
        restart: false,
        sets: &[
            lm(EDGE, "NewTabPageContentEnabled", 0),
            lm(EDGE, "NewTabPageHideDefaultTopSites", 1),
            lm(EDGE, "EdgeShoppingAssistantEnabled", 0),
            lm(EDGE, "TabServicesEnabled", 0),
            lm(EDGE, "AlternateErrorPagesEnabled", 0),
            lm(EDGE, "UserFeedbackAllowed", 0),
            lm(EDGE, "ShowRecommendationsEnabled", 0),
            lm(EDGE, "WalletDonationEnabled", 0),
            lm(EDGE, "HideFirstRunExperience", 1),
            lm(EDGE, "ShowMicrosoftRewards", 0),
            lm(EDGE, "DefaultBrowserSettingEnabled", 0),
            lm(EDGE, "DefaultBrowserSettingsCampaignEnabled", 0),
            lm(EDGE, "SpotlightExperiencesAndRecommendationsEnabled", 0),
            lm(EDGE, "ShowAcrobatSubscriptionButton", 0),
        ],
    },
    Tweak {
        id: "device_auto_apps",
        group: "ads",
        admin: true,
        restart: true,
        sets: &[
            lm(
                r"SOFTWARE\Policies\Microsoft\Windows\Device Metadata",
                "PreventDeviceMetadataFromNetwork",
                1,
            ),
            lm(
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Device Installer",
                "DisableCoInstallers",
                1,
            ),
            lm(
                r"SYSTEM\CurrentControlSet\Control\Session Manager",
                "DisableWpbtExecution",
                1,
            ),
        ],
    },
    // ---- AI
    Tweak {
        id: "copilot",
        group: "ai",
        admin: false,
        restart: true,
        sets: &[
            cu(ADV, "ShowCopilotButton", 0),
            cu(
                r"Software\Policies\Microsoft\Windows\WindowsCopilot",
                "TurnOffWindowsCopilot",
                1,
            ),
            cu(ADV, "CopilotPWAPin", 0),
            cu(ADV, "TaskbarCompanion", 0),
            cu(ADV, "ShowCopilotNudges", 0),
        ],
    },
    Tweak {
        id: "recall",
        group: "ai",
        admin: true,
        restart: true,
        sets: &[
            cu(AI_POL, "DisableAIDataAnalysis", 1),
            lm(AI_POL_LM, "DisableAIDataAnalysis", 1),
            lm(AI_POL_LM, "AllowRecallEnablement", 0),
            lm(AI_POL_LM, "TurnOffSavingSnapshots", 1),
            cu(AI_POL, "DisableClickToDo", 1),
            lm(AI_POL_LM, "DisableClickToDo", 1),
            cu(ADV, "RecallPin", 0),
        ],
    },
    // ---- Explorer and taskbar
    Tweak {
        id: "file_extensions",
        group: "explorer",
        admin: false,
        restart: false,
        sets: &[cu(ADV, "HideFileExt", 0)],
    },
    Tweak {
        id: "hidden_files",
        group: "explorer",
        admin: false,
        restart: false,
        sets: &[cu(ADV, "Hidden", 1)],
    },
    Tweak {
        id: "classic_menu",
        group: "explorer",
        admin: false,
        restart: true,
        sets: &[
            Set {
                hive: Hive::Cu,
                key: r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32",
                name: "",
                on: On::Str(""),
                off: Off::RemoveKey(CLASSIC_A),
            },
            Set {
                hive: Hive::Cu,
                key: r"Software\Classes\CLSID\{51668040-5e31-4023-bbe3-149163bd80f1}\InprocServer32",
                name: "",
                on: On::Str(""),
                off: Off::RemoveKey(CLASSIC_B),
            },
        ],
    },
    Tweak {
        id: "taskview_button",
        group: "explorer",
        admin: false,
        restart: false,
        sets: &[cu(ADV, "ShowTaskViewButton", 0)],
    },
    Tweak {
        id: "chat_button",
        group: "explorer",
        admin: false,
        restart: false,
        sets: &[cu(ADV, "TaskbarMn", 0)],
    },
    Tweak {
        id: "fast_startup",
        group: "explorer",
        admin: true,
        restart: true,
        sets: &[lm(
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Power",
            "HiberbootEnabled",
            0,
        )],
    },
];

pub fn all() -> &'static [Tweak] {
    TWEAKS
}

// ---------------------------------------------------------------- registry access

/// A value as found in the registry.
#[derive(Clone, PartialEq, Debug)]
enum Cur {
    D(u32),
    S(String),
}

fn root(h: Hive) -> RegKey {
    RegKey::predef(match h {
        Hive::Lm => HKEY_LOCAL_MACHINE,
        Hive::Cu => HKEY_CURRENT_USER,
    })
}

fn read(s: &Set) -> Option<Cur> {
    let k = root(s.hive).open_subkey_with_flags(s.key, KEY_READ).ok()?;
    k.get_value::<u32, _>(s.name)
        .map(Cur::D)
        .or_else(|_| k.get_value::<String, _>(s.name).map(Cur::S))
        .ok()
}

fn is_on_state(s: &Set, cur: &Option<Cur>) -> bool {
    match (s.on, cur) {
        (On::Dword(v), Some(Cur::D(c))) => v == *c,
        (On::Str(v), Some(Cur::S(c))) => v == c,
        _ => false,
    }
}

fn write(s: &Set, v: &Cur) -> Result<(), String> {
    let (k, _) = root(s.hive)
        .create_subkey_with_flags(s.key, KEY_WRITE)
        .map_err(|e| e.to_string())?;
    match v {
        Cur::D(d) => k.set_value(s.name, d),
        Cur::S(t) => k.set_value(s.name, t),
    }
    .map_err(|e| e.to_string())
}

fn remove_value(s: &Set) -> Result<(), String> {
    match root(s.hive).open_subkey_with_flags(s.key, KEY_WRITE) {
        Ok(k) => match k.delete_value(s.name) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// Removes the key a tweak created, then its parents up to `top`, but only while they are empty.
/// Keys another program added next to ours are left alone.
fn remove_key(h: Hive, from: &str, top: &str) -> Result<(), String> {
    let mut path = from.to_string();
    loop {
        match root(h).open_subkey(&path) {
            Ok(k) if k.enum_keys().next().is_some() => return Ok(()), // someone else's subkey is here
            Ok(_) => match root(h).delete_subkey(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.to_string()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        if path.eq_ignore_ascii_case(top) {
            return Ok(());
        }
        match path.rfind('\\') {
            Some(i) if path.len() > top.len() => path.truncate(i),
            _ => return Ok(()),
        }
    }
}

/// Puts one value back the way it was: the saved value, or "absent" if there was none.
fn restore(s: &Set, prev: &Option<Cur>) -> Result<(), String> {
    match prev {
        Some(v) => write(s, v),
        None => match s.off {
            Off::RemoveKey(p) => remove_key(s.hive, s.key, p),
            _ => remove_value(s),
        },
    }
}

/// With no saved copy: go to the Windows default.
fn to_default(s: &Set) -> Result<(), String> {
    match s.off {
        Off::Delete => remove_value(s),
        Off::Dword(d) => write(s, &Cur::D(d)),
        Off::RemoveKey(p) => remove_key(s.hive, s.key, p),
    }
}

// ---------------------------------------------------------------- saved originals

fn store_path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("swish")
        .join("tweaks.json")
}

type Saved = serde_json::Map<String, serde_json::Value>;

fn load_saved(path: &Path) -> Saved {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn save_saved(path: &Path, m: &Saved) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(
        &tmp,
        serde_json::to_string_pretty(m).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn to_json(c: &Option<Cur>) -> serde_json::Value {
    match c {
        None => serde_json::Value::Null,
        Some(Cur::D(d)) => serde_json::json!(d),
        Some(Cur::S(s)) => serde_json::json!(s),
    }
}

fn from_json(v: &serde_json::Value) -> Option<Cur> {
    match v {
        serde_json::Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()).map(Cur::D),
        serde_json::Value::String(s) => Some(Cur::S(s.clone())),
        _ => None,
    }
}

// ---------------------------------------------------------------- the operations

/// True when every value of the tweak is set.
pub fn is_on(t: &Tweak) -> bool {
    t.sets.iter().all(|s| is_on_state(s, &read(s)))
}

/// Turns a tweak on or off. Everything it changed is undone if one write fails.
pub fn set(t: &Tweak, on: bool) -> Result<(), String> {
    run(t, on, &store_path(), crate::sys::is_admin())
}

fn run(t: &Tweak, on: bool, saved_at: &Path, admin: bool) -> Result<(), String> {
    if t.admin && !admin {
        return Err("needs administrator rights".into());
    }
    let mut saved = load_saved(saved_at);
    if on {
        if is_on(t) {
            return Ok(());
        }
        let prev: Vec<Option<Cur>> = t.sets.iter().map(read).collect();
        for (i, s) in t.sets.iter().enumerate() {
            let v = match s.on {
                On::Dword(d) => Cur::D(d),
                On::Str(x) => Cur::S(x.to_string()),
            };
            if let Err(e) = write(s, &v) {
                for (s, p) in t.sets[..i].iter().zip(&prev) {
                    let _ = restore(s, p);
                }
                return Err(e);
            }
        }
        // keep the first copy: an earlier one is the real original
        if !saved.contains_key(t.id) {
            saved.insert(t.id.to_string(), prev.iter().map(to_json).collect());
            if let Err(e) = save_saved(saved_at, &saved) {
                for (s, p) in t.sets.iter().zip(&prev) {
                    let _ = restore(s, p);
                }
                return Err(format!("could not save the old values: {e}"));
            }
        }
        return Ok(());
    }
    let prev: Option<Vec<Option<Cur>>> = saved
        .get(t.id)
        .and_then(|v| v.as_array())
        .filter(|a| a.len() == t.sets.len())
        .map(|a| a.iter().map(from_json).collect());
    let mut first_err = None;
    for (i, s) in t.sets.iter().enumerate() {
        let r = match &prev {
            Some(p) => restore(s, &p[i]),
            None => to_default(s),
        };
        if let Err(e) = r {
            first_err.get_or_insert(e);
        }
    }
    if let Some(e) = first_err {
        return Err(e);
    }
    if saved.remove(t.id).is_some() {
        save_saved(saved_at, &saved)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = r"Software\SwishTweakTest";

    static SCRATCH: Tweak = Tweak {
        id: "scratch",
        group: "test",
        admin: false,
        restart: false,
        sets: &[
            Set {
                hive: Hive::Cu,
                key: r"Software\SwishTweakTest\A",
                name: "fresh",
                on: On::Dword(1),
                off: Off::Delete,
            },
            Set {
                hive: Hive::Cu,
                key: r"Software\SwishTweakTest\A",
                name: "mine",
                on: On::Dword(0),
                off: Off::Delete,
            },
            Set {
                hive: Hive::Cu,
                key: r"Software\SwishTweakTest\Menu\InprocServer32",
                name: "",
                on: On::Str(""),
                off: Off::RemoveKey(r"Software\SwishTweakTest\Menu"),
            },
        ],
    };

    /// Both tests below use the same scratch key, so they must not run at the same time.
    static SCRATCH_KEY: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn clean() {
        let _ = root(Hive::Cu).delete_subkey_all(KEY);
    }

    /// Runs on a scratch key under HKEY_CURRENT_USER only; the real tweaks are never applied by tests.
    #[test]
    fn a_tweak_restores_what_the_user_had() {
        let _g = SCRATCH_KEY.lock().unwrap_or_else(|e| e.into_inner());
        clean();
        let (k, _) = root(Hive::Cu).create_subkey(format!(r"{KEY}\A")).unwrap();
        k.set_value("mine", &7u32).unwrap(); // a value the user set by hand
        let rec = std::env::temp_dir().join("swish_tweak_test.json");
        let _ = std::fs::remove_file(&rec);

        run(&SCRATCH, true, &rec, false).unwrap();
        assert!(is_on(&SCRATCH));
        assert_eq!(read(&SCRATCH.sets[1]), Some(Cur::D(0)));
        run(&SCRATCH, true, &rec, false).unwrap(); // a second "on" changes nothing and keeps the original copy

        run(&SCRATCH, false, &rec, false).unwrap();
        assert!(!is_on(&SCRATCH));
        assert_eq!(
            read(&SCRATCH.sets[0]),
            None,
            "a value that did not exist is gone again"
        );
        assert_eq!(
            read(&SCRATCH.sets[1]),
            Some(Cur::D(7)),
            "the user's own value is back"
        );
        assert!(
            !key_exists(r"Software\SwishTweakTest\Menu"),
            "the key we created is removed"
        );
        assert!(load_saved(&rec).is_empty());
        clean();
        let _ = std::fs::remove_file(&rec);
    }

    #[test]
    fn turning_a_tweak_off_keeps_keys_it_did_not_create() {
        let _g = SCRATCH_KEY.lock().unwrap_or_else(|e| e.into_inner());
        clean();
        let rec = std::env::temp_dir().join("swish_tweak_test3.json");
        let _ = std::fs::remove_file(&rec);
        run(&SCRATCH, true, &rec, false).unwrap();
        // another program adds its own key next to ours
        root(Hive::Cu)
            .create_subkey(format!(r"{KEY}\Menu\Foreign"))
            .unwrap();
        run(&SCRATCH, false, &rec, false).unwrap();
        assert!(!key_exists(r"Software\SwishTweakTest\Menu\InprocServer32"));
        assert!(
            key_exists(r"Software\SwishTweakTest\Menu\Foreign"),
            "the other program's key survives"
        );
        clean();
        let _ = std::fs::remove_file(&rec);
    }

    fn key_exists(p: &str) -> bool {
        root(Hive::Cu).open_subkey(p).is_ok()
    }

    #[test]
    fn admin_tweaks_do_nothing_without_admin_rights() {
        let t = all().iter().find(|t| t.id == "telemetry").unwrap();
        let rec = std::env::temp_dir().join("swish_tweak_test2.json");
        assert!(run(t, true, &rec, false).is_err());
        assert!(run(t, false, &rec, false).is_err());
        assert!(!rec.exists());
    }

    #[test]
    fn a_failed_write_undoes_the_ones_before_it() {
        if crate::sys::is_admin() {
            return; // this test relies on HKEY_LOCAL_MACHINE being read-only
        }
        let _ = root(Hive::Cu).delete_subkey_all(r"Software\SwishTweakHalf");
        static HALF: Tweak = Tweak {
            id: "half",
            group: "test",
            admin: false, // lets the call through so the HKLM write itself fails
            restart: false,
            sets: &[
                Set {
                    hive: Hive::Cu,
                    key: r"Software\SwishTweakHalf\B",
                    name: "x",
                    on: On::Dword(1),
                    off: Off::Delete,
                },
                Set {
                    hive: Hive::Lm,
                    key: r"SOFTWARE\SwishTweakTest",
                    name: "y",
                    on: On::Dword(1),
                    off: Off::Delete,
                },
            ],
        };
        let rec = std::env::temp_dir().join("swish_tweak_test3.json");
        assert!(run(&HALF, true, &rec, false).is_err());
        assert_eq!(read(&HALF.sets[0]), None, "the first write was undone");
        let _ = root(Hive::Cu).delete_subkey_all(r"Software\SwishTweakHalf");
    }

    #[test]
    fn every_tweak_is_well_formed() {
        let mut ids = std::collections::HashSet::new();
        for t in all() {
            assert!(ids.insert(t.id), "duplicate id {}", t.id);
            assert!(!t.sets.is_empty());
            // a tweak that writes under HKLM must say so, or the UI would offer it to non-admins
            assert_eq!(
                t.admin,
                t.sets.iter().any(|s| s.hive == Hive::Lm),
                "{}",
                t.id
            );
            for s in t.sets {
                assert!(!s.key.is_empty() && !s.key.starts_with('\\'), "{}", t.id);
                if let Off::RemoveKey(p) = s.off {
                    assert!(
                        s.key.starts_with(p) && p.matches('\\').count() >= 2,
                        "{}: removing {p} is too broad",
                        t.id
                    );
                }
                // service tweaks must always have a way back to a real start type
                if s.key.contains("Services") {
                    assert!(matches!(s.off, Off::Dword(d) if d < 4), "{}", t.id);
                }
            }
        }
    }
}
