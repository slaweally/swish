//! The setup and uninstall windows (`swish.exe` run for the first time, and `--uninstall`).
//! Same look as the app; the work itself is in install.rs and runs on a background thread.
use crate::art::{self, Art};
use crate::i18n::{self, t, tf};
use crate::install::{self, Opts};
use crate::settings;
use crate::theme::{self, ACCENT, BG, DANGER, WARN, card, dim, primary, secondary, strong};
use eframe::egui::{self, RichText};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

type Shared = Arc<Mutex<(Vec<String>, Option<Result<(), String>>)>>;

#[derive(PartialEq)]
enum Step {
    Welcome,
    Options,
    Working,
    Done,
}

struct Wizard {
    /// Some(folder) = removing the copy installed there.
    uninstall: Option<PathBuf>,
    step: Step,
    opts: Opts,
    settings: settings::Settings,
    remove_settings: bool,
    launch: bool,
    job: Shared,
    art: Art,
}

fn open(title: &str, app: Wizard) {
    if std::env::var_os("WGPU_BACKEND").is_none() {
        // SAFETY: called on the main thread before any other thread exists
        unsafe { std::env::set_var("WGPU_BACKEND", "dx12") };
    }
    let o = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([560.0, 460.0])
            .with_resizable(false)
            .with_icon(egui::IconData {
                rgba: crate::mascot::icon_rgba(64),
                width: 64,
                height: 64,
            }),
        ..Default::default()
    };
    let _ = eframe::run_native(
        title,
        o,
        Box::new(|cc| {
            theme::apply(
                &cc.egui_ctx,
                theme::wants_dark(&app.settings.theme, theme::system_is_dark()),
            );
            Ok(Box::new(app))
        }),
    );
}

fn make(uninstall: Option<PathBuf>) -> Wizard {
    let settings = settings::load();
    i18n::set(&settings.language);
    Wizard {
        uninstall,
        step: Step::Welcome,
        opts: Opts::new(),
        settings,
        remove_settings: true,
        launch: true,
        job: Arc::new(Mutex::new((vec![], None))),
        art: Art::new(),
    }
}

pub fn run_install() {
    open("Swish Setup", make(None));
}

pub fn run_uninstall(dir: PathBuf) {
    open("Swish Uninstall", make(Some(dir)));
}

impl Wizard {
    fn start(&mut self) {
        self.step = Step::Working;
        let (job, opts, dir, rm) = (
            self.job.clone(),
            self.opts.clone(),
            self.uninstall.clone(),
            self.remove_settings,
        );
        std::thread::spawn(move || {
            let log = |k: &str| {
                if let Ok(mut g) = job.lock() {
                    g.0.push(k.to_string());
                }
                std::thread::sleep(std::time::Duration::from_millis(250)); // so each step can be read
            };
            let r = match &dir {
                Some(d) => install::uninstall(d, rm, &log),
                None => {
                    install::remove_old_msi();
                    install::install(&opts, &log)
                }
            };
            if r.is_ok() && dir.is_some() {
                install::delete_temp_copy_later();
            }
            if let Ok(mut g) = job.lock() {
                g.1 = Some(r);
            }
        });
    }

    fn language_box(&mut self, ui: &mut egui::Ui) {
        let langs = i18n::available();
        let current = langs
            .iter()
            .find(|l| l.code == self.settings.language)
            .map(|l| l.name.clone())
            .unwrap_or_else(|| t("settings.language_auto"));
        let mut chosen = None;
        egui::ComboBox::from_id_salt("lang")
            .selected_text(current)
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
                for l in &langs {
                    if ui
                        .selectable_label(self.settings.language == l.code, &l.name)
                        .clicked()
                    {
                        chosen = Some(l.code.clone());
                    }
                }
            });
        if let Some(c) = chosen {
            i18n::set(&c);
            self.settings.language = c;
            self.settings.save();
        }
    }
}

impl eframe::App for Wizard {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        let removing = self.uninstall.is_some();
        if self.step == Step::Working && self.job.lock().is_ok_and(|g| g.1.is_some()) {
            self.step = Step::Done;
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG())
                    .inner_margin(egui::Margin::same(22)),
            )
            .show(ui, |ui| {
                let pose = match self.step {
                    Step::Welcome => "hello",
                    Step::Options => "idle",
                    Step::Working => "clean",
                    Step::Done => "done",
                };
                ui.horizontal(|ui| {
                    ui.label(
                        strong(t(if removing {
                            "uninstall.title"
                        } else {
                            "install.title"
                        }))
                        .size(22.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        if let Some(tex) = self.art.still(&ctx, pose) {
                            art::show_still(ui, tex, 96.0);
                        }
                    });
                });
                ui.add_space(6.0);
                match self.step {
                    Step::Welcome => self.welcome(ui, removing),
                    Step::Options => self.options(ui),
                    Step::Working => self.working(ui),
                    Step::Done => self.done(ui, &ctx, removing),
                }
            });
    }
}

