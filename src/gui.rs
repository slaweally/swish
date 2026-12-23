use crate::art::{self, Art, Clip};
use crate::clean::{self, Plan, Report};
use crate::debloat::{self, Rec};
use crate::deleter::{self, Locker, Outcome};
use crate::disks;
use crate::i18n::{self, t, t_or, tf};
use crate::junk::{self, Leftover, Level};
use crate::mascot;
use crate::registry::{self, Applied, Finding};
use crate::rules::{self, Cleaner};
use crate::settings::{self, Settings};
use crate::startup::{self, Entry, Kind as StartKind};
use crate::stats;
use crate::sysinfo;
use crate::theme::{
    self, ACCENT, BG, CARD, DANGER, DIM, PANEL, STROKE, WARN, card, chip, dim, primary, secondary,
    strong, toggle,
};
use crate::tweaks;
use crate::uninstall::{self, Kind, Program};
use crate::update::{self, Release, Stage};
use crate::util::fmt_size;
use crate::{closer, shell, sys};
use eframe::egui::{self, RichText};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};

fn options(title: &str, w: f32, h: f32) -> eframe::NativeOptions {
    // Some Vulkan drivers present a blank white window; DX12 ships with every supported Windows.
    if std::env::var_os("WGPU_BACKEND").is_none() {
        // SAFETY: called on the main thread before any other thread exists
        unsafe { std::env::set_var("WGPU_BACKEND", "dx12") };
    }
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([w, h])
            .with_min_inner_size([w.min(780.0), h.min(500.0)])
            .with_icon(icon()),
        ..Default::default()
    }
}

pub fn run() {
    let s = settings::load();
    i18n::set(&s.language);
    update::cleanup_after_update();
    if let Err(e) = eframe::run_native(
        "Swish",
        {
            // roomy on a big screen, still inside a small one
            let (aw, ah) = sys::work_area().unwrap_or((1366.0, 768.0));
            options(
                "Swish",
                (aw * 0.94).clamp(900.0, 1280.0),
                (ah * 0.94).clamp(600.0, 840.0),
            )
        },
        Box::new(|cc| Ok(Box::new(App::new(cc, s)))),
    ) {
        eprintln!("cannot open the window: {e}");
    }
}

/// The small window opened by the Explorer right-click entry.
pub fn run_deleter(path: PathBuf) {
    let s = settings::load();
    i18n::set(&s.language);
    let _ = eframe::run_native(
        "Swish - Deleter",
        options("Swish - Deleter", 640.0, 460.0),
        Box::new(|cc| Ok(Box::new(DeleterApp::new(cc, path)))),
    );
}

