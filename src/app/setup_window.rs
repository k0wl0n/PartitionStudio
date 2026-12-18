//! The installer and uninstaller window: a short wizard (welcome, options, installing, finished) and a
//! one-page uninstall confirmation, in the program's own black style.

use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui::{self, Align, Color32, Layout, RichText, Ui, Vec2};

use super::about_page::app_mark;
use super::settings_page::switch;
use super::widgets::{bold, card_frame, pill};
use crate::setup::{self, Installed, Plan, Scope};

const BG: Color32 = super::BACKGROUND;
const TEXT: Color32 = super::LABEL;
const MUTED: Color32 = super::DETAIL_TEXT;
const ACCENT: Color32 = super::ACCENT;
const GREEN: Color32 = super::COLOR_SIMPLE;
const RED: Color32 = super::COLOR_RAID5;
const ORANGE: Color32 = super::COLOR_SPANNED;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Install,
    Uninstall,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Welcome,
    Options,
    Working,
    Done,
}

pub struct SetupApp {
    mode: Mode,
    step: Step,
    plan: Plan,
    launch_after: bool,
    remove_data: bool,
    admin: bool,
    /// The installation found on this PC (install: one being replaced; uninstall: the one to remove).
    existing: Option<Installed>,
    source: PathBuf,
    worker: Option<mpsc::Receiver<Result<Vec<String>, String>>>,
    outcome: Option<Result<Vec<String>, String>>,
    error: Option<String>,
    screenshot: Option<(PathBuf, u32)>,
}

