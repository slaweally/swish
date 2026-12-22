//! Look of the window: fonts, colors and a few small widgets.
use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, RichText, Sense, TextStyle, Ui,
    vec2,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

static DARK: AtomicBool = AtomicBool::new(true);

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

/// The colour for the current mode: first value in dark mode, second in light mode.
macro_rules! palette {
    ($($name:ident = $dark:expr, $light:expr;)*) => {
        $(
            #[allow(non_snake_case)]
            pub fn $name() -> Color32 {
                if is_dark() { Color32::from_rgb($dark.0, $dark.1, $dark.2) } else { Color32::from_rgb($light.0, $light.1, $light.2) }
            }
        )*
    };
}

palette! {
    BG = (18, 21, 26), (244, 246, 250);
    PANEL = (24, 28, 35), (233, 237, 244);
    CARD = (31, 36, 45), (255, 255, 255);
    CARD_HOVER = (40, 47, 58), (238, 242, 248);
    STROKE = (52, 60, 73), (209, 216, 227);
    TEXT = (235, 240, 247), (27, 33, 43);
    DIM = (158, 169, 184), (92, 104, 122);
    ACCENT = (46, 194, 126), (18, 140, 86);
    ACCENT_DARK = (28, 120, 80), (186, 232, 208);
    WARN = (240, 166, 59), (182, 102, 8);
    DANGER = (239, 91, 91), (196, 44, 44);
}

/// How the user chose the look: "dark", "light" or "system" (follow Windows).
pub fn wants_dark(mode: &str, system_dark: bool) -> bool {
    match mode {
        "dark" => true,
        "light" => false,
        _ => system_dark,
    }
}

/// Whether Windows is set to dark mode for apps. Dark if it cannot be read.
pub fn system_is_dark() -> bool {
    use winreg::{RegKey, enums::*};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            KEY_READ,
        )
        .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
        .map(|v| v == 0)
        .unwrap_or(true)
}

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// Segoe UI is on every Windows 10/11 PC and covers Latin, Greek, Cyrillic, Arabic and Hebrew.
/// East-Asian fonts are added as fall-backs so those languages never show empty boxes.
fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    let dir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| r"C:\Windows".into())
        .join("Fonts");
    let mut load = |key: &str, files: &[&str]| -> bool {
        for file in files {
            if let Ok(bytes) = std::fs::read(dir.join(file)) {
                f.font_data
                    .insert(key.to_string(), Arc::new(FontData::from_owned(bytes)));
                return true;
            }
        }
        false
    };
    let regular = load("segoe", &["segoeui.ttf"]);
    let bold = load("segoe-semibold", &["seguisb.ttf", "segoeuib.ttf"]);
    let mono = load("consolas", &["consola.ttf"]);
    let fallbacks: Vec<&str> = [
        ("cjk-sc", &["msyh.ttc", "msyh.ttf"][..]),
        ("cjk-jp", &["YuGothR.ttc", "meiryo.ttc", "msgothic.ttc"][..]),
        ("cjk-kr", &["malgun.ttf"][..]),
        ("indic", &["Nirmala.ttc", "Nirmala.ttf"][..]),
    ]
    .into_iter()
    .filter_map(|(k, files)| load(k, files).then_some(k))
    .collect();
    let prop = f.families.entry(FontFamily::Proportional).or_default();
    if regular {
        prop.insert(0, "segoe".into());
    }
    prop.extend(fallbacks.iter().map(|s| s.to_string()));
    let strong = if bold {
        "segoe-semibold"
    } else if regular {
        "segoe"
    } else {
        "Ubuntu-Light"
    };
    let mut semi = vec![strong.to_string()];
    semi.extend(fallbacks.iter().map(|s| s.to_string()));
    f.families.insert(semibold(), semi);
    if mono {
        f.families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "consolas".into());
    }
    f
}