/// The mascot head on a green disc (assets/mascot/icon.png).
fn icon() -> egui::IconData {
    egui::IconData {
        rgba: mascot::icon_rgba(64),
        width: 64,
        height: 64,
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Dashboard,
    Cleaner,
    DiskMap,
    Registry,
    Uninstall,
    Startup,
    Tweaks,
    Settings,
}

/// The two lists on the uninstall page.
#[derive(PartialEq, Clone, Copy)]
enum UTab {
    Programs,
    Store,
}

/// One uninstalled program and its leftovers with a tick box each.
type LeftGroup = (String, Vec<(bool, Leftover)>);

struct BatchResult {
    name: String,
    error: Option<String>,
    left: Vec<Leftover>,
}

/// What a background job hands back.
enum Done {
    Scan(Plan),
    Clean(Report),
    RegScan(Vec<Finding>),
    RegFix(Applied),
    Startup(Vec<Entry>),
    Store(Vec<Program>),
    Batch(Vec<BatchResult>),
    Removed(junk::Removed),
    Languages(Result<usize, String>),
    /// Programs still running after a close request, and where the closed ones lived.
    Closed(Vec<String>, Vec<PathBuf>),
    Memory(crate::memory::Freed),
    DiskMap(crate::diskmap::Result),
}

/// What a page shows next to its title.
#[derive(Clone, Copy)]
enum Head {
    Pose(&'static str),
    Clip(Clip),
}

struct Job {
    rx: Receiver<Done>,
    status: Arc<Mutex<String>>,
}

enum Ask {
    Clean,
    RegFix,
    Uninstall,
    Debloat,
    CloseApps,
    ForceClose,
}

enum UpdMsg {
    Checked(Result<Option<Release>, String>, bool),
    Installed(Result<(), String>),
}

enum Upd {
    Idle,
    Available(Release),
    Installing,
    Failed(String),
}

struct App {
    page: Page,
    admin: bool,
    settings: Settings,
    job: Option<Job>,
    ask: Option<Ask>,
    /// The user ticked "I understand" for risky options in the clean confirmation.
    confirm_risky: bool,
    /// Programs offered in the "close and clean" dialog, each with its tick.
    close_pick: Vec<(String, bool)>,
    /// Programs that did not close politely.
    force_list: Vec<String>,
    /// Where the programs we closed lived, to open them again.
    closed_paths: Vec<PathBuf>,
    /// Scan again as soon as the current job is done.
    pending_scan: bool,
    /// Disk map: folder to scan, last result, tab (false = folders) and the live progress counters.
    dm_root: String,
    dm_result: Option<Arc<crate::diskmap::Result>>,
    dm_files_tab: bool,
    dm_seen: Arc<std::sync::atomic::AtomicU64>,
    message: String,

    cleaners: Arc<Vec<Cleaner>>,
    sel: HashSet<String>,
    plan: Option<Arc<Plan>>,

    reg: Vec<(bool, Finding)>,
    reg_scanned: bool,

    programs: Vec<Program>,
    store_loading: bool,
    filter: String,
    picked: HashSet<String>,
    silent: bool,
    lefts: Option<Vec<LeftGroup>>,
    utab: UTab,
    reload_store: bool,
    icons: HashMap<String, Option<egui::TextureHandle>>,

    tweak_on: Vec<bool>,
    bloat_picked: HashSet<String>,
    bloat_optional: bool,

    startup: Vec<Entry>,
    startup_loading: bool,

    langs: Vec<i18n::Info>,
    custom_input: String,

    side_rx: Receiver<Done>,
    side_tx: mpsc::Sender<Done>,
    upd: Upd,
    upd_rx: Receiver<UpdMsg>,
    upd_tx: mpsc::Sender<UpdMsg>,
    upd_progress: Arc<Mutex<(Stage, f32)>>,
    upd_status: String,

    stats: stats::Stats,
    disks: Vec<disks::Disk>,
    disks_at: std::time::Instant,
    dash_at: std::time::Instant,
    sys_dark: bool,
    sys_at: std::time::Instant,
    celebrate: bool,
    celebrate_until: f64,
    art: Art,
    welcome: bool,
    specs: sysinfo::Specs,
    sampler: sysinfo::Sampler,
    live: sysinfo::Live,
    live_at: std::time::Instant,
}

fn key(p: &Program) -> String {
    format!("{}\u{0}{}", p.name, p.version)
}

impl App {
    fn new(cc: &eframe::CreationContext, settings: Settings) -> Self {
        let sys_dark = theme::system_is_dark();
        theme::apply(&cc.egui_ctx, theme::wants_dark(&settings.theme, sys_dark));
        let welcome = !settings.welcomed;
        let (upd_tx, upd_rx) = mpsc::channel();
        let (side_tx, side_rx) = mpsc::channel();
        let mut app = Self {
            page: Page::Dashboard,
            admin: sys::is_admin(),
            settings,
            job: None,
            ask: None,
            confirm_risky: false,
            close_pick: vec![],
            force_list: vec![],
            closed_paths: vec![],
            pending_scan: false,
            dm_root: std::env::var("SystemDrive")
                .map(|d| format!("{d}\\"))
                .unwrap_or_else(|_| "C:\\".into()),
            dm_result: None,
            dm_files_tab: false,
            dm_seen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            message: String::new(),
            cleaners: Arc::new(vec![]),
            sel: HashSet::new(),
            plan: None,
            reg: vec![],
            reg_scanned: false,
            programs: uninstall::list_all(),
            store_loading: true,
            filter: String::new(),
            picked: HashSet::new(),
            silent: false,
            lefts: None,
            utab: UTab::Programs,
            reload_store: false,
            icons: HashMap::new(),
            tweak_on: tweaks::all().iter().map(tweaks::is_on).collect(),
            bloat_picked: HashSet::new(),
            bloat_optional: false,
            startup: vec![],
            startup_loading: false,
            langs: i18n::available(),
            custom_input: String::new(),
            side_rx,
            side_tx,
            upd: Upd::Idle,
            upd_rx,
            upd_tx,
            upd_progress: Arc::new(Mutex::new((Stage::Downloading, 0.0))),
            upd_status: String::new(),
            stats: stats::load(),
            disks: disks::list(),
            disks_at: std::time::Instant::now(),
            dash_at: std::time::Instant::now(),
            sys_dark,
            sys_at: std::time::Instant::now(),
            celebrate: false,
            celebrate_until: 0.0,
            art: Art::new(),
            specs: sysinfo::specs(),
            sampler: sysinfo::Sampler::default(),
            live: sysinfo::Live::default(),
            live_at: std::time::Instant::now() - std::time::Duration::from_secs(5),
            welcome,
        };
        app.rebuild_cleaners();
        // lets automated screenshots open a page directly
        match std::env::var("SWISH_PAGE").as_deref() {
            Ok("cleaner") => app.page = Page::Cleaner,
            Ok("registry") => app.page = Page::Registry,
            Ok("uninstall") => app.page = Page::Uninstall,
            Ok("startup") => {
                app.page = Page::Startup;
                app.load_startup(&cc.egui_ctx);
            }
            Ok("tweaks") => app.page = Page::Tweaks,
            Ok("store") => {
                app.page = Page::Uninstall;
                app.utab = UTab::Store;
            }
            Ok("settings") => app.page = Page::Settings,
            _ => {}
        }
        app.sel = clean::selection(&app.cleaners, false);
        if std::env::var_os("SWISH_ANALYZE").is_some() {
            let (cl, sel) = (app.cleaners.clone(), app.sel.clone());
            app.spawn(&cc.egui_ctx, move |p| Done::Scan(clean::scan(&cl, &sel, p)));
        }
        // Store apps take a second to list, so they arrive in the background
        app.spawn_side(&cc.egui_ctx, || Done::Store(uninstall::list_store()));
        if app.settings.check_updates {
            app.check_updates(&cc.egui_ctx, false);
        }
        app
    }

    /// "Cleaner: option" in the user's language for a result line id such as "system.tmp".
    fn group_name(&self, gid: &str) -> String {
        let (cid, oid) = gid.split_once('.').unwrap_or((gid, ""));
        let Some(c) = self.cleaners.iter().find(|c| c.id == cid) else {
            return gid.to_string();
        };
        let o = c.options.iter().find(|o| o.id == oid);
        format!(
            "{}: {}",
            t_or(&format!("rule.{cid}"), &c.label),
            o.map(|o| i18n::rule_label(gid, &o.label))
                .unwrap_or_default()
        )
    }

    fn group_is_risky(&self, gid: &str) -> bool {
        let (cid, oid) = gid.split_once('.').unwrap_or((gid, ""));
        self.cleaners
            .iter()
            .find(|c| c.id == cid)
            .and_then(|c| c.options.iter().find(|o| o.id == oid))
            .is_some_and(|o| o.risky)
    }

    fn rebuild_cleaners(&mut self) {
        let mut v = rules::load();
        v.extend(crate::discover::discovered());
        v.extend(rules::custom_cleaner(&self.settings.custom_folders));
        self.cleaners = Arc::new(v);
    }

    fn spawn(
        &mut self,
        ctx: &egui::Context,
        f: impl FnOnce(&dyn Fn(&str)) -> Done + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(t("common.working")));
        let st = status.clone();
        ctx.request_repaint(); // main thread; ui() then keeps polling
        std::thread::spawn(move || {
            let progress = move |s: &str| {
                if let Ok(mut g) = st.lock() {
                    *g = s.to_string();
                }
            };
            let _ = tx.send(f(&progress));
        });
        self.job = Some(Job { rx, status });
    }

    /// Slow loaders that run next to the main job without blocking it.
    fn spawn_side(&self, ctx: &egui::Context, f: impl FnOnce() -> Done + Send + 'static) {
        let tx = self.side_tx.clone();
        ctx.request_repaint(); // main thread; ui() then keeps polling
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
    }

    fn check_updates(&mut self, ctx: &egui::Context, manual: bool) {
        let tx = self.upd_tx.clone();
        ctx.request_repaint();
        std::thread::spawn(move || {
            let _ = tx.send(UpdMsg::Checked(update::check(), manual));
        });
    }

    fn start_install(&mut self, ctx: &egui::Context, rel: Release) {
        self.upd = Upd::Installing;
        let (tx, prog) = (self.upd_tx.clone(), self.upd_progress.clone());
        ctx.request_repaint();
        std::thread::spawn(move || {
            let r = update::install(&rel, &|stage, p| {
                if let Ok(mut g) = prog.lock() {
                    *g = (stage, p);
                }
            });
            let _ = tx.send(UpdMsg::Installed(r));
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(d) = self.job.as_ref().and_then(|j| j.rx.try_recv().ok()) {
            self.job = None;
            self.finish(d);
            if std::mem::take(&mut self.pending_scan) {
                self.start_scan(ctx);
            }
        }
        while let Ok(d) = self.side_rx.try_recv() {
            self.finish(d);
        }
        if std::mem::take(&mut self.reload_store) {
            self.store_loading = true;
            self.spawn_side(ctx, || Done::Store(uninstall::list_store()));
        }
        while let Ok(m) = self.upd_rx.try_recv() {
            match m {
                UpdMsg::Checked(Ok(Some(rel)), manual) => {
                    if manual || self.settings.skipped_version != rel.version {
                        self.upd = Upd::Available(rel);
                    }
                    self.upd_status.clear();
                }
                UpdMsg::Checked(Ok(None), true) => self.upd_status = t("settings.up_to_date"),
                UpdMsg::Checked(Err(e), true) => {
                    self.upd_status = tf("settings.check_failed", &[("err", &e)])
                }
                UpdMsg::Checked(..) => {} // a failed or empty automatic check stays silent
                UpdMsg::Installed(Ok(())) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                UpdMsg::Installed(Err(e)) => self.upd = Upd::Failed(e),
            }
        }
    }

    fn finish(&mut self, d: Done) {
        match d {
            Done::Scan(p) => {
                self.message = if p.is_empty() {
                    t("cleaner.nothing")
                } else {
                    tf("cleaner.found", &[("size", &fmt_size(p.total_size()))])
                };
                self.plan = Some(Arc::new(p));
            }
            Done::Clean(r) => {
                let files = self
                    .plan
                    .as_ref()
                    .map_or(0, |p| p.file_count())
                    .saturating_sub(r.failed);
                self.stats = stats::record(|s| {
                    s.freed_bytes += r.freed;
                    s.files_removed += files as u64;
                    s.registry_fixed += r.reg_ok as u64;
                });
                self.celebrate = r.freed > 0 || r.reg_ok > 0;
                let mut m = tf("cleaner.done", &[("size", &fmt_size(r.freed))]);
                if r.failed > 0 {
                    m += &format!(
                        " {}",
                        tf("cleaner.skipped_inuse", &[("n", &r.failed.to_string())])
                    );
                }
                if let Some(d) = r.backup {
                    m += &format!(
                        " {}",
                        tf("cleaner.backup", &[("path", &d.display().to_string())])
                    );
                }
                if r.db_count > 0 {
                    m += &format!(
                        " {}",
                        tf(
                            "cleaner.tidied",
                            &[
                                ("n", &r.db_count.to_string()),
                                ("size", &fmt_size(r.db_saved))
                            ]
                        )
                    );
                }
                if let Some(l) = &r.log {
                    m += &format!(
                        " {}",
                        tf("cleaner.log", &[("path", &l.display().to_string())])
                    );
                }
                m += &format!(" {}", t("cleaner.done_note"));
                self.message = m;
                self.plan = None;
            }
            Done::RegScan(v) => {
                self.message = tf("registry.found", &[("n", &v.len().to_string())]);
                self.reg = v.into_iter().map(|f| (true, f)).collect();
                self.reg_scanned = true;
            }
            Done::RegFix(a) => {
                self.stats = stats::record(|s| s.registry_fixed += a.ok as u64);
                self.celebrate = a.ok > 0;
                self.message = tf(
                    "registry.fixed",
                    &[
                        ("ok", &a.ok.to_string()),
                        ("bad", &a.bad.to_string()),
                        ("path", &a.dir.display().to_string()),
                    ],
                );
                self.reg.retain(|(_, f)| a.failed.contains(&f.show()));
            }
            Done::Startup(v) => {
                self.startup = v;
                self.startup_loading = false;
            }
            Done::Store(v) => {
                self.programs.retain(|p| p.kind != Kind::Store);
                self.programs.extend(v);
                self.programs.sort_by_key(|p| p.name.to_lowercase());
                self.store_loading = false;
            }
            Done::Batch(results) => {
                let gone = results.iter().filter(|r| r.error.is_none()).count() as u64;
                self.stats = stats::record(|s| s.programs_removed += gone);
                self.refresh_programs();
                self.picked.clear();
                self.bloat_picked.clear();
                self.reload_store = true; // removed Store apps must leave the list
                let errors: Vec<String> = results
                    .iter()
                    .filter_map(|r| {
                        r.error
                            .as_ref()
                            .map(|e| tf("uninstall.failed", &[("name", &r.name), ("err", e)]))
                    })
                    .collect();
                let left: Vec<_> = results
                    .into_iter()
                    .filter(|r| !r.left.is_empty())
                    .map(|r| {
                        (
                            r.name,
                            r.left
                                .into_iter()
                                .map(|l| (l.recommended(), l))
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect();
                self.message = if errors.is_empty() {
                    t("uninstall.done")
                } else {
                    errors.join("  ")
                };
                if left.is_empty() {
                    self.message += &format!(" {}", t("left.none"));
                } else {
                    self.lefts = Some(left);
                }
            }
            Done::Removed(r) => {
                self.stats =
                    stats::record(|s| s.leftovers_removed += (r.folders_ok + r.reg.ok) as u64);
                self.message = tf(
                    "left.removed",
                    &[
                        ("folders", &r.folders_ok.to_string()),
                        ("keys", &r.reg.ok.to_string()),
                        ("skipped", &(r.folders_bad + r.reg.bad).to_string()),
                        ("path", &r.reg.dir.display().to_string()),
                    ],
                );
                self.lefts = None;
            }
            Done::DiskMap(r) => {
                self.message = String::new();
                self.dm_result = Some(Arc::new(r));
            }
            Done::Memory(f) => {
                // the number is measured; the note says what it means so nobody reads it as a speed-up
                self.message = tf(
                    "memory.done",
                    &[("n", &f.trimmed.to_string()), ("size", &fmt_size(f.bytes))],
                );
            }
            Done::Closed(left, paths) => {
                self.closed_paths.extend(paths);
                self.closed_paths.sort();
                self.closed_paths.dedup();
                if left.is_empty() {
                    self.force_list.clear();
                    self.pending_scan = true; // everything closed: look again, now the caches can be cleaned
                } else if self.ask.is_none() && self.force_list.is_empty() {
                    // some did not close by themselves: killing them is a separate, explicit decision
                    self.force_list = left;
                    self.ask = Some(Ask::ForceClose);
                } else {
                    self.force_list.clear();
                    self.message = tf("cleaner.close_failed", &[("apps", &left.join(", "))]);
                    self.pending_scan = true;
                }
            }
            Done::Languages(r) => {
                self.langs = i18n::available();
                self.message = match r {
                    Ok(n) => tf("settings.langs_downloaded", &[("n", &n.to_string())]),
                    Err(e) => tf("settings.lang_error", &[("err", &e)]),
                };
            }
        }
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        let (cl, sel) = (self.cleaners.clone(), self.sel.clone());
        self.message.clear();
        self.spawn(ctx, move |p| Done::Scan(clean::scan(&cl, &sel, p)));
    }

    fn refresh_programs(&mut self) {
        let store: Vec<Program> = self
            .programs
            .iter()
            .filter(|p| p.kind == Kind::Store)
            .cloned()
            .collect();
        self.programs = uninstall::list_all().into_iter().chain(store).collect();
        self.programs.sort_by_key(|p| p.name.to_lowercase());
    }

    fn save(&self) {
        self.settings.save();
    }

    // ---------------------------------------------------------------- dashboard

    fn dashboard_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let time = ctx.input(|i| i.time);
        if self.disks_at.elapsed().as_secs() >= 20 {
            self.disks = disks::list();
            self.disks_at = std::time::Instant::now();
        }
        if self.live_at.elapsed().as_millis() >= 1500 {
            self.live = self.sampler.sample();
            self.live_at = std::time::Instant::now();
        }
        let k = ease(self.dash_at.elapsed().as_secs_f32() / 1.3);
        let busy = self.job.is_some();
        let (mut scan, mut open_cleaner) = (false, false);
        let found = self
            .plan
            .as_ref()
            .filter(|p| !p.is_empty())
            .map(|p| fmt_size(p.total_size()));
        let head = self.art.still(&ctx, "head").cloned();
        // wide window: the PC card stands to the right; narrow window: it goes below
        let total = ui.available_width();
        let wide = total > 900.0;
        let right_w = 300.0;
        let left_w = if wide { total - right_w - 16.0 } else { total };
        egui::ScrollArea::vertical()
            .id_salt("dash")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_w, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(left_w);
                            ui.horizontal(|ui| {
                                self.hero_visual(ui, &ctx, time, 190.0);
                                ui.vertical(|ui| {
                                    ui.add_space(20.0);
                                    ui.label(RichText::new(t("dash.hello")).heading());
                                    let day = stats::days_since(self.stats.since) + 1;
                                    ui.label(dim(tf("dash.since", &[("days", &day.to_string())])));
                                    ui.add_space(8.0);
                                    match &found {
                                        Some(size) => ui.label(
                                            strong(tf("dash.hero_found", &[("size", size)]))
                                                .color(ACCENT()),
                                        ),
                                        None => {
                                            ui.add(egui::Label::new(t("dash.hero_ready")).wrap())
                                        }
                                    };
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        scan = primary(ui, !busy, &t("dash.scan")).clicked();
                                        if found.is_some() {
                                            open_cleaner =
                                                secondary(ui, !busy, &t("dash.open_cleaner"))
                                                    .clicked();
                                        }
                                    });
                                });
                            });
                            ui.add_space(6.0);
                            self.stat_cards(ui, left_w, k, time);
                            ui.add_space(2.0);
                            ui.label(RichText::new(t("dash.stats_note")).small().color(DIM()));
                            ui.add_space(10.0);
                            ui.label(strong(t("dash.disks")).size(17.0));
                            ui.add_space(4.0);
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::TOP).with_main_wrap(true),
                                |ui| {
                                    for d in &self.disks {
                                        disk_card(ui, d, head.as_ref(), k);
                                    }
                                },
                            );
                        },
                    );
                    if wide {
                        ui.allocate_ui_with_layout(
                            egui::vec2(right_w, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(right_w);
                                self.pc_card(ui, right_w);
                            },
                        );
                    }
                });
                if !wide {
                    ui.add_space(10.0);
                    self.pc_card(ui, total);
                }
            });
        if scan {
            self.page = Page::Cleaner;
            self.start_scan(&ctx);
        }
        if open_cleaner {
            self.page = Page::Cleaner;
        }
    }

    /// The animation at the top of the dashboard; after a clean-up the rabbit hops and cheers instead.
    fn hero_visual(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, time: f64, h: f32) {
        let left = (self.celebrate_until - time).max(0.0) as f32;
        let still =
            |art: &mut Art, ui: &mut egui::Ui, name: &'static str, rect: egui::Rect, lift: f32| {
                if let Some(tex) = art.still(ctx, name) {
                    let [tw, th] = tex.resolution();
                    let size = egui::vec2(h * 0.94 * tw as f32 / th as f32, h * 0.94);
                    let at = egui::Rect::from_center_size(
                        egui::pos2(rect.center().x, rect.bottom() - size.y / 2.0 - lift),
                        size,
                    );
                    ui.painter()
                        .image(tex.id(), at, FULL_UV, egui::Color32::WHITE);
                }
            };
        if left > 0.0 {
            let hop = (left * 6.0).sin().abs() * 0.10 * (left / 2.4).min(1.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(h * 1.69, h), egui::Sense::hover());
            still(&mut self.art, ui, "done", rect, hop * h);
            sparkles(ui.painter(), rect, time, left / 2.4);
        } else if let Some((id, uv, ratio)) = self.art.frame(ctx, Clip::Dashboard, time) {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(h * ratio, h), egui::Sense::hover());
            ui.painter().image(id, rect, uv, egui::Color32::WHITE);
        } else {
            // the animation is still being unpacked
            let (rect, _) = ui.allocate_exact_size(egui::vec2(h * 1.69, h), egui::Sense::hover());
            still(&mut self.art, ui, "hello", rect, 0.0);
        }
    }

    fn stat_cards(&self, ui: &mut egui::Ui, width: f32, k: f32, time: f64) {
        let gap = 10.0;
        let w = ((width - gap * 3.0 - 4.0) / 4.0).floor();
        let n = |v: u64| ((v as f64 * k as f64) as u64).to_string();
        let cards = [
            (
                t("dash.stat_freed"),
                fmt_size((self.stats.freed_bytes as f64 * k as f64) as u64),
            ),
            (t("dash.stat_files"), n(self.stats.files_removed)),
            (t("dash.stat_registry"), n(self.stats.registry_fixed)),
            (t("dash.stat_programs"), n(self.stats.programs_removed)),
        ];
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (i, (label, value)) in cards.iter().enumerate() {
                ui.allocate_ui(egui::vec2(w, 0.0), |ui| {
                    card(ui, |ui| {
                        ui.set_width(w - 40.0);
                        ui.set_min_height(66.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(
                                    egui::vec2(22.0, 22.0),
                                    egui::Sense::hover(),
                                );
                                let bounce =
                                    ((time * 2.2 + i as f64 * 0.8).sin().max(0.0) * 2.5) as f32;
                                paw(
                                    ui.painter(),
                                    r.center() - egui::vec2(0.0, bounce),
                                    20.0,
                                    ACCENT(),
                                );
                                ui.add(egui::Label::new(
                                    RichText::new(label).size(12.5).color(DIM()),
                                ));
                            });
                            ui.label(
                                RichText::new(value)
                                    .size(26.0)
                                    .family(theme::semibold())
                                    .color(ACCENT()),
                            );
                        });
                    });
                });
            }
        });
    }

    /// Processor, memory, graphics card, motherboard and how busy the PC is right now.
    fn pc_card(&self, ui: &mut egui::Ui, width: f32) {
        let unknown = t("dash.unknown");
        let or = |s: &str| {
            if s.is_empty() {
                unknown.clone()
            } else {
                s.to_string()
            }
        };
        let sp = &self.specs;
        let live = &self.live;
        let cpu = if sp.threads > 0 && !sp.cpu.is_empty() {
            format!(
                "{}  ({})",
                sp.cpu,
                tf("dash.threads", &[("n", &sp.threads.to_string())])
            )
        } else {
            or(&sp.cpu)
        };
        let up = sysinfo::fmt_uptime(
            live.uptime_secs,
            &t("unit.day"),
            &t("unit.hour"),
            &t("unit.min"),
        );
        card(ui, |ui| {
            ui.set_width(width - 40.0);
            ui.label(strong(t("dash.pc")).size(17.0));
            ui.add_space(4.0);
            for (label, value) in [
                (t("dash.os"), or(&sp.os)),
                (t("dash.cpu"), cpu),
                (t("dash.gpu"), or(&sp.gpu)),
                (t("dash.board"), or(&sp.board)),
                (
                    t("dash.ram"),
                    if sp.ram_total > 0 {
                        fmt_size(sp.ram_total)
                    } else {
                        unknown.clone()
                    },
                ),
                (t("dash.uptime"), up),
            ] {
                ui.label(RichText::new(label).size(12.0).color(DIM()));
                ui.add(egui::Label::new(RichText::new(&value).size(14.0)))
                    .on_hover_text(&value);
                ui.add_space(3.0);
            }
            ui.add_space(2.0);
            let bar_w = (width - 40.0 - 12.0) / 2.0;
            let ram = if live.ram_total > 0 {
                live.ram_used as f32 / live.ram_total as f32
            } else {
                0.0
            };
            ui.horizontal(|ui| {
                meter(ui, &t("dash.cpu_load"), live.cpu, bar_w);
                meter(ui, &t("dash.ram_use"), ram, bar_w);
            });
        });
    }

    fn welcome_window(&mut self, ctx: &egui::Context) {
        if !self.welcome {
            return;
        }
        let (mut changed, mut start) = (false, false);
        egui::Window::new(t("welcome.title"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(560.0);
                ui.add_space(6.0);
                ui.vertical_centered(|ui| {
                    if let Some(tex) = self.art.still(ctx, "hero") {
                        art::show_still(ui, tex, 250.0);
                    }
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(t("welcome.title"))
                            .size(24.0)
                            .family(theme::semibold()),
                    );
                    ui.add(egui::Label::new(dim(t("nav.tagline"))));
                });
                ui.add_space(6.0);
                ui.add(egui::Label::new(RichText::new(t("welcome.body")).size(15.0)).wrap());
                ui.add_space(10.0);
                changed = theme_picker(ui, &mut self.settings.theme);
                ui.add_space(12.0);
                ui.vertical_centered(|ui| start = primary(ui, true, &t("welcome.start")).clicked());
            });
        if start {
            self.settings.welcomed = true;
            self.welcome = false;
        }
        if changed || start {
            self.save();
        }
    }

    // ---------------------------------------------------------------- navigation

    fn nav(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(38.0, 38.0), egui::Sense::hover());
            if let Some(tex) = self.art.still(&ctx, "head") {
                ui.painter()
                    .image(tex.id(), rect, FULL_UV, egui::Color32::WHITE);
            }
            ui.label(
                RichText::new("Swish")
                    .size(28.0)
                    .family(theme::semibold())
                    .color(ACCENT()),
            );
        });
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(RichText::new(t("nav.tagline")).small().color(DIM()));
            smiley(ui, 13.0);
        });
        ui.add_space(18.0);
        for (p, key) in [
            (Page::Dashboard, "nav.dashboard"),
            (Page::Cleaner, "nav.cleaner"),
            (Page::DiskMap, "nav.diskmap"),
            (Page::Registry, "nav.registry"),
            (Page::Uninstall, "nav.uninstall"),
            (Page::Startup, "nav.startup"),
            (Page::Tweaks, "nav.tweaks"),
            (Page::Settings, "nav.settings"),
        ] {
            let on = self.page == p;
            let text = if on {
                strong(t(key)).color(ACCENT())
            } else {
                RichText::new(t(key))
            };
            let b = egui::Button::new(text.size(16.0))
                .fill(if on {
                    ACCENT().linear_multiply(0.14)
                } else {
                    egui::Color32::TRANSPARENT
                })
                .stroke(egui::Stroke::NONE)
                .corner_radius(8.0)
                .min_size(egui::vec2(ui.available_width(), 40.0));
            if ui.add(b).clicked() {
                self.page = p;
                if p == Page::Dashboard {
                    self.dash_at = std::time::Instant::now();
                }
                if p == Page::Startup && !self.startup_loading {
                    self.load_startup(ui.ctx());
                }
            }
        }
        if let Upd::Available(rel) = &self.upd {
            ui.add_space(12.0);
            if ui
                .add(
                    egui::Button::new(
                        strong(tf("nav.update_available", &[("v", &rel.version)])).color(WARN()),
                    )
                    .min_size(egui::vec2(ui.available_width(), 36.0)),
                )
                .clicked()
            {
                self.page = Page::Settings;
            }
        }
    }

    fn load_startup(&mut self, ctx: &egui::Context) {
        self.startup_loading = true;
        self.spawn_side(ctx, || Done::Startup(startup::list()));
    }

    /// Page title on the left, the mascot (a still pose or an animation) on the right.
    fn page_head(&mut self, ui: &mut egui::Ui, title: &str, subtitle: &str, head: Head) {
        let ctx = ui.ctx().clone();
        let time = ctx.input(|i| i.time);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - 180.0).max(220.0));
                theme::title(ui, title, subtitle);
            });
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::TOP),
                |ui| match head {
                    Head::Pose(name) => {
                        if let Some(tex) = self.art.still(&ctx, name) {
                            art::show_still(ui, tex, 100.0);
                        }
                    }
                    Head::Clip(clip) => {
                        if let Some((id, uv, ratio)) = self.art.frame(&ctx, clip, time) {
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(124.0 * ratio, 124.0),
                                egui::Sense::hover(),
                            );
                            ui.painter().image(id, rect, uv, egui::Color32::WHITE);
                        }
                    }
                },
            );
        });
    }

    /// Which pose fits a page that scans and then cleans: magnifier while looking, broom while
    /// cleaning, cheering right after, a wave when there is something to clean, otherwise standing by.
    fn work_pose(&self, time: f64, scanning: bool, found: bool) -> &'static str {
        if self.celebrate_until > time {
            "done"
        } else if self.job.is_some() {
            if scanning { "scan" } else { "clean" }
        } else if found {
            "hello"
        } else {
            "idle"
        }
    }

    // ---------------------------------------------------------------- cleaner

    fn cleaner_page(&mut self, ui: &mut egui::Ui) {
        let busy = self.job.is_some();
        let ctx = ui.ctx().clone();
        let pose = self.work_pose(
            ctx.input(|i| i.time),
            self.plan.is_none(),
            self.plan.as_ref().is_some_and(|p| !p.is_empty()),
        );
        self.page_head(
            ui,
            &t("cleaner.title"),
            &t("cleaner.subtitle"),
            Head::Pose(pose),
        );
        egui::Panel::left("options")
            .resizable(true)
            .default_size(340.0)
            .frame(egui::Frame::new())
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.small_button(t("cleaner.recommended")).clicked() {
                        self.sel = clean::selection(&self.cleaners, false);
                        self.plan = None;
                    }
                    if ui.small_button(t("cleaner.everything")).clicked() {
                        self.sel = clean::selection(&self.cleaners, true);
                        self.plan = None;
                    }
                    if ui.small_button(t("cleaner.none")).clicked() {
                        self.sel.clear();
                        self.plan = None;
                    }
                });
                ui.label(RichText::new(t("cleaner.risky_hint")).small().color(DIM()));
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for c in self.cleaners.iter() {
                            let n = c
                                .options
                                .iter()
                                .filter(|o| self.sel.contains(&format!("{}.{}", c.id, o.id)))
                                .count();
                            let label = t_or(&format!("rule.{}", c.id), &c.label);
                            let title = if n > 0 {
                                strong(format!("{label}  ({n})")).color(ACCENT())
                            } else {
                                strong(label)
                            };
                            egui::CollapsingHeader::new(title)
                                .id_salt(&c.id)
                                .show(ui, |ui| {
                                    for o in &c.options {
                                        let id = format!("{}.{}", c.id, o.id);
                                        let mut on = self.sel.contains(&id);
                                        let name = i18n::rule_label(&id, &o.label);
                                        let text = if o.risky {
                                            RichText::new(format!("{name}  !")).color(WARN())
                                        } else {
                                            RichText::new(name)
                                        };
                                        let mut r = ui.checkbox(&mut on, text);
                                        let desc = i18n::rule_desc(&id, &o.description);
                                        if !desc.is_empty() {
                                            r = r.on_hover_text(desc);
                                        }
                                        if r.changed() {
                                            if on {
                                                self.sel.insert(id)
                                            } else {
                                                self.sel.remove(&id)
                                            };
                                            self.plan = None;
                                        }
                                    }
                                });
                        }
                    });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: 16,
                ..Default::default()
            }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if secondary(ui, !busy && !self.sel.is_empty(), &t("cleaner.analyze")).clicked()
                    {
                        self.start_scan(&ctx);
                    }
                    if secondary(ui, !busy, &t("memory.free"))
                        .on_hover_text(t("memory.help"))
                        .clicked()
                    {
                        self.spawn(&ctx, |p| {
                            p(&t("memory.working"));
                            Done::Memory(crate::memory::free_memory())
                        });
                    }
                    let ready = self.plan.as_ref().is_some_and(|p| !p.is_empty());
                    if primary(ui, !busy && ready, &t("cleaner.run"))
                        .on_disabled_hover_text(t("cleaner.run_disabled"))
                        .clicked()
                    {
                        self.confirm_risky = false;
                        self.ask = Some(Ask::Clean);
                    }
                });
                if !self.closed_paths.is_empty()
                    && secondary(ui, !busy, &t("cleaner.reopen")).clicked()
                {
                    for p in std::mem::take(&mut self.closed_paths) {
                        let _ = std::process::Command::new(p).spawn();
                    }
                }
                ui.add_space(6.0);
                let Some(plan) = self.plan.clone() else {
                    ui.add_space(16.0);
                    ui.vertical_centered(|ui| {
                        if let Some(tex) = self.art.still(&ctx, "hero") {
                            art::show_still(ui, tex, 190.0);
                        }
                        ui.label(
                            RichText::new(t("cleaner.empty_title"))
                                .size(18.0)
                                .color(DIM()),
                        );
                        ui.label(dim(t("cleaner.empty_sub")));
                    });
                    return;
                };
                for (id, exe) in &plan.skipped {
                    let name = self
                        .cleaners
                        .iter()
                        .find(|c| c.id == *id)
                        .map(|c| t_or(&format!("rule.{id}"), &c.label))
                        .unwrap_or_else(|| id.clone());
                    ui.label(
                        RichText::new(tf("cleaner.skipped_open", &[("name", &name), ("exe", exe)]))
                            .color(WARN()),
                    );
                }
                // only programs named in a rule file, and never system or security programs
                let mut closable: Vec<String> = plan
                    .skipped
                    .iter()
                    .map(|(_, e)| e.clone())
                    .filter(|e| closer::allowed(e))
                    .collect();
                closable.sort();
                closable.dedup();
                if !closable.is_empty() && secondary(ui, !busy, &t("cleaner.close_apps")).clicked()
                {
                    self.close_pick = closable.into_iter().map(|e| (e, false)).collect();
                    self.ask = Some(Ask::CloseApps);
                }
                card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .max_height((ui.available_height() - 70.0).max(120.0))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let w = ui.available_width() - 24.0;
                            for g in &plan.groups {
                                let (cid, oid) = g.id.split_once('.').unwrap_or((&g.id, ""));
                                let found = self.cleaners.iter().find(|c| c.id == cid);
                                let cname = found
                                    .map(|c| t_or(&format!("rule.{cid}"), &c.label))
                                    .unwrap_or_default();
                                let oname = found
                                    .and_then(|c| c.options.iter().find(|o| o.id == oid))
                                    .map(|o| i18n::rule_label(&g.id, &o.label))
                                    .unwrap_or_default();
                                ui.horizontal(|ui| {
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(w * 0.58, 22.0),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.add(
                                                egui::Label::new(format!("{cname}: {oname}"))
                                                    .truncate(),
                                            )
                                        },
                                    );
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(w * 0.2, 22.0),
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(dim(tf(
                                                "cleaner.items",
                                                &[("n", &g.items.to_string())],
                                            )))
                                        },
                                    );
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(w * 0.2, 22.0),
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(strong(if g.size > 0 {
                                                fmt_size(g.size)
                                            } else {
                                                String::new()
                                            }))
                                        },
                                    );
                                });
                                if !g.places.is_empty() {
                                    // where it cleans, so the user sees what will be deleted in any language
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(tf(
                                                "cleaner.where",
                                                &[("places", &g.places.join("  |  "))],
                                            ))
                                            .small()
                                            .color(DIM()),
                                        )
                                        .truncate(),
                                    );
                                }
                            }
                        });
                });
                ui.add_space(6.0);
                ui.label(
                    strong(tf(
                        "cleaner.total",
                        &[("size", &fmt_size(plan.total_size()))],
                    ))
                    .size(18.0),
                );
                if plan.too_new.0 > 0 {
                    ui.label(
                        RichText::new(tf(
                            "cleaner.too_new",
                            &[
                                ("n", &plan.too_new.0.to_string()),
                                ("size", &fmt_size(plan.too_new.1)),
                            ],
                        ))
                        .small()
                        .color(WARN()),
                    );
                }
                if let Some((n, s)) = plan.recycle_unticked {
                    ui.label(
                        RichText::new(tf(
                            "cleaner.recycle_unticked",
                            &[("n", &n.to_string()), ("size", &fmt_size(s.max(0) as u64))],
                        ))
                        .small()
                        .color(WARN()),
                    );
                }
                if plan.unsupported > 0 {
                    ui.label(
                        RichText::new(tf(
                            "cleaner.unsupported",
                            &[("n", &plan.unsupported.to_string())],
                        ))
                        .small()
                        .color(DIM()),
                    );
                }
            });
    }

    // ---------------------------------------------------------------- registry

    fn registry_page(&mut self, ui: &mut egui::Ui) {
        let busy = self.job.is_some();
        let ctx = ui.ctx().clone();
        let pose = self.work_pose(
            ui.ctx().input(|i| i.time),
            !self.reg_scanned,
            !self.reg.is_empty(),
        );
        self.page_head(
            ui,
            &t("registry.title"),
            &t("registry.subtitle"),
            Head::Pose(pose),
        );
        ui.horizontal(|ui| {
            if secondary(ui, !busy, &t("registry.scan")).clicked() {
                self.message.clear();
                self.spawn(&ctx, |p| {
                    p(&t("registry.scanning"));
                    Done::RegScan(registry::scan())
                });
            }
            if primary(
                ui,
                !busy && self.reg.iter().any(|(on, _)| *on),
                &t("registry.fix"),
            )
            .clicked()
            {
                self.ask = Some(Ask::RegFix);
            }
            if ui.small_button(t("registry.select_all")).clicked() {
                self.reg.iter_mut().for_each(|(on, _)| *on = true);
            }
            if ui.small_button(t("registry.select_none")).clicked() {
                self.reg.iter_mut().for_each(|(on, _)| *on = false);
            }
        });
        ui.add_space(6.0);
        if self.reg_scanned && self.reg.is_empty() {
            let ctx = ui.ctx().clone();
            if let Some(tex) = self.art.still(&ctx, "done") {
                art::show_still(ui, tex, 170.0);
            }
            ui.label(strong(t("registry.none_found")).color(ACCENT()).size(17.0));
        }
        let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, (_, f)) in self.reg.iter().enumerate() {
            groups.entry(f.why.clone()).or_default().push(i);
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (cat, idx) in groups {
                    let title = format!(
                        "{}  ({})",
                        t_or(&format!("registry.cat.{cat}"), &cat),
                        idx.len()
                    );
                    egui::CollapsingHeader::new(strong(title))
                        .id_salt(&cat)
                        .default_open(true)
                        .show(ui, |ui| {
                            for i in idx {
                                let (on, f) = &mut self.reg[i];
                                ui.checkbox(on, f.show());
                            }
                        });
                }
            });
    }

    // ---------------------------------------------------------------- uninstall

    fn uninstall_page(&mut self, ui: &mut egui::Ui) {
        let busy = self.job.is_some();
        self.page_head(
            ui,
            &t("uninstall.title"),
            &t("uninstall.subtitle"),
            Head::Clip(Clip::Uninstall),
        );
        let count = |store: bool| {
            self.programs
                .iter()
                .filter(|p| (p.kind == Kind::Store) == store)
                .count()
        };
        let counts = [count(false), count(true)];
        ui.horizontal(|ui| {
            for (i, (tab, key)) in [
                (UTab::Programs, "uninstall.tab_programs"),
                (UTab::Store, "uninstall.tab_store"),
            ]
            .into_iter()
            .enumerate()
            {
                let on = self.utab == tab;
                let label = format!("{} ({})", t(key), counts[i]);
                let b = egui::Button::new(if on {
                    strong(label).color(ACCENT())
                } else {
                    RichText::new(label)
                })
                .fill(if on {
                    ACCENT().linear_multiply(0.14)
                } else {
                    egui::Color32::TRANSPARENT
                })
                .stroke(egui::Stroke::NONE)
                .corner_radius(8.0)
                .min_size(egui::vec2(0.0, 34.0));
                if ui.add(b).clicked() && !on {
                    self.utab = tab;
                    self.picked.clear(); // a tick on the other list must not be removed by accident
                }
            }
            if self.store_loading {
                ui.spinner();
                ui.label(dim(t("uninstall.loading_store")));
            }
        });
        ui.add_space(4.0);
        let store_tab = self.utab == UTab::Store;
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text(t("uninstall.search"))
                    .desired_width(260.0),
            );
            let n = self.picked.len();
            if primary(
                ui,
                !busy && n > 0,
                &tf("uninstall.selected_btn", &[("n", &n.to_string())]),
            )
            .clicked()
            {
                self.ask = Some(Ask::Uninstall);
            }
            if !store_tab {
                ui.checkbox(&mut self.silent, t("uninstall.quiet"))
                    .on_hover_text(t("uninstall.quiet_hint"));
            }
            if ui.button(t("uninstall.refresh")).clicked() {
                self.refresh_programs();
            }
        });
        ui.add_space(4.0);
        let f = self.filter.to_lowercase();
        card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let w = ui.available_width() - 76.0;
                    let cols = [w * 0.34, w * 0.24, w * 0.12, w * 0.10, w * 0.18];
                    let cell = |ui: &mut egui::Ui, i: usize, text: RichText| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(cols[i], 22.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_width(cols[i]); // a fixed column, so the header and every row line up
                                ui.add(egui::Label::new(text).truncate())
                            },
                        );
                    };
                    ui.horizontal(|ui| {
                        ui.add_space(62.0);
                        for (i, h) in [
                            "uninstall.col_name",
                            "uninstall.col_publisher",
                            "uninstall.col_version",
                            "uninstall.col_size",
                            "uninstall.col_type",
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            cell(ui, i, dim(t(h)));
                        }
                    });
                    ui.separator();
                    for p in self.programs.iter().filter(|p| {
                        (p.kind == Kind::Store) == store_tab
                            && (f.is_empty()
                                || p.name.to_lowercase().contains(&f)
                                || p.publisher.to_lowercase().contains(&f))
                    }) {
                        let k = key(p);
                        let mut on = self.picked.contains(&k);
                        let protected = p.kind == Kind::Store && debloat::is_protected(&p.app_id);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(!protected, egui::Checkbox::new(&mut on, ""))
                                .changed()
                            {
                                if on {
                                    self.picked.insert(k)
                                } else {
                                    self.picked.remove(&k)
                                };
                            }
                            icon_cell(ui, &mut self.icons, p);
                            cell(ui, 0, strong(&p.name));
                            cell(ui, 1, dim(&p.publisher));
                            cell(ui, 2, dim(&p.version));
                            cell(
                                ui,
                                3,
                                dim(if p.size_kb > 0 {
                                    fmt_size(p.size_kb * 1024)
                                } else {
                                    String::new()
                                }),
                            );
                            if protected {
                                chip(ui, &t("uninstall.protected"), WARN());
                                return;
                            }
                            match (p.kind, p.installer_missing) {
                                (_, true) => chip(ui, &t("uninstall.type_missing"), WARN()),
                                (Kind::Store, _) => chip(ui, "Store", ACCENT()),
                                (Kind::Msi, _) => chip(ui, "MSI", DIM()),
                                (Kind::Inno, _) => chip(ui, "Inno", DIM()),
                                (Kind::Nsis, _) => chip(ui, "NSIS", DIM()),
                                _ => {}
                            }
                        });
                    }
                });
        });
    }

    // ---------------------------------------------------------------- fine-tuning

    fn tweaks_page(&mut self, ui: &mut egui::Ui) {
        let busy = self.job.is_some();
        self.page_head(
            ui,
            &t("tweaks.title"),
            &t("tweaks.subtitle"),
            Head::Pose("hello"),
        );
        let mut flip = None;
        egui::ScrollArea::vertical()
            .id_salt("tweaks_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(strong(t("tweaks.apps_title")).size(17.0));
                ui.add(egui::Label::new(dim(t("tweaks.apps_desc"))).wrap());
                ui.add_space(4.0);
                let cands = bloat_candidates(&self.programs, self.bloat_optional);
                ui.horizontal(|ui| {
                    if secondary(ui, !busy && !cands.is_empty(), &t("tweaks.apps_select")).clicked()
                    {
                        self.bloat_picked = cands
                            .iter()
                            .filter(|p| {
                                debloat::rating(&p.app_id)
                                    .is_some_and(|(r, def)| r == Rec::Safe && def)
                            })
                            .map(|p| p.package.clone())
                            .collect();
                    }
                    if secondary(ui, !self.bloat_picked.is_empty(), &t("tweaks.apps_clear"))
                        .clicked()
                    {
                        self.bloat_picked.clear();
                    }
                    let n = cands
                        .iter()
                        .filter(|p| self.bloat_picked.contains(&p.package))
                        .count();
                    if primary(
                        ui,
                        !busy && n > 0,
                        &tf("tweaks.apps_remove", &[("n", &n.to_string())]),
                    )
                    .clicked()
                    {
                        self.ask = Some(Ask::Debloat);
                    }
                });
                ui.checkbox(&mut self.bloat_optional, t("tweaks.apps_optional"));
                ui.add_space(4.0);
                card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    if self.store_loading {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(dim(t("tweaks.apps_loading")));
                        });
                    } else if cands.is_empty() {
                        ui.label(dim(t("tweaks.apps_none")));
                    }
                    for (n, p) in cands.iter().enumerate() {
                        if n > 0 {
                            ui.separator();
                        }
                        let mut on = self.bloat_picked.contains(&p.package);
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut on, "").changed() {
                                if on {
                                    self.bloat_picked.insert(p.package.clone())
                                } else {
                                    self.bloat_picked.remove(&p.package)
                                };
                            }
                            icon_cell(ui, &mut self.icons, p);
                            ui.label(strong(&p.name));
                            match debloat::rating(&p.app_id) {
                                Some((Rec::Safe, _)) => chip(ui, &t("tweaks.rec_safe"), ACCENT()),
                                _ => chip(ui, &t("tweaks.rec_optional"), DIM()),
                            }
                            ui.label(dim(&p.publisher));
                        });
                    }
                });
                for g in ["privacy", "ads", "ai", "explorer"] {
                    ui.add_space(12.0);
                    ui.label(strong(t(&format!("tweaks.group.{g}"))).size(17.0));
                    card(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        for (n, (i, tw)) in tweaks::all()
                            .iter()
                            .enumerate()
                            .filter(|(_, tw)| tw.group == g)
                            .enumerate()
                        {
                            if n > 0 {
                                ui.separator();
                            }
                            let locked = tw.admin && !self.admin;
                            ui.horizontal(|ui| {
                                let mut on = self.tweak_on.get(i).copied().unwrap_or(false);
                                ui.add_enabled_ui(!locked, |ui| {
                                    if toggle(ui, &mut on) {
                                        flip = Some(i);
                                    }
                                });
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(strong(t(&format!("tweak.{}", tw.id))));
                                        if locked {
                                            chip(ui, &t("tweaks.needs_admin"), WARN());
                                        }
                                        if tw.restart {
                                            chip(ui, &t("tweaks.restart_chip"), DIM());
                                        }
                                    });
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(t(&format!("tweak.{}.desc", tw.id)))
                                                .small()
                                                .color(DIM()),
                                        )
                                        .wrap(),
                                    );
                                });
                            });
                        }
                    });
                }
            });
        if let Some(i) = flip {
            let tw = &tweaks::all()[i];
            let want = !self.tweak_on.get(i).copied().unwrap_or(false);
            let name = t(&format!("tweak.{}", tw.id));
            self.message = match tweaks::set(tw, want) {
                Ok(()) => {
                    let mut m = tf(
                        if want {
                            "tweaks.turned_on"
                        } else {
                            "tweaks.turned_off"
                        },
                        &[("name", &name)],
                    );
                    if tw.restart {
                        m += &format!(" {}", t("tweaks.restart_hint"));
                    }
                    m
                }
                Err(e) => tf("tweaks.error", &[("name", &name), ("err", &e)]),
            };
            if let Some(slot) = self.tweak_on.get_mut(i) {
                *slot = tweaks::is_on(tw); // shows what is really in the registry
            }
        }
    }

    // ---------------------------------------------------------------- disk map

    fn start_diskmap(&mut self, ctx: &egui::Context, root: PathBuf) {
        self.dm_root = root.display().to_string();
        let seen = self.dm_seen.clone();
        seen.store(0, std::sync::atomic::Ordering::Relaxed);
        self.dm_result = None;
        self.spawn(ctx, move |p| {
            p(&t("diskmap.scanning"));
            let stop = std::sync::atomic::AtomicBool::new(false);
            Done::DiskMap(crate::diskmap::scan(&root, &seen, &stop))
        });
    }

    fn diskmap_page(&mut self, ui: &mut egui::Ui) {
        let busy = self.job.is_some();
        let ctx = ui.ctx().clone();
        let time = ctx.input(|i| i.time);
        let pose = self.work_pose(time, true, self.dm_result.is_some());
        self.page_head(
            ui,
            &t("diskmap.title"),
            &t("diskmap.subtitle"),
            Head::Pose(pose),
        );
        let mut go: Option<PathBuf> = None;
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.dm_root)
                    .desired_width((ui.available_width() - 480.0).max(160.0)),
            );
            if secondary(ui, !busy, &t("install.browse")).clicked()
                && let Some(p) = rfd::FileDialog::new().pick_folder()
            {
                self.dm_root = p.display().to_string();
            }
            let root = PathBuf::from(&self.dm_root);
            if primary(ui, !busy && root.is_dir(), &t("diskmap.scan")).clicked() {
                go = Some(root.clone());
            }
            let up = root.parent().map(std::path::Path::to_path_buf);
            if secondary(ui, !busy && up.is_some(), &t("diskmap.up")).clicked() {
                go = up;
            }
        });
        if let Some(root) = go.take() {
            self.start_diskmap(&ctx, root);
        }
        if busy {
            ui.label(dim(tf(
                "diskmap.progress",
                &[(
                    "n",
                    &self
                        .dm_seen
                        .load(std::sync::atomic::Ordering::Relaxed)
                        .to_string(),
                )],
            )));
        }
        let Some(res) = self.dm_result.clone() else {
            if !busy {
                ui.add_space(8.0);
                ui.label(dim(t("diskmap.empty")));
            }
            return;
        };
        ui.add_space(6.0);
        ui.label(RichText::new(t("diskmap.hint")).small().color(DIM()));
        ui.add_space(4.0);
        if let Some(p) = treemap(ui, &res) {
            go = Some(p);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .selectable_label(!self.dm_files_tab, t("diskmap.tab_folders"))
                .clicked()
            {
                self.dm_files_tab = false;
            }
            if ui
                .selectable_label(self.dm_files_tab, t("diskmap.tab_files"))
                .clicked()
            {
                self.dm_files_tab = true;
            }
            ui.label(dim(tf("diskmap.total", &[("size", &fmt_size(res.total))])));
        });
        ui.label(RichText::new(t("diskmap.note")).small().color(DIM()));
        ui.add_space(4.0);
        let items = if self.dm_files_tab {
            &res.files
        } else {
            &res.folders
        };
        let biggest = items.first().map_or(1, |i| i.size.max(1)) as f32;
        let mut recycle: Option<PathBuf> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for it in items {
                    ui.horizontal(|ui| {
                        ui.add_sized([90.0, 20.0], egui::Label::new(strong(fmt_size(it.size))));
                        ui.add(
                            egui::ProgressBar::new(it.size as f32 / biggest)
                                .desired_width(110.0)
                                .desired_height(10.0),
                        );
                        ui.add(egui::Label::new(it.path.display().to_string()).truncate());
                    });
                    ui.horizontal(|ui| {
                        ui.add_space(210.0);
                        if ui.small_button(t("diskmap.show")).clicked() {
                            let _ = std::process::Command::new("explorer")
                                .arg("/select,")
                                .arg(&it.path)
                                .spawn();
                        }
                        // system and personal top-level folders are protected, as everywhere else
                        let protected = deleter::protected_reason(&it.path).is_some();
                        // too big for the bin: Windows would delete it for good, so it is not offered
                        let fits = crate::diskmap::fits_recycle_bin(&it.path, it.size);
                        if ui
                            .add_enabled(
                                !protected && fits && !busy,
                                egui::Button::new(t("diskmap.recycle")).small(),
                            )
                            .on_hover_text(t(if fits {
                                "diskmap.recycle_help"
                            } else {
                                "diskmap.too_big"
                            }))
                            .clicked()
                        {
                            recycle = Some(it.path.clone());
                        }
                    });
                    ui.separator();
                }
            });
        if let Some(p) = recycle {
            self.message = match crate::util::recycle(&p) {
                Ok(()) => tf("diskmap.recycled", &[("path", &p.display().to_string())]),
                Err(e) => tf("diskmap.recycle_failed", &[("err", &e.to_string())]),
            };
            // the list is out of date now: remove the line
            if let Some(old) = self.dm_result.clone() {
                let mut n = crate::diskmap::Result {
                    total: old.total,
                    children: old.children.clone(),
                    folders: old.folders.clone(),
                    files: old.files.clone(),
                };
                n.files.retain(|i| i.path != p);
                n.folders.retain(|i| i.path != p);
                self.dm_result = Some(Arc::new(n));
            }
        }
        if let Some(root) = go {
            self.start_diskmap(&ctx, root);
        }
    }

    // ---------------------------------------------------------------- startup

    fn startup_page(&mut self, ui: &mut egui::Ui) {
        self.page_head(
            ui,
            &t("startup.title"),
            &t("startup.subtitle"),
            Head::Pose("fast"),
        );
        if self.startup_loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(dim(t("startup.loading")));
            });
        }
        enum Act {
            Toggle(usize),
            Delete(usize),
        }
        let mut act = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (kind, title) in [
                    (StartKind::Registry, "startup.group_startup"),
                    (StartKind::Task, "startup.group_tasks"),
                    (StartKind::Service, "startup.group_services"),
                ] {
                    let rows: Vec<usize> = self
                        .startup
                        .iter()
                        .enumerate()
                        .filter(|(_, e)| {
                            e.kind == kind
                                || (kind == StartKind::Registry && e.kind == StartKind::Folder)
                        })
                        .map(|(i, _)| i)
                        .collect();
                    if rows.is_empty() {
                        continue;
                    }
                    ui.add_space(6.0);
                    ui.label(strong(t(title)).size(17.0));
                    if kind == StartKind::Service {
                        ui.label(
                            RichText::new(t("startup.service_note"))
                                .small()
                                .color(DIM()),
                        );
                    }
                    card(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        for (n, i) in rows.iter().enumerate() {
                            let e = &self.startup[*i];
                            if n > 0 {
                                ui.separator();
                            }
                            ui.horizontal(|ui| {
                                let mut on = e.enabled;
                                if toggle(ui, &mut on) {
                                    act = Some(Act::Toggle(*i));
                                }
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(if e.enabled {
                                            strong(&e.name)
                                        } else {
                                            strong(&e.name).color(DIM())
                                        });
                                        chip(
                                            ui,
                                            &t_or(&format!("startup.scope.{}", e.scope), e.scope),
                                            DIM(),
                                        );
                                    });
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&e.command).small().color(DIM()),
                                        )
                                        .truncate(),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if startup::can_delete(e)
                                            && ui
                                                .add(egui::Button::new(
                                                    RichText::new(t("startup.delete"))
                                                        .color(DANGER()),
                                                ))
                                                .clicked()
                                        {
                                            act = Some(Act::Delete(*i));
                                        }
                                    },
                                );
                            });
                        }
                    });
                }
            });
        match act {
            Some(Act::Toggle(i)) => {
                let e = self.startup[i].clone();
                self.message = match startup::set_enabled(&e, !e.enabled) {
                    Ok(()) => {
                        self.startup[i].enabled = !e.enabled;
                        tf(
                            if e.enabled {
                                "startup.turned_off"
                            } else {
                                "startup.turned_on"
                            },
                            &[("name", &e.name)],
                        )
                    }
                    Err(err) => tf("startup.error", &[("name", &e.name), ("err", &err)]),
                };
            }
            Some(Act::Delete(i)) => {
                let e = self.startup[i].clone();
                self.message = match startup::delete(&e) {
                    Ok(()) => {
                        self.startup.remove(i);
                        tf("startup.deleted", &[("name", &e.name)])
                    }
                    Err(err) => tf("startup.error", &[("name", &e.name), ("err", &err)]),
                };
            }
            None => {}
        }
    }

    // ---------------------------------------------------------------- settings

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.page_head(ui, &t("settings.title"), "", Head::Pose("idle"));
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(strong(t("settings.appearance")).size(17.0));
                    ui.label(dim(t("settings.appearance_help")));
                    if theme_picker(ui, &mut self.settings.theme) {
                        self.save();
                    }
                });
                card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(strong(t("settings.language")).size(17.0));
                    ui.label(dim(t("settings.lang_help")));
                    let current = if self.settings.language.is_empty() {
                        t("settings.language_auto")
                    } else {
                        self.langs
                            .iter()
                            .find(|l| l.code == self.settings.language)
                            .map(|l| l.name.clone())
                            .unwrap_or_else(|| self.settings.language.clone())
                    };
                    let mut chosen = None;
                    egui::ComboBox::from_id_salt("lang")
                        .selected_text(current)
                        .width(260.0)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(
                                    self.settings.language.is_empty(),
                                    t("settings.language_auto"),
                                )
                                .clicked()
                            {
                                chosen = Some(String::new());
                            }
                            for l in &self.langs {
                                let label = if l.author.is_empty() {
                                    l.name.clone()
                                } else {
                                    format!("{}  ({})", l.name, l.author)
                                };
                                if ui
                                    .selectable_label(self.settings.language == l.code, label)
                                    .clicked()
                                {
                                    chosen = Some(l.code.clone());
                                }
                            }
                        });
                    if let Some(c) = chosen {
                        self.settings.language = c.clone();
                        i18n::set(&c);
                        self.save();
                    }
                    ui.horizontal(|ui| {
                        if secondary(ui, true, &t("settings.load_file")).clicked()
                            && let Some(f) = rfd::FileDialog::new()
                                .add_filter("JSON", &["json"])
                                .pick_file()
                        {
                            self.message = match i18n::install_file(&f) {
                                Ok(info) => {
                                    self.langs = i18n::available();
                                    tf("settings.lang_loaded", &[("name", &info.name)])
                                }
                                Err(e) => tf("settings.lang_error", &[("err", &e)]),
                            };
                        }
                        if secondary(ui, self.job.is_none(), &t("settings.download_langs"))
                            .clicked()
                        {
                            self.spawn(&ctx, |p| {
                                p(&t("settings.downloading_langs"));
                                Done::Languages(update::download_languages())
                            });
                        }
                    });
                });
                ui.add_space(8.0);
                card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(strong(t("settings.logs_title")).size(17.0));
                    ui.label(dim(t("settings.logs_help")));
                    if secondary(ui, true, &t("settings.open_logs")).clicked() {
                        let dir = clean::log_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::process::Command::new("explorer").arg(dir).spawn();
                    }
                });
                ui.add_space(8.0);
                card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(strong(t("settings.menu_title")).size(17.0));
                    ui.label(dim(t("settings.menu_help")));
                    let mut on = shell::is_installed();
                    if toggle(ui, &mut on) {
                        let r = if on {
                            shell::install(&t("menu.deleter"))
                        } else {
                            shell::remove()
                        };
                        self.message = match r {
                            Ok(()) => t(if on {
                                "settings.menu_added"
                            } else {
                                "settings.menu_removed"
                            }),
                            Err(e) => e.to_string(),
                        };
                    }
                });
                ui.add_space(8.0);
                card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(strong(t("settings.custom_title")).size(17.0));
                    ui.label(dim(t("settings.custom_help")));
                    let mut remove = None;
                    for (i, p) in self.settings.custom_folders.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if ui
                                .small_button("x")
                                .on_hover_text(t("settings.custom_remove"))
                                .clicked()
                            {
                                remove = Some(i);
                            }
                            ui.label(p);
                        });
                    }
                    let mut add: Option<String> = None;
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.custom_input)
                                .hint_text(t("settings.custom_hint"))
                                .desired_width(340.0),
                        );
                        if ui.button(t("settings.custom_add")).clicked()
                            && !self.custom_input.trim().is_empty()
                        {
                            add = Some(std::mem::take(&mut self.custom_input));
                        }
                        if ui.button(t("settings.custom_add_folder")).clicked() {
                            add = rfd::FileDialog::new()
                                .pick_folder()
                                .map(|p| p.to_string_lossy().into_owned());
                        }
                    });
                    let mut changed = false;
                    if let Some(i) = remove {
                        self.settings.custom_folders.remove(i);
                        changed = true;
                    }
                    if let Some(a) = add {
                        self.settings.custom_folders.push(a.trim().to_string());
                        changed = true;
                    }
                    if changed {
                        self.save();
                        self.rebuild_cleaners();
                        self.plan = None;
                    }
                });
                ui.add_space(8.0);
                card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(strong(t("settings.updates")).size(17.0));
                    ui.label(dim(tf(
                        "settings.version",
                        &[("v", env!("CARGO_PKG_VERSION"))],
                    )));
                    ui.horizontal(|ui| {
                        let mut on = self.settings.check_updates;
                        if toggle(ui, &mut on) {
                            self.settings.check_updates = on;
                            self.save();
                        }
                        ui.label(t("settings.check_on_start"));
                    });
                    ui.label(
                        RichText::new(t("settings.network_note"))
                            .small()
                            .color(DIM()),
                    );
                    ui.horizontal(|ui| {
                        if secondary(ui, true, &t("settings.check_now")).clicked() {
                            self.upd_status = t("settings.checking");
                            self.check_updates(&ctx, true);
                        }
                        ui.label(dim(&self.upd_status));
                    });
                });
                ui.add_space(8.0);
                card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(strong("Swish").size(17.0));
                    ui.label(t("about.license"));
                    ui.hyperlink_to(
                        t("about.source"),
                        format!("https://github.com/{}", update::REPO),
                    );
                    ui.label(dim(t("about.credits")));
                    ui.hyperlink_to("BleachBit", "https://github.com/bleachbit/bleachbit");
                    ui.hyperlink_to(
                        "Bulk Crap Uninstaller",
                        "https://github.com/BCUninstaller/Bulk-Crap-Uninstaller",
                    );
                    ui.label(dim(tf(
                        "about.data",
                        &[("path", &settings::data_dir().display().to_string())],
                    )));
                });
            });
    }

    // ---------------------------------------------------------------- dialogs

    /// Runs the programs' own uninstallers one after another in the background, then looks for leftovers.
    fn start_batch(&mut self, ctx: &egui::Context, chosen: Vec<Program>) {
        let (all, silent) = (self.programs.clone(), self.silent);
        self.spawn(ctx, move |p| {
            let n = chosen.len();
            let mut results = vec![];
            for (i, prog) in chosen.iter().enumerate() {
                p(&tf(
                    "uninstall.running",
                    &[
                        ("name", &prog.name),
                        ("i", &(i + 1).to_string()),
                        ("n", &n.to_string()),
                    ],
                ));
                let error = if prog.installer_missing {
                    None
                } else {
                    uninstall::run_uninstaller(prog, silent).err()
                };
                p(&t("uninstall.scanning"));
                results.push(BatchResult {
                    name: prog.name.clone(),
                    error,
                    left: uninstall::leftovers(prog, &all),
                });
            }
            Done::Batch(results)
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let (mut go, mut cancel) = (false, false);
        if let Some(ask) = &self.ask {
            let (title, body) = match ask {
                Ask::Clean => (t("cleaner.confirm_title"), {
                    let mut body = tf(
                        "cleaner.confirm_body",
                        &[(
                            "size",
                            &self
                                .plan
                                .as_ref()
                                .map(|p| fmt_size(p.total_size()))
                                .unwrap_or_default(),
                        )],
                    );
                    // your own folders are deleted for good, not sent to the Recycle Bin
                    if self.sel.contains("custom.folders")
                        && !self.settings.custom_folders.is_empty()
                    {
                        body += &format!("\n\n{}", t("cleaner.confirm_custom"));
                    }
                    // what is about to go: the biggest lines of the preview
                    if let Some(plan) = &self.plan {
                        let mut groups: Vec<&clean::Group> = plan.groups.iter().collect();
                        groups.sort_by_key(|g| std::cmp::Reverse(g.size));
                        body += "\n";
                        for g in groups.iter().take(8) {
                            body += &format!(
                                "\n  - {}  ({})",
                                self.group_name(&g.id),
                                fmt_size(g.size)
                            );
                        }
                        if groups.len() > 8 {
                            body += &format!("\n  ... +{}", groups.len() - 8);
                        }
                    }
                    body += &format!("\n\n{}", t("cleaner.confirm_permanent"));
                    body
                }),
                Ask::CloseApps => (t("cleaner.close_title"), t("cleaner.close_body")),
                Ask::ForceClose => (
                    t("cleaner.force_title"),
                    tf(
                        "cleaner.force_body",
                        &[("apps", &self.force_list.join(", "))],
                    ),
                ),
                Ask::RegFix => (
                    t("registry.confirm_title"),
                    tf(
                        "registry.confirm_body",
                        &[(
                            "n",
                            &self.reg.iter().filter(|(on, _)| *on).count().to_string(),
                        )],
                    ),
                ),
                Ask::Uninstall => (
                    t("uninstall.confirm_title"),
                    tf(
                        "uninstall.confirm_body",
                        &[("n", &self.picked.len().to_string())],
                    ),
                ),
                Ask::Debloat => {
                    let names: Vec<String> = bloat_candidates(&self.programs, self.bloat_optional)
                        .iter()
                        .filter(|p| self.bloat_picked.contains(&p.package))
                        .map(|p| p.name.clone())
                        .collect();
                    let mut body = tf("tweaks.confirm_body", &[("n", &names.len().to_string())]);
                    for n in names.iter().take(14) {
                        body += &format!("\n  - {n}");
                    }
                    if names.len() > 14 {
                        body += &format!("\n  ... +{}", names.len() - 14);
                    }
                    (t("tweaks.confirm_title"), body)
                }
            };
            // options marked risky in the preview must be confirmed one more time
            let risky_names: Vec<String> = match (ask, &self.plan) {
                (Ask::Clean, Some(plan)) => plan
                    .groups
                    .iter()
                    .filter(|g| self.group_is_risky(&g.id))
                    .map(|g| self.group_name(&g.id))
                    .collect(),
                _ => vec![],
            };
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_max_width(460.0);
                    ui.label(body);
                    ui.add_space(6.0);
                    if !risky_names.is_empty() {
                        ui.label(RichText::new(t("cleaner.confirm_risky")).color(WARN()));
                        for n in &risky_names {
                            ui.label(RichText::new(format!("  ! {n}")).color(WARN()));
                        }
                        ui.checkbox(&mut self.confirm_risky, t("cleaner.confirm_ack"));
                        ui.add_space(4.0);
                    }
                    if matches!(ask, Ask::CloseApps) {
                        for (exe, on) in self.close_pick.iter_mut() {
                            ui.checkbox(on, exe.as_str());
                        }
                        ui.add_space(4.0);
                    }
                    ui.horizontal(|ui| {
                        let ready = (risky_names.is_empty() || self.confirm_risky)
                            && (!matches!(ask, Ask::CloseApps)
                                || self.close_pick.iter().any(|(_, on)| *on));
                        go = primary(ui, ready, &t("common.continue")).clicked();
                        cancel = secondary(ui, true, &t("common.cancel")).clicked();
                    });
                });
        }
        if cancel {
            self.ask = None;
        }
        if go {
            match self.ask.take() {
                Some(Ask::Clean) => {
                    if let Some(plan) = self.plan.clone() {
                        self.spawn(ctx, move |p| Done::Clean(clean::apply(&plan, p)));
                    }
                }
                Some(Ask::CloseApps) => {
                    let exes: Vec<String> = self
                        .close_pick
                        .iter()
                        .filter(|(_, on)| *on)
                        .map(|(e, _)| e.clone())
                        .collect();
                    self.spawn(ctx, move |p| {
                        p(&t("cleaner.closing"));
                        let paths = exes.iter().flat_map(|e| closer::paths(e)).collect();
                        let left = closer::close(&exes, false, std::time::Duration::from_secs(5));
                        Done::Closed(left, paths)
                    });
                }
                Some(Ask::ForceClose) => {
                    let exes = self.force_list.clone();
                    self.spawn(ctx, move |p| {
                        p(&t("cleaner.closing"));
                        let left = closer::close(&exes, true, std::time::Duration::from_secs(5));
                        Done::Closed(left, vec![])
                    });
                }
                Some(Ask::RegFix) => {
                    let items: Vec<Finding> = self
                        .reg
                        .iter()
                        .filter(|(on, _)| *on)
                        .map(|(_, f)| f.clone())
                        .collect();
                    self.spawn(ctx, move |p| {
                        p(&t("registry.fixing"));
                        Done::RegFix(registry::apply(&items))
                    });
                }
                Some(Ask::Uninstall) => {
                    let chosen: Vec<Program> = self
                        .programs
                        .iter()
                        .filter(|p| self.picked.contains(&key(p)))
                        .cloned()
                        .collect();
                    self.start_batch(ctx, chosen);
                }
                Some(Ask::Debloat) => {
                    // only what the list shows: a tick that is no longer visible is never acted on
                    let chosen: Vec<Program> =
                        bloat_candidates(&self.programs, self.bloat_optional)
                            .into_iter()
                            .filter(|p| self.bloat_picked.contains(&p.package))
                            .cloned()
                            .collect();
                    self.start_batch(ctx, chosen);
                }
                None => {}
            }
        }
        self.leftovers_window(ctx);
        self.update_window(ctx);
    }

    fn leftovers_window(&mut self, ctx: &egui::Context) {
        let (mut delete, mut keep) = (None, false);
        if let Some(groups) = &mut self.lefts {
            egui::Window::new(t("left.title"))
                .collapsible(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .default_width(760.0)
                .show(ctx, |ui| {
                    ui.label(t("left.intro"));
                    ui.label(RichText::new(t("left.note")).small().color(WARN()));
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .max_height(380.0)
                        .show(ui, |ui| {
                            for (name, items) in groups.iter_mut() {
                                ui.label(strong(name.as_str()).size(16.0));
                                for (on, l) in items.iter_mut() {
                                    ui.horizontal(|ui| {
                                        ui.checkbox(on, "");
                                        let (txt, col) = match l.level() {
                                            Level::VeryGood => ("left.level.verygood", ACCENT()),
                                            Level::Good => ("left.level.good", ACCENT()),
                                            Level::Questionable => {
                                                ("left.level.questionable", WARN())
                                            }
                                            Level::Bad => ("left.level.bad", DANGER()),
                                        };
                                        chip(ui, &t(txt), col);
                                        chip(
                                            ui,
                                            &t(&format!(
                                                "left.kind.{}",
                                                l.kind_label().to_lowercase()
                                            )),
                                            DIM(),
                                        );
                                        ui.add(egui::Label::new(l.show()).truncate());
                                    });
                                }
                                ui.add_space(6.0);
                            }
                        });
                    ui.horizontal(|ui| {
                        if primary(ui, true, &t("left.delete")).clicked() {
                            delete = Some(
                                groups
                                    .iter()
                                    .flat_map(|(_, v)| {
                                        v.iter().filter(|(on, _)| *on).map(|(_, l)| l.clone())
                                    })
                                    .collect::<Vec<_>>(),
                            );
                        }
                        if secondary(ui, true, &t("left.recommended")).clicked() {
                            groups
                                .iter_mut()
                                .flat_map(|(_, v)| v.iter_mut())
                                .for_each(|(on, l)| *on = l.recommended());
                        }
                        keep = secondary(ui, true, &t("left.keep")).clicked();
                    });
                });
        }
        if keep {
            self.lefts = None;
        }
        if let Some(list) = delete {
            self.spawn(ctx, move |p| {
                p(&t("left.removing"));
                Done::Removed(junk::remove(&list))
            });
        }
    }

    fn update_window(&mut self, ctx: &egui::Context) {
        enum Act {
            Install(Release),
            Later,
            Skip(String),
            Open(String),
        }
        let mut act = None;
        let centered = |title: String| {
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        };
        match &self.upd {
            Upd::Idle => {}
            Upd::Available(rel) => {
                centered(t("update.available_title")).show(ctx, |ui| {
                    ui.set_width(480.0);
                    ui.label(
                        strong(tf(
                            "update.available_body",
                            &[("new", &rel.version), ("old", env!("CARGO_PKG_VERSION"))],
                        ))
                        .size(16.0),
                    );
                    if !rel.notes.trim().is_empty() {
                        ui.label(dim(t("update.notes")));
                        egui::ScrollArea::vertical()
                            .max_height(170.0)
                            .show(ui, |ui| {
                                ui.label(rel.notes.trim());
                            });
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if primary(ui, true, &t("update.now")).clicked() {
                            act = Some(Act::Install(rel.clone()));
                        }
                        if secondary(ui, true, &t("update.later")).clicked() {
                            act = Some(Act::Later);
                        }
                        if secondary(ui, true, &t("update.skip")).clicked() {
                            act = Some(Act::Skip(rel.version.clone()));
                        }
                    });
                });
            }
            Upd::Installing => {
                let (stage, p) = self
                    .upd_progress
                    .lock()
                    .map(|g| *g)
                    .unwrap_or((Stage::Downloading, 0.0));
                centered(t("update.progress_title")).show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.label(strong(t(match stage {
                        Stage::Downloading => "update.stage.downloading",
                        Stage::Verifying => "update.stage.verifying",
                        Stage::Installing => "update.stage.installing",
                    })));
                    ui.add(
                        egui::ProgressBar::new(if stage == Stage::Downloading { p } else { 1.0 })
                            .show_percentage()
                            .animate(true),
                    );
                    ui.label(dim(t("update.dont_close")));
                });
            }
            Upd::Failed(err) => {
                centered(t("update.failed_title")).show(ctx, |ui| {
                    ui.set_width(460.0);
                    ui.label(tf("update.failed", &[("err", err)]));
                    ui.horizontal(|ui| {
                        if secondary(ui, true, &t("update.open_page")).clicked() {
                            act = Some(Act::Open(format!(
                                "https://github.com/{}/releases/latest",
                                update::REPO
                            )));
                        }
                        if secondary(ui, true, &t("common.close")).clicked() {
                            act = Some(Act::Later);
                        }
                    });
                });
            }
        }
        match act {
            Some(Act::Install(rel)) => self.start_install(ctx, rel),
            Some(Act::Later) => self.upd = Upd::Idle,
            Some(Act::Skip(v)) => {
                self.settings.skipped_version = v;
                self.save();
                self.upd = Upd::Idle;
            }
            Some(Act::Open(url)) => {
                ctx.open_url(egui::OpenUrl::new_tab(url));
                self.upd = Upd::Idle;
            }
            None => {}
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // worker threads never touch the window; it looks for their results a few times a second
        let busy = self.job.is_some()
            || self.store_loading
            || self.startup_loading
            || matches!(self.upd, Upd::Installing);
        let time = ctx.input(|i| i.time);
        if std::mem::take(&mut self.celebrate) {
            self.celebrate_until = time + 2.4;
        }
        // a sprite sheet takes about 30 MB of video memory: keep it only while its page is open
        if self.page != Page::Dashboard {
            self.art.release(Clip::Dashboard);
        }
        if self.page != Page::Uninstall {
            self.art.release(Clip::Uninstall);
        }
        let lively = matches!(self.page, Page::Dashboard | Page::Uninstall)
            || self.welcome
            || self.celebrate_until > time;
        ctx.request_repaint_after(std::time::Duration::from_millis(if lively {
            40
        } else if busy {
            100
        } else {
            500
        }));
        if self.sys_at.elapsed().as_secs() >= 2 {
            self.sys_dark = theme::system_is_dark();
            self.sys_at = std::time::Instant::now();
        }
        let want_dark = theme::wants_dark(&self.settings.theme, self.sys_dark);
        if want_dark != theme::is_dark() {
            theme::set_mode(&ctx, want_dark);
        }
        self.poll(&ctx);
        if !self.admin {
            egui::Panel::top("admin")
                .frame(
                    egui::Frame::new()
                        .fill(WARN().linear_multiply(0.16))
                        .inner_margin(egui::Margin::symmetric(14, 8)),
                )
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t("common.not_admin")).color(WARN()));
                        if secondary(ui, true, &t("common.restart_admin")).clicked()
                            && sys::relaunch_as_admin()
                        {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                });
        }
        egui::Panel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(PANEL())
                    .stroke(egui::Stroke::new(1.0, STROKE()))
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    // developer on the left (the name links to his site), sponsor on the right
                    ui.label(dim(format!("{}:", t("footer.developer"))));
                    ui.hyperlink_to("@Slaweally", "https://comez.dev");
                    if self.job.is_some() || !self.message.is_empty() {
                        ui.label(dim("·"));
                    }
                    if let Some(j) = &self.job {
                        ui.spinner();
                        ui.label(j.status.lock().map(|s| s.clone()).unwrap_or_default());
                    } else {
                        ui.label(dim(&self.message));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.hyperlink_to("Megabre", "https://megabre.com");
                        ui.label(dim(format!("{}:", t("footer.sponsor"))));
                    });
                });
            });
        egui::Panel::left("nav")
            .exact_size(210.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(PANEL())
                    .inner_margin(egui::Margin::symmetric(10, 6)),
            )
            .show(ui, |ui| self.nav(ui));
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG())
                    .inner_margin(egui::Margin::symmetric(24, 14)),
            )
            .show(ui, |ui| match self.page {
                Page::Dashboard => self.dashboard_page(ui),
                Page::Cleaner => self.cleaner_page(ui),
                Page::Registry => self.registry_page(ui),
                Page::Uninstall => self.uninstall_page(ui),
                Page::Startup => self.startup_page(ui),
                Page::DiskMap => self.diskmap_page(ui),
                Page::Tweaks => self.tweaks_page(ui),
                Page::Settings => self.settings_page(ui),
            });
        self.dialogs(&ctx);
        self.welcome_window(&ctx);
    }
}

