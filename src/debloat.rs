//! Store apps most people never use, from the Win11Debloat project (MIT, see NOTICE.md),
//! and the list of apps that Swish will never remove.

const CATALOG: &str = include_str!("../data/win11debloat_apps.json");

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rec {
    /// Nothing breaks without it.
    Safe,
    /// Many people use it: off by default.
    Optional,
    /// Windows or other apps may need it: Swish does not remove these.
    Unsafe,
}

pub struct Entry {
    /// Package names, lower case. Some apps ship under more than one name.
    pub ids: Vec<String>,
    pub rec: Rec,
    pub selected_by_default: bool,
}

/// Apps that must stay, whatever the list says: the Store itself, the app installer (winget)
/// and Windows Security.
const ALWAYS_KEEP: [&str; 4] = [
    "microsoft.windowsstore",
    "microsoft.storepurchaseapp",
    "microsoft.desktopappinstaller",
    "microsoft.sechealthui",
];

fn parse(text: &str) -> Vec<Entry> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))
    else {
        return vec![];
    };
    v["Apps"]
        .as_array()
        .map(|a| a.iter().filter_map(entry).collect())
        .unwrap_or_default()
}

fn entry(a: &serde_json::Value) -> Option<Entry> {
    if a["RemovalMethod"].as_str() != Some("Appx") {
        return None; // winget packages are not Store packages of this PC
    }
    let ids: Vec<String> = match &a["AppId"] {
        serde_json::Value::String(s) => vec![s.to_lowercase()],
        serde_json::Value::Array(l) => l
            .iter()
            .filter_map(|s| s.as_str().map(str::to_lowercase))
            .collect(),
        _ => return None,
    };
    let rec = match a["Recommendation"].as_str()? {
        "safe" => Rec::Safe,
        "optional" => Rec::Optional,
        _ => Rec::Unsafe, // an unknown label is treated as the most careful one
    };
    (!ids.is_empty()).then(|| Entry {
        ids,
        rec,
        selected_by_default: a["SelectedByDefault"].as_bool().unwrap_or(false),
    })
}

fn catalog() -> &'static [Entry] {
    static C: std::sync::OnceLock<Vec<Entry>> = std::sync::OnceLock::new();
    C.get_or_init(|| parse(CATALOG))
}

/// Preinstalled Microsoft apps that hold none of the user's data. Only these are rated "safe" and
/// ticked by "Select recommended". Everything else the list calls safe (notes, to-do lists, games,
/// music and video apps, Teams...) may hold notes, downloads or saved progress, so it is shown as
/// optional and never ticked for the user.
const PLAIN_BLOAT: [&str; 25] = [
    "microsoft.3dbuilder",
    "microsoft.549981c3f5f10",
    "microsoft.bingfinance",
    "microsoft.bingfoodanddrink",
    "microsoft.binghealthandfitness",
    "microsoft.bingnews",
    "microsoft.bingsports",
    "microsoft.bingtranslator",
    "microsoft.bingtravel",
    "microsoft.bingweather",
    "microsoft.windows.aihub",
    "microsoft.pcmanager",
    "microsoft.microsoftpcmanager",
    "microsoft.getstarted",
    "microsoft.messaging",
    "microsoft.microsoft3dviewer",
    "microsoft.microsoftofficehub",
    "microsoft.microsoftsolitairecollection",
    "microsoft.mixedreality.portal",
    "microsoft.networkspeedtest",
    "microsoft.print3d",
    "microsoft.oneconnect",
    "microsoft.windowsfeedbackhub",
    "microsoft.xboxapp",
    "microsoft.zunevideo",
];

/// How the list rates an installed app, and whether it is ticked by default.
pub fn rating(app_id: &str) -> Option<(Rec, bool)> {
    let id = app_id.to_lowercase();
    let (rec, default) = catalog()
        .iter()
        .find(|e| e.ids.contains(&id))
        .map(|e| (e.rec, e.selected_by_default))?;
    if rec == Rec::Safe && !PLAIN_BLOAT.contains(&id.as_str()) {
        return Some((Rec::Optional, false));
    }
    Some((rec, default))
}

/// True for apps Swish refuses to remove.
pub fn is_protected(app_id: &str) -> bool {
    let id = app_id.to_lowercase();
    ALWAYS_KEEP.contains(&id.as_str()) || rating(&id).is_some_and(|(r, _)| r == Rec::Unsafe)
}