/// Opens the installer or uninstaller window.
pub fn run(mode: Mode, all_users: bool, screenshot: Option<PathBuf>) -> eframe::Result<()> {
    let title = match mode {
        Mode::Install => "Partition Studio Setup",
        Mode::Uninstall => "Uninstall Partition Studio",
    };
    let mut viewport = egui::ViewportBuilder::default().with_title(title).with_icon(crate::window_icon()).with_inner_size([640.0, 640.0]).with_resizable(false);
    if screenshot.is_some() {
        viewport = viewport.with_active(false).with_window_level(egui::WindowLevel::AlwaysOnBottom);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(title, options, Box::new(move |cc| Ok(Box::new(SetupApp::new(cc, mode, all_users, screenshot)))))
}

/// Installs or uninstalls without a window (`--quiet`). Returns the process exit code.
pub fn run_quietly(mode: Mode, all_users: bool) -> i32 {
    let result = match mode {
        Mode::Install => {
            let plan = Plan { scope: if all_users { Scope::AllUsers } else { Scope::CurrentUser }, ..Plan::default() };
            std::env::current_exe().map_err(|e| e.to_string()).and_then(|source| setup::install(&plan, &source))
        }
        Mode::Uninstall => match setup::installation_to_remove() {
            Some(found) => setup::uninstall(&found, false).inspect(|_| setup::schedule_folder_removal(&found.folder)),
            None => Err("Partition Studio isn't installed.".into()),
        },
    };
    if result.is_ok() { 0 } else { 1 }
}

impl SetupApp {
    fn new(cc: &eframe::CreationContext<'_>, mode: Mode, all_users: bool, screenshot: Option<PathBuf>) -> Self {
        super::apply_style(&cc.egui_ctx);
        let existing = match mode {
            Mode::Install => setup::installed(),
            Mode::Uninstall => setup::installation_to_remove(),
        };
        let mut plan = Plan::default();
        if all_users || existing.as_ref().map(|e| e.scope == Scope::AllUsers).unwrap_or(false) {
            plan.scope = Scope::AllUsers;
        }
        // Started again as administrator to install for everyone: carry on at the options.
        let mut step = if all_users && mode == Mode::Install { Step::Options } else { Step::Welcome };
        // Picture previews only: PARTITION_STUDIO_SETUP_STEP=options|done.
        let mut outcome = None;
        if screenshot.is_some() {
            match std::env::var("PARTITION_STUDIO_SETUP_STEP").as_deref() {
                Ok("options") => step = Step::Options,
                Ok("done") => {
                    step = Step::Done;
                    outcome = Some(Ok(vec!["Copied the program to its folder".into(), "Added Partition Studio to the Start menu".into(), "Added a desktop shortcut".into(), "Added to Apps & features, where it can be uninstalled".into()]));
                }
                _ => {}
            }
        }
        SetupApp {
            mode,
            step,
            plan,
            launch_after: true,
            remove_data: false,
            admin: screenshot.is_none() && crate::real::is_admin(),
            existing,
            source: std::env::current_exe().unwrap_or_default(),
            worker: None,
            outcome,
            error: None,
            screenshot: screenshot.map(|p| (p, 0)),
        }
    }

    fn start_work(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        match self.mode {
            Mode::Install => {
                let plan = self.plan.clone();
                let source = self.source.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(setup::install(&plan, &source));
                    wake.request_repaint();
                });
            }
            Mode::Uninstall => {
                let Some(found) = self.existing.clone() else { return };
                let remove_data = self.remove_data;
                std::thread::spawn(move || {
                    let _ = tx.send(setup::uninstall(&found, remove_data));
                    wake.request_repaint();
                });
            }
        }
        self.worker = Some(rx);
        self.step = Step::Working;
    }

    /// Needs administrator rights it doesn't have: start again elevated, carrying the choice along.
    fn restart_elevated(&mut self, ctx: &egui::Context) {
        let args: &[&str] = match self.mode {
            Mode::Install => &["--setup", "--all-users"],
            Mode::Uninstall => &["--uninstall"],
        };
        match crate::real::restart_as_admin_with(args) {
            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => self.error = Some(format!("Couldn't restart as administrator: {e}")),
        }
    }

    fn finish(&mut self, ctx: &egui::Context) {
        let succeeded = matches!(self.outcome, Some(Ok(_)));
        match self.mode {
            Mode::Install if succeeded && self.launch_after => {
                if let Some(folder) = self.plan.scope.folder() {
                    setup::launch(&folder.join("partition-studio.exe"));
                }
            }
            Mode::Uninstall if succeeded => {
                if let Some(found) = &self.existing {
                    setup::schedule_folder_removal(&found.folder);
                }
            }
            _ => {}
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn header(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            app_mark(ui, 56.0);
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.add_space(4.0);
                let title = match self.mode {
                    Mode::Install => "Install Partition Studio",
                    Mode::Uninstall => "Uninstall Partition Studio",
                };
                ui.label(RichText::new(title).font(bold(24.0)).color(TEXT));
                ui.label(RichText::new(format!("Version {}", setup::VERSION)).size(12.5).color(MUTED));
            });
        });
        if self.mode == Mode::Install {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let current = match self.step {
                    Step::Welcome => 0,
                    Step::Options => 1,
                    Step::Working | Step::Done => 2,
                };
                for (i, name) in ["Welcome", "Options", "Install"].iter().enumerate() {
                    let color = if i <= current { ACCENT } else { MUTED };
                    let text = RichText::new(format!("{}  {name}", i + 1)).size(12.5).color(color);
                    ui.label(if i == current { text.strong() } else { text });
                    if i < 2 {
                        ui.label(RichText::new("›").size(12.5).color(MUTED));
                    }
                }
            });
        }
        ui.add_space(10.0);
    }

    fn welcome(&mut self, ui: &mut Ui) {
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Partitions, disk space and drive health in one app.").font(bold(15.0)).color(TEXT));
            ui.add_space(6.0);
            for line in [
                "Partitions: create, resize, move, format and more, previewed before anything is written.",
                "Disk Analyzer: ring chart and treemap of what fills each drive.",
                "Disk Health: health, temperature, S.M.A.R.T. and tests, watched from the notification area.",
            ] {
                ui.label(RichText::new(format!("•  {line}")).size(13.0).color(MUTED));
            }
            ui.add_space(6.0);
            ui.label(RichText::new("Your disks stay read-only until you turn on Real Disk Mode.").size(12.5).color(GREEN));
        });
        if let Some(found) = &self.existing {
            ui.add_space(10.0);
            card_frame().fill(super::theme::tint(ACCENT, 18)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let what = if found.version == setup::VERSION { "This version" } else { "Version " };
                let version = if found.version == setup::VERSION { String::new() } else { found.version.clone() };
                ui.label(RichText::new(format!("{what}{version} is already installed")).font(bold(13.5)).color(TEXT));
                ui.label(
                    RichText::new(format!("in {}. Continuing replaces it; your settings and history are kept.", found.folder.display()))
                        .size(12.5)
                        .color(MUTED),
                );
            });
        }
    }

    fn options(&mut self, ui: &mut Ui) {
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Install for").font(bold(14.5)).color(TEXT));
            ui.add_space(2.0);
            ui.spacing_mut().interact_size.y = 22.0;
            ui.radio_value(&mut self.plan.scope, Scope::CurrentUser, "Just me (no administrator rights needed)");
            ui.radio_value(&mut self.plan.scope, Scope::AllUsers, "Everyone on this PC (needs administrator rights)");
            ui.add_space(4.0);
            let folder = self.plan.scope.folder().map(|f| f.display().to_string()).unwrap_or_default();
            let size = setup::program_size(&self.source) as f64 / 1_048_576.0;
            ui.label(RichText::new(format!("Folder: {folder}")).size(12.0).color(MUTED));
            ui.label(RichText::new(format!("Space needed: {size:.1} MB")).size(12.0).color(MUTED));
        });
        ui.add_space(10.0);
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let rows: [(&str, &str, &mut bool); 4] = [
                ("Start menu shortcut", "Find it by typing its name in Start.", &mut self.plan.start_menu),
                ("Desktop shortcut", "", &mut self.plan.desktop),
                ("Start with Windows", "Watch drive health from the notification area after you sign in.", &mut self.plan.start_with_windows),
                ("Open Partition Studio when finished", "", &mut self.launch_after),
            ];
            for (title, about, value) in rows {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 60.0);
                        ui.label(RichText::new(title).size(14.0).color(TEXT));
                        if !about.is_empty() {
                            ui.label(RichText::new(about).size(12.0).color(MUTED));
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        switch(ui, value, true);
                    });
                });
                ui.add_space(4.0);
            }
        });
    }

    fn uninstall_page(&mut self, ui: &mut Ui) {
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            match &self.existing {
                Some(found) => {
                    ui.label(RichText::new("Remove Partition Studio from this computer?").font(bold(15.0)).color(TEXT));
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("Installed in {}", found.folder.display())).size(12.5).color(MUTED));
                    ui.add_space(6.0);
                    for line in ["The program and its shortcuts", "Its Apps & features entry", "Starting with Windows (if it was on)"] {
                        ui.label(RichText::new(format!("•  {line}")).size(13.0).color(MUTED));
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new("Your disks, partitions and files are not touched.").size(12.5).color(GREEN));
                }
                None => {
                    ui.label(RichText::new("Partition Studio isn't installed on this computer.").font(bold(15.0)).color(TEXT));
                }
            }
        });
        if self.existing.is_some() {
            ui.add_space(10.0);
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 60.0);
                        ui.label(RichText::new("Also delete my settings and history").size(14.0).color(TEXT));
                        ui.label(RichText::new("Settings, the event log and temperature history. Leave off to keep them for a later install.").size(12.0).color(MUTED));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        switch(ui, &mut self.remove_data, true);
                    });
                });
            });
        }
    }

    fn working(&mut self, ui: &mut Ui) {
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spinner();
                let text = if self.mode == Mode::Install { "Installing…" } else { "Removing…" };
                ui.label(RichText::new(text).font(bold(15.0)).color(TEXT));
            });
            ui.label(RichText::new("Any running copy of Partition Studio is closed first.").size(12.5).color(MUTED));
        });
    }

    fn done(&mut self, ui: &mut Ui) {
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            match &self.outcome {
                Some(Ok(lines)) => {
                    let title = if self.mode == Mode::Install { "✔  Partition Studio is installed" } else { "✔  Partition Studio was removed" };
                    ui.label(RichText::new(title).font(bold(16.0)).color(GREEN));
                    ui.add_space(6.0);
                    for line in lines {
                        ui.label(RichText::new(format!("•  {line}")).size(13.0).color(MUTED));
                    }
                    if self.mode == Mode::Install {
                        ui.add_space(6.0);
                        ui.label(RichText::new("To remove it later, use Settings › Apps › Installed apps in Windows.").size(12.5).color(MUTED));
                    }
                }
                Some(Err(error)) => {
                    let title = if self.mode == Mode::Install { "Installing didn't finish" } else { "Uninstalling didn't finish" };
                    ui.label(RichText::new(title).font(bold(16.0)).color(RED));
                    ui.add_space(4.0);
                    ui.label(RichText::new(error).size(13.0).color(TEXT));
                }
                None => {}
            }
        });
    }

    fn buttons(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let needs_admin = match self.mode {
            Mode::Install => self.plan.scope.needs_admin(),
            Mode::Uninstall => self.existing.as_ref().map(|e| e.scope.needs_admin()).unwrap_or(false),
        };
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            match (self.mode, self.step) {
                (_, Step::Working) => {}
                (_, Step::Done) => {
                    let failed = matches!(self.outcome, Some(Err(_)));
                    if pill(ui, if failed { "Close" } else { "Finish" }, true, true).clicked() {
                        self.finish(ctx);
                    }
                    if failed && pill(ui, "‹ Back", false, true).clicked() {
                        self.outcome = None;
                        self.step = if self.mode == Mode::Install { Step::Options } else { Step::Welcome };
                    }
                }
                (Mode::Install, Step::Welcome) => {
                    if pill(ui, "Next ›", true, true).clicked() {
                        self.step = Step::Options;
                    }
                    if pill(ui, "Cancel", false, true).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                (Mode::Install, Step::Options) => {
                    let label = if needs_admin && !self.admin { "🛡 Install as Administrator" } else { "Install" };
                    if pill(ui, label, true, true).clicked() {
                        if needs_admin && !self.admin {
                            self.restart_elevated(ctx);
                        } else {
                            self.start_work(ctx);
                        }
                    }
                    if pill(ui, "‹ Back", false, true).clicked() {
                        self.step = Step::Welcome;
                    }
                }
                (Mode::Uninstall, _) => {
                    let can = self.existing.is_some();
                    let label = if needs_admin && !self.admin { "🛡 Uninstall as Administrator" } else { "Uninstall" };
                    if super::widgets::capsule(ui, label, super::widgets::Capsule::Danger, can, super::widgets::CAPSULE_REGULAR).clicked() {
                        if needs_admin && !self.admin {
                            self.restart_elevated(ctx);
                        } else {
                            self.start_work(ctx);
                        }
                    }
                    if pill(ui, "Cancel", false, true).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        });
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some((path, frames)) = &mut self.screenshot else { return };
        ctx.request_repaint();
        *frames += 1;
        if *frames == 60 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        let image = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = image {
            let [w, h] = image.size;
            let rgba: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
            if let Err(e) = image::save_buffer(&*path, &rgba, w as u32, h as u32, image::ColorType::Rgba8) {
                eprintln!("could not save screenshot: {e}");
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for SetupApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(rx) = &self.worker {
            if let Ok(result) = rx.try_recv() {
                self.outcome = Some(result);
                self.worker = None;
                self.step = Step::Done;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        // Closing the window after a successful uninstall still tidies the program folder away.
        if ctx.input(|i| i.viewport().close_requested()) && self.mode == Mode::Uninstall && matches!(self.outcome, Some(Ok(_))) {
            if let Some(found) = &self.existing {
                setup::schedule_folder_removal(&found.folder);
            }
        }

        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(BG).inner_margin(egui::Margin::same(24))).show(ui, |ui| {
            self.header(ui);
            let footer = 44.0;
            let body_height = (ui.available_height() - footer).max(100.0);
            ui.allocate_ui(Vec2::new(ui.available_width(), body_height), |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match (self.mode, self.step) {
                    (_, Step::Working) => self.working(ui),
                    (_, Step::Done) => self.done(ui),
                    (Mode::Install, Step::Welcome) => self.welcome(ui),
                    (Mode::Install, Step::Options) => self.options(ui),
                    (Mode::Uninstall, _) => self.uninstall_page(ui),
                });
            });
            if let Some(error) = &self.error {
                ui.label(RichText::new(error).size(12.5).color(ORANGE));
            }
            ui.add_space(8.0);
            self.buttons(ui, &ctx);
        });
        self.handle_screenshot(&ctx);
    }
}