/// Installed Store apps that the Win11Debloat list rates as removable, safe ones first.
fn bloat_candidates(programs: &[Program], with_optional: bool) -> Vec<&Program> {
    let mut v: Vec<&Program> = programs
        .iter()
        .filter(|p| p.kind == Kind::Store && !debloat::is_protected(&p.app_id))
        .filter(|p| match debloat::rating(&p.app_id) {
            Some((Rec::Safe, _)) => true,
            Some((Rec::Optional, _)) => with_optional,
            _ => false,
        })
        .collect();
    v.sort_by_key(|p| {
        (
            debloat::rating(&p.app_id).map(|r| r.0 != Rec::Safe),
            p.name.to_lowercase(),
        )
    });
    v
}

/// The program's icon at 26x26, or a coloured disc with its first letter when it has none.
/// Icons are read the first time their row is on screen.
fn icon_cell(
    ui: &mut egui::Ui,
    cache: &mut HashMap<String, Option<egui::TextureHandle>>,
    p: &Program,
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let tex = if p.icon.is_empty() {
        None
    } else {
        cache
            .entry(p.icon.clone())
            .or_insert_with(|| {
                crate::icons::load(&p.icon).map(|i| {
                    ui.ctx().load_texture(
                        &p.icon,
                        egui::ColorImage::from_rgba_unmultiplied([i.w, i.h], &i.px),
                        egui::TextureOptions::LINEAR,
                    )
                })
            })
            .as_ref()
    };
    match tex {
        Some(t) => {
            ui.painter().image(
                t.id(),
                rect.shrink(1.0),
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        None => {
            const DISCS: [[u8; 3]; 6] = [
                [70, 110, 190],
                [150, 95, 180],
                [190, 110, 70],
                [60, 140, 130],
                [170, 80, 100],
                [110, 130, 70],
            ];
            let c = DISCS[p
                .name
                .bytes()
                .fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize))
                % DISCS.len()];
            ui.painter().circle_filled(
                rect.center(),
                12.0,
                egui::Color32::from_rgb(c[0], c[1], c[2]),
            );
            let letter = p
                .name
                .chars()
                .find(|c| c.is_alphanumeric())
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default();
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                letter,
                egui::FontId::proportional(14.0),
                egui::Color32::WHITE,
            );
        }
    }
}