impl Wizard {
    fn welcome(&mut self, ui: &mut egui::Ui, removing: bool) {
        if removing {
            ui.label(t("uninstall.intro"));
            ui.add_space(8.0);
            ui.checkbox(&mut self.remove_settings, t("uninstall.remove_settings"));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if primary(ui, true, &t("uninstall.button")).clicked() {
                    self.start();
                }
                if secondary(ui, true, &t("common.cancel")).clicked() {
                    ui.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            return;
        }
        ui.label(t("install.intro"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(dim(t("settings.language")));
            self.language_box(ui);
        });
        ui.add_space(8.0);
        card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(dim(t("install.license")));
        });
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if primary(ui, true, &t("install.install")).clicked() {
                self.step = Step::Options;
            }
            if secondary(ui, true, &t("install.portable")).clicked() {
                self.settings.install_asked = true;
                self.settings.save();
                if let Ok(me) = std::env::current_exe() {
                    let _ = std::process::Command::new(me).spawn();
                }
                ui.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
        ui.add_space(4.0);
        ui.label(dim(t("install.portable_hint")));
    }

    fn options(&mut self, ui: &mut egui::Ui) {
        ui.label(strong(t("install.where")));
        let mut dir = self.opts.dir.display().to_string();
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::TextEdit::singleline(&mut dir)
                        .desired_width(ui.available_width() - 110.0),
                )
                .changed()
            {
                self.opts.dir = PathBuf::from(&dir);
            }
            if secondary(ui, true, &t("install.browse")).clicked()
                && let Some(p) = rfd::FileDialog::new().pick_folder()
            {
                // a chosen folder gets its own "Swish" subfolder so nothing else is mixed in
                self.opts.dir = p.join("Swish");
            }
        });
        let problem = install::dir_problem(&self.opts.dir);
        if let Some(k) = problem {
            ui.label(RichText::new(t(k)).color(DANGER()));
        }
        ui.add_space(8.0);
        ui.checkbox(&mut self.opts.start_menu, t("install.opt.start_menu"));
        ui.checkbox(&mut self.opts.desktop, t("install.opt.desktop"));
        ui.checkbox(&mut self.opts.deleter, t("install.opt.deleter"));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if primary(ui, problem.is_none(), &t("install.install")).clicked() {
                self.start();
            }
            if secondary(ui, true, &t("install.back")).clicked() {
                self.step = Step::Welcome;
            }
        });
    }

    fn working(&mut self, ui: &mut egui::Ui) {
        let log = self.job.lock().map(|g| g.0.clone()).unwrap_or_default();
        let prefix = if self.uninstall.is_some() {
            "uninstall"
        } else {
            "install"
        };
        let all: Vec<String> = if self.uninstall.is_some() {
            vec![
                "uninstall.step.files".into(),
                "uninstall.step.settings".into(),
            ]
        } else {
            ["copy", "shortcuts", "register", "manifest"]
                .iter()
                .map(|s| format!("{prefix}.step.{s}"))
                .collect()
        };
        ui.add(
            egui::ProgressBar::new(log.len() as f32 / all.len() as f32)
                .desired_width(ui.available_width())
                .animate(true),
        );
        ui.add_space(8.0);
        for (i, k) in all.iter().enumerate() {
            let state = if i + 1 < log.len() {
                "✔"
            } else if i < log.len() {
                "…"
            } else {
                " "
            };
            ui.label(format!("{state}  {}", t(k)));
        }
    }

    fn done(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context, removing: bool) {
        let r = self.job.lock().ok().and_then(|g| g.1.clone());
        match r {
            Some(Ok(())) => {
                ui.label(
                    strong(t(if removing {
                        "uninstall.done"
                    } else {
                        "install.done"
                    }))
                    .color(ACCENT())
                    .size(17.0),
                );
                if !removing {
                    ui.add_space(8.0);
                    ui.checkbox(&mut self.launch, t("install.launch"));
                    ui.label(dim(tf(
                        "install.location",
                        &[("dir", &self.opts.dir.display().to_string())],
                    )));
                }
            }
            Some(Err(e)) => {
                ui.label(strong(t("install.failed")).color(DANGER()).size(17.0));
                ui.label(RichText::new(e).color(WARN()));
            }
            None => {}
        }
        ui.add_space(14.0);
        if primary(ui, true, &t("common.close")).clicked() {
            let ok = self.job.lock().is_ok_and(|g| matches!(g.1, Some(Ok(()))));
            if ok && !removing && self.launch {
                let _ = std::process::Command::new(self.opts.dir.join("swish.exe")).spawn();
            }
            ui.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