/// Fonts and sizes: set once at start.
pub fn apply(ctx: &egui::Context, dark: bool) {
    ctx.set_fonts(fonts());
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(10.0, 8.0);
        s.spacing.button_padding = vec2(16.0, 8.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.icon_width = 20.0;
        s.spacing.icon_spacing = 8.0;
        s.text_styles = [
            (TextStyle::Heading, FontId::new(26.0, semibold())),
            (TextStyle::Body, FontId::new(15.5, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(15.5, semibold())),
            (
                TextStyle::Small,
                FontId::new(13.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(14.0, FontFamily::Monospace),
            ),
        ]
        .into();
    });
    set_mode(ctx, dark);
}

/// Switches every colour to the dark or the light set.
pub fn set_mode(ctx: &egui::Context, dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
    let theme = if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(if dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });
    let mut v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = BG();
    v.window_fill = CARD();
    v.extreme_bg_color = if dark {
        Color32::from_rgb(14, 16, 20)
    } else {
        Color32::from_rgb(250, 251, 253)
    };
    v.faint_bg_color = if dark {
        Color32::from_rgb(26, 30, 38)
    } else {
        Color32::from_rgb(240, 243, 248)
    };
    v.override_text_color = Some(TEXT());
    v.hyperlink_color = ACCENT();
    v.selection.bg_fill = ACCENT_DARK();
    v.selection.stroke = egui::Stroke::new(1.0, ACCENT());
    v.window_stroke = egui::Stroke::new(1.0, STROKE());
    v.window_corner_radius = 12.0.into();
    let r = egui::CornerRadius::same(8);
    for (w, fill) in [
        (&mut v.widgets.inactive, CARD()),
        (&mut v.widgets.hovered, CARD_HOVER()),
        (&mut v.widgets.active, ACCENT_DARK()),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.corner_radius = r;
        w.bg_stroke = egui::Stroke::new(1.0, STROKE());
        w.fg_stroke = egui::Stroke::new(1.0, TEXT());
    }
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, TEXT());
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, STROKE());
    ctx.set_visuals_of(theme, v);
}

/// Page title with a quieter line under it.
pub fn title(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(title).heading());
    if !subtitle.is_empty() {
        ui.label(RichText::new(subtitle).color(DIM()));
    }
    ui.add_space(8.0);
}

/// A rounded box that groups related content.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD())
        .stroke(egui::Stroke::new(1.0, STROKE()))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, add)
        .inner
}

pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).family(semibold())
}

pub fn dim(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(DIM())
}

/// The green main button.
pub fn primary(ui: &mut Ui, enabled: bool, text: &str) -> egui::Response {
    let on_accent = if is_dark() {
        Color32::from_rgb(8, 30, 20)
    } else {
        Color32::WHITE
    };
    let b = egui::Button::new(RichText::new(text).family(semibold()).color(if enabled {
        on_accent
    } else {
        DIM()
    }))
    .fill(if enabled { ACCENT() } else { CARD() })
    .corner_radius(8.0)
    .min_size(vec2(0.0, 36.0));
    ui.add_enabled(enabled, b)
}

pub fn secondary(ui: &mut Ui, enabled: bool, text: &str) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text)).min_size(vec2(0.0, 36.0)),
    )
}

/// Small coloured label such as "Good" or "MSI".
pub fn chip(ui: &mut Ui, text: &str, color: Color32) {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_string(), FontId::new(12.5, semibold()), color);
    let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(14.0, 6.0), Sense::hover());
    ui.painter().rect(
        rect,
        9.0,
        color.linear_multiply(0.18),
        egui::Stroke::new(1.0, color.linear_multiply(0.5)),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, color);
}

/// An on/off switch like the one in Windows settings. Returns true when it was clicked.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
    let clicked = resp.clicked();
    if clicked {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool(resp.id, *on);
    let track = Color32::from_rgb(70, 78, 92).lerp_to_gamma(ACCENT(), t);
    ui.painter().rect_filled(rect, 12.0, track);
    let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t);
    ui.painter()
        .circle_filled(egui::pos2(x, rect.center().y), 9.0, Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    clicked
}