/// Starts fast and settles: 0 at the start, 1 at the end.
fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// A paw print: one pad and four toes.
fn paw(p: &egui::Painter, c: egui::Pos2, s: f32, color: egui::Color32) {
    p.add(egui::Shape::ellipse_filled(
        c + egui::vec2(0.0, s * 0.18),
        egui::vec2(s * 0.30, s * 0.24),
        color,
    ));
    for (dx, dy, r) in [
        (-0.34, -0.12, 0.11),
        (-0.12, -0.34, 0.115),
        (0.12, -0.34, 0.115),
        (0.34, -0.12, 0.11),
    ] {
        p.circle_filled(c + egui::vec2(dx * s, dy * s), r * s, color);
    }
}

/// Little stars rising around the rabbit after a clean-up. `life` goes from 1 to 0.
fn sparkles(p: &egui::Painter, rect: egui::Rect, time: f64, life: f32) {
    for i in 0..9 {
        let ph = ((time * 0.8 + i as f64 * 0.37) % 1.0) as f32;
        let x = rect.left() + rect.width() * (0.1 + 0.8 * ((i * 53 % 97) as f32 / 97.0));
        let y = rect.bottom() - rect.height() * (0.15 + 0.85 * ph);
        let a = ((1.0 - ph) * life * 255.0) as u8;
        let r = 3.0 + 3.0 * ((i % 3) as f32);
        let c = if i % 2 == 0 {
            egui::Color32::from_rgba_unmultiplied(255, 214, 90, a)
        } else {
            egui::Color32::from_rgba_unmultiplied(120, 230, 170, a)
        };
        let st = egui::Stroke::new(1.6, c);
        p.line_segment([egui::pos2(x - r, y), egui::pos2(x + r, y)], st);
        p.line_segment([egui::pos2(x, y - r), egui::pos2(x, y + r)], st);
    }
}