/// A readable name for a package name: "Microsoft.BingWeather" becomes "Bing Weather".
pub fn title(app_id: &str) -> String {
    const NAMES: [(&str, &str); 12] = [
        ("microsoft.549981c3f5f10", "Cortana"),
        ("microsoft.windowsstore", "Microsoft Store"),
        ("microsoft.yourphone", "Phone Link"),
        ("microsoft.microsoftofficehub", "Microsoft 365 (Office)"),
        ("microsoft.zunemusic", "Media Player"),
        ("microsoft.zunevideo", "Films & TV"),
        ("microsoft.getstarted", "Tips"),
        ("microsoft.windowscommunicationsapps", "Mail and Calendar"),
        ("microsoft.people", "People"),
        (
            "microsoft.microsoftsolitairecollection",
            "Solitaire Collection",
        ),
        ("microsoft.screensketch", "Snipping Tool"),
        ("microsoft.windowsnotepad", "Notepad"),
    ];
    let id = app_id.to_lowercase();
    if let Some((_, n)) = NAMES.iter().find(|(k, _)| *k == id) {
        return n.to_string();
    }
    // drop the publisher part ("Microsoft.", "MicrosoftCorporationII.", "5319275A.")
    let rest = app_id
        .split_once('.')
        .map(|(_, r)| r)
        .filter(|r| !r.is_empty())
        .unwrap_or(app_id);
    let mut out = String::new();
    let mut prev: Option<char> = None;
    for c in rest.chars() {
        match c {
            '.' | '_' => out.push(' '),
            c if c.is_uppercase()
                && prev.is_some_and(|p| p.is_lowercase() || p.is_ascii_digit()) =>
            {
                out.push(' ');
                out.push(c);
            }
            c => out.push(c),
        }
        prev = Some(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_list_parses_and_rates_apps() {
        assert!(catalog().len() > 100, "{}", catalog().len());
        assert_eq!(rating("Microsoft.BingWeather"), Some((Rec::Safe, true)));
        assert_eq!(
            rating("microsoft.windowscalculator").map(|r| r.0),
            Some(Rec::Optional)
        );
        assert_eq!(rating("Contoso.Unknown"), None);
    }

    #[test]
    fn apps_that_may_hold_user_data_are_never_recommended() {
        for id in [
            "Microsoft.MicrosoftStickyNotes",
            "Microsoft.Todos",
            "Microsoft.Office.OneNote",
            "SpotifyAB.SpotifyMusic",
            "4DF9E0F8.Netflix",
            "king.com.CandyCrushSaga",
            "MSTeams",
            "Asphalt8Airborne",
        ] {
            assert_eq!(rating(id), Some((Rec::Optional, false)), "{id}");
        }
        // every app that is ticked by default is on the plain-bloat list, and the list names real catalog entries
        for e in catalog()
            .iter()
            .filter(|e| e.rec == Rec::Safe && e.selected_by_default)
        {
            let r = rating(&e.ids[0]).unwrap();
            assert_eq!(
                r.0 == Rec::Safe,
                PLAIN_BLOAT.contains(&e.ids[0].as_str())
                    || e.ids.iter().any(|i| PLAIN_BLOAT.contains(&i.as_str())),
                "{:?}",
                e.ids
            );
        }
        for id in PLAIN_BLOAT {
            assert!(
                catalog().iter().any(|e| e.ids.iter().any(|i| i == id)),
                "{id} is not in the catalog"
            );
        }
    }

    #[test]
    fn essential_apps_are_protected() {
        assert!(is_protected("Microsoft.WindowsStore"));
        assert!(is_protected("Microsoft.DesktopAppInstaller"));
        assert!(is_protected("Microsoft.SecHealthUI"));
        assert!(
            is_protected("Microsoft.XboxIdentityProvider"),
            "rated unsafe in the list"
        );
        assert!(!is_protected("Microsoft.BingWeather"));
        assert!(!is_protected("Contoso.Unknown"));
    }

    #[test]
    fn titles_are_readable() {
        assert_eq!(title("Microsoft.BingWeather"), "Bing Weather");
        assert_eq!(title("Microsoft.Windows.Photos"), "Windows Photos");
        assert_eq!(title("Microsoft.549981C3F5F10"), "Cortana");
        assert_eq!(title("MicrosoftCorporationII.QuickAssist"), "Quick Assist");
    }

    #[test]
    fn a_broken_list_removes_nothing() {
        assert!(parse("not json").is_empty());
        assert!(
            parse(r#"{"Apps":[{"AppId":"X.Y","Recommendation":"weird","RemovalMethod":"Appx"}]}"#)
                [0]
            .rec == Rec::Unsafe
        );
    }
}