/// Three choices: follow Windows, dark or light. Returns true when the choice changed.
fn theme_picker(ui: &mut egui::Ui, mode: &mut String) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        for (value, key) in [
            ("system", "settings.theme_system"),
            ("dark", "settings.theme_dark"),
            ("light", "settings.theme_light"),
        ] {
            let on = mode.as_str() == value;
            let label = if on {
                strong(t(key)).color(ACCENT())
            } else {
                RichText::new(t(key))
            };
            let b = egui::Button::new(label)
                .fill(if on {
                    ACCENT().linear_multiply(0.14)
                } else {
                    CARD()
                })
                .corner_radius(8.0)
                .min_size(egui::vec2(110.0, 36.0));
            if ui.add(b).clicked() && !on {
                *mode = value.to_string();
                changed = true;
            }
        }
    });
    changed
}

const FULL_UV: egui::Rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));

/// A drive as a rabbit head that fills from the bottom: the fuller the drive, the higher the
/// colour climbs. Green, amber or red by how full it is. The card is a square that just fits it.
fn disk_card(ui: &mut egui::Ui, d: &disks::Disk, head: Option<&egui::TextureHandle>, k: f32) {
    const SIDE: f32 = 172.0;
    let used = d.used_fraction();
    let color = if used < 0.7 {
        ACCENT()
    } else if used < 0.9 {
        WARN()
    } else {
        DANGER()
    };
    egui::Frame::new()
        .fill(CARD())
        .stroke(egui::Stroke::new(1.0, STROKE()))
        .corner_radius(12.0)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            // a card is a column, whatever row it is placed in
            ui.vertical(|ui| {
                ui.set_width(SIDE - 22.0);
                ui.set_height(SIDE - 6.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(SIDE - 22.0, 96.0), egui::Sense::hover());
                if let Some(tex) = head {
                    let [tw, th] = tex.resolution();
                    let size = egui::vec2(96.0 * tw as f32 / th as f32, 96.0);
                    let at = egui::Rect::from_center_size(rect.center(), size);
                    let p = ui.painter();
                    // the whole head, faint, then the same head again from the water line down
                    p.image(
                        tex.id(),
                        at,
                        FULL_UV,
                        egui::Color32::WHITE.gamma_multiply(if theme::is_dark() {
                            0.26
                        } else {
                            0.4
                        }),
                    );
                    let top = at.bottom() - at.height() * used * k;
                    let clip = egui::Rect::from_min_max(egui::pos2(at.left(), top), at.max);
                    p.with_clip_rect(clip).image(
                        tex.id(),
                        at,
                        FULL_UV,
                        egui::Color32::WHITE.lerp_to_gamma(color, 0.55),
                    );
                }
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(format!("{}%", (used * k * 100.0).round() as u32))
                            .size(20.0)
                            .family(theme::semibold())
                            .color(color),
                    );
                });
                let name = if d.label.is_empty() {
                    d.letter.clone()
                } else {
                    format!("{}  {}", d.letter, d.label)
                };
                ui.add(egui::Label::new(strong(&name).size(13.0)).truncate());
                let free = tf(
                    "dash.disk_free",
                    &[("free", &fmt_size(d.free)), ("total", &fmt_size(d.total))],
                );
                ui.add(egui::Label::new(
                    RichText::new(&free).size(11.5).color(DIM()),
                ));
            });
        });
}

/// A thin bar with a caption and the percentage, for live load figures.
fn meter(ui: &mut egui::Ui, label: &str, frac: f32, width: f32) {
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(12.0).color(DIM()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("{}%", (frac * 100.0).round() as u32)).size(12.0));
            });
        });
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 7.0), egui::Sense::hover());
        let color = if frac < 0.7 {
            ACCENT()
        } else if frac < 0.9 {
            WARN()
        } else {
            DANGER()
        };
        ui.painter().rect_filled(rect, 3.5, STROKE());
        let mut fill = rect;
        fill.set_width((rect.width() * frac.clamp(0.0, 1.0)).max(if frac > 0.0 {
            5.0
        } else {
            0.0
        }));
        ui.painter().rect_filled(fill, 3.5, color);
    });
}

/// A small smiley, for the slogan. `size` is its diameter.
fn smiley(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let p = ui.painter();
    let (c, r) = (rect.center(), size / 2.0 - 0.5);
    p.circle_filled(c, r, egui::Color32::from_rgb(255, 204, 64));
    p.circle_stroke(
        c,
        r,
        egui::Stroke::new(1.0, egui::Color32::from_rgb(214, 150, 20)),
    );
    let eye = egui::Color32::from_rgb(70, 44, 18);
    p.circle_filled(c + egui::vec2(-r * 0.36, -r * 0.2), r * 0.13, eye);
    p.circle_filled(c + egui::vec2(r * 0.36, -r * 0.2), r * 0.13, eye);
    let smile: Vec<egui::Pos2> = (0..=10)
        .map(|i| {
            let a = std::f32::consts::PI * (0.15 + 0.7 * i as f32 / 10.0);
            c + egui::vec2(a.cos() * r * 0.55, a.sin() * r * 0.5 + r * 0.05)
        })
        .collect();
    p.add(egui::Shape::line(
        smile,
        egui::Stroke::new((size * 0.09).max(1.0), eye),
    ));
}

// ---------------------------------------------------------------------- Deleter window

enum DelState {
    Ready,
    Working,
    Finished(Outcome),
}

struct DeleterApp {
    path: PathBuf,
    protected: Option<&'static str>,
    lockers: Arc<Mutex<Option<Vec<Locker>>>>,
    close: bool,
    state: DelState,
    step: Arc<Mutex<String>>,
    result: Arc<Mutex<Option<Outcome>>>,
    art: Art,
}

impl DeleterApp {
    fn new(cc: &eframe::CreationContext, path: PathBuf) -> Self {
        let s = settings::load();
        theme::apply(
            &cc.egui_ctx,
            theme::wants_dark(&s.theme, theme::system_is_dark()),
        );
        let lockers = Arc::new(Mutex::new(None));
        let (l, p) = (lockers.clone(), path.clone());
        std::thread::spawn(move || {
            let found = deleter::lockers(&p);
            if let Ok(mut g) = l.lock() {
                *g = Some(found);
            }
        });
        Self {
            protected: deleter::protected_reason(&path),
            path,
            lockers,
            close: true,
            state: DelState::Ready,
            step: Arc::new(Mutex::new(String::new())),
            result: Arc::new(Mutex::new(None)),
            art: Art::new(),
        }
    }
}

impl eframe::App for DeleterApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        if matches!(self.state, DelState::Working)
            && let Some(r) = self.result.lock().ok().and_then(|mut g| g.take())
        {
            self.state = DelState::Finished(r);
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG())
                    .inner_margin(egui::Margin::same(22)),
            )
            .show(ui, |ui| {
                let pose = match &self.state {
                    DelState::Ready => "idle",
                    DelState::Working => "clean",
                    DelState::Finished(Outcome::Failed(_)) => "scan",
                    DelState::Finished(_) => "done",
                };
                ui.horizontal(|ui| {
                    ui.label(strong(t("deleter.title")).size(22.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        if let Some(tex) = self.art.still(&ctx, pose) {
                            art::show_still(ui, tex, 84.0);
                        }
                    });
                });
                ui.add_space(6.0);
                card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(dim(t(if self.path.is_dir() {
                        "deleter.folder"
                    } else {
                        "deleter.file"
                    })));
                    ui.label(strong(self.path.display().to_string()));
                });
                ui.add_space(8.0);
                if let Some(why) = self.protected {
                    ui.label(RichText::new(t(why)).color(DANGER()));
                    if secondary(ui, true, &t("common.close")).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    return;
                }
                match &self.state {
                    DelState::Ready => {
                        let lockers = self.lockers.lock().ok().and_then(|g| g.clone());
                        match &lockers {
                            None => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(dim(t("deleter.checking")));
                                });
                            }
                            Some(l) if l.is_empty() => {
                                ui.label(dim(t("deleter.no_lockers")));
                            }
                            Some(l) => {
                                ui.label(strong(t("deleter.locked_by")));
                                for x in l {
                                    ui.label(format!(
                                        "  {}  (PID {}){}",
                                        x.name,
                                        x.pid,
                                        if x.protected {
                                            format!("  - {}", t("deleter.cannot_close"))
                                        } else {
                                            String::new()
                                        }
                                    ));
                                }
                                ui.checkbox(&mut self.close, t("deleter.close_programs"));
                            }
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new(t("deleter.warning")).color(WARN()));
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if primary(ui, lockers.is_some(), &t("deleter.delete")).clicked() {
                                self.state = DelState::Working;
                                let (path, close, step, result) = (
                                    self.path.clone(),
                                    self.close,
                                    self.step.clone(),
                                    self.result.clone(),
                                );
                                std::thread::spawn(move || {
                                    let r = deleter::delete(&path, close, &|s| {
                                        if let Ok(mut g) = step.lock() {
                                            *g = s.to_string();
                                        }
                                    });
                                    if let Ok(mut g) = result.lock() {
                                        *g = Some(r);
                                    }
                                });
                            }
                            if secondary(ui, true, &t("common.cancel")).clicked() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        });
                    }
                    DelState::Working => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(t(&self.step.lock().map(|s| s.clone()).unwrap_or_default()));
                        });
                    }
                    DelState::Finished(o) => {
                        let (text, color) = match o {
                            Outcome::Deleted => (t("deleter.done"), ACCENT()),
                            Outcome::Scheduled => (t("deleter.scheduled"), WARN()),
                            Outcome::Failed(k) => (t_or(k, k), DANGER()),
                        };
                        ui.label(strong(text).color(color).size(17.0));
                        if secondary(ui, true, &t("common.close")).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                }
            });
    }
}

/// Colors for the treemap blocks: mid-dark so white text reads on every one of them.
const BLOCKS: [egui::Color32; 8] = [
    egui::Color32::from_rgb(52, 120, 200),
    egui::Color32::from_rgb(46, 150, 120),
    egui::Color32::from_rgb(200, 110, 60),
    egui::Color32::from_rgb(140, 90, 190),
    egui::Color32::from_rgb(190, 80, 110),
    egui::Color32::from_rgb(70, 140, 160),
    egui::Color32::from_rgb(160, 130, 50),
    egui::Color32::from_rgb(90, 110, 190),
];

/// Draws the treemap of a scan: one block per direct child, area in proportion to its size. Hover shows
/// the path and size. Returns the folder the user clicked, to look inside it. Draws only; changes nothing.
fn treemap(ui: &mut egui::Ui, res: &crate::diskmap::Result) -> Option<PathBuf> {
    let (area, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 260.0),
        egui::Sense::hover(),
    );
    let sizes: Vec<u64> = res.children.iter().map(|c| c.size).collect();
    let rects = crate::diskmap::layout(&sizes, area.width(), area.height());
    let total = res.children.iter().map(|c| c.size).sum::<u64>().max(1);
    let mut clicked = None;
    for (i, (c, r)) in res.children.iter().zip(&rects).enumerate() {
        let rect =
            egui::Rect::from_min_size(area.min + egui::vec2(r[0], r[1]), egui::vec2(r[2], r[3]))
                .shrink(1.0);
        if rect.width() < 2.0 || rect.height() < 2.0 {
            continue;
        }
        let other = c.path.as_os_str().is_empty();
        let folder = !other && c.path.is_dir();
        let resp = ui.interact(
            rect,
            ui.make_persistent_id(("treemap", i)),
            egui::Sense::click(),
        );
        let base = if other {
            egui::Color32::from_rgb(90, 96, 108)
        } else {
            BLOCKS[i % BLOCKS.len()]
        };
        let fill = if resp.hovered() {
            base.lerp_to_gamma(egui::Color32::WHITE, 0.18)
        } else {
            base
        };
        ui.painter().rect_filled(rect, 4.0, fill);
        if rect.width() > 64.0 && rect.height() > 34.0 {
            let name = if other {
                t("diskmap.other")
            } else {
                c.path.file_name().map_or_else(
                    || c.path.display().to_string(),
                    |n| n.to_string_lossy().into(),
                )
            };
            let p = ui.painter().with_clip_rect(rect.shrink(2.0));
            let font = egui::FontId::proportional(13.0);
            p.text(
                rect.min + egui::vec2(6.0, 5.0),
                egui::Align2::LEFT_TOP,
                name,
                font.clone(),
                egui::Color32::WHITE,
            );
            p.text(
                rect.min + egui::vec2(6.0, 21.0),
                egui::Align2::LEFT_TOP,
                fmt_size(c.size),
                egui::FontId::proportional(12.0),
                egui::Color32::from_white_alpha(210),
            );
        }
        let pct = (c.size as f64 * 100.0 / total as f64).round().to_string();
        let tip = if other {
            tf(
                "diskmap.other_tip",
                &[("size", &fmt_size(c.size)), ("pct", &pct)],
            )
        } else {
            tf(
                "diskmap.block_tip",
                &[
                    ("path", &c.path.display().to_string()),
                    ("size", &fmt_size(c.size)),
                    ("pct", &pct),
                ],
            )
        };
        let resp = resp.on_hover_text(tip);
        if folder
            && resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
        {
            clicked = Some(c.path.clone());
        }
    }
    clicked
}
