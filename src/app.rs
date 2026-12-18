mod about_page;
mod analyzer_page;
mod health_page;
mod settings_page;
pub mod setup_window;
mod treemap;
mod dialogs;
mod theme;
mod widgets;

use std::path::PathBuf;
use std::sync::mpsc;

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Key, Layout, Margin, Pos2, Rect, RichText, Sense, Shadow, Stroke, StrokeKind, Ui, Vec2};

use crate::model::*;
use crate::ops::OpResult;
use crate::real::{self, RealStep};
use widgets::*;

// Partition colours are the theme's accents, in a fixed legend order.
pub const COLOR_PRIMARY: Color32 = theme::BLUE;
pub const COLOR_LOGICAL: Color32 = theme::CYAN;
pub const COLOR_SIMPLE: Color32 = theme::GREEN;
pub const COLOR_SPANNED: Color32 = theme::ORANGE;
pub const COLOR_STRIPED: Color32 = theme::PURPLE;
pub const COLOR_MIRRORED: Color32 = theme::YELLOW;
pub const COLOR_RAID5: Color32 = theme::RED;
pub const COLOR_UNALLOCATED: Color32 = Color32::from_gray(0x3A);

// Older names the pages use, mapped onto the theme.
const ACCENT: Color32 = theme::ACCENT;
const BACKGROUND: Color32 = theme::ISLAND;
const CARD: Color32 = theme::SURFACE;
const SEPARATOR: Color32 = theme::BORDER;
const LABEL: Color32 = theme::TEXT;
const DETAIL_TEXT: Color32 = theme::TEXT_DIM;
const SELECT_FILL: Color32 = theme::tint(theme::ACCENT, 28);

const COLUMN_WIDTHS: [f32; 7] = [140.0, 80.0, 80.0, 80.0, 80.0, 190.0, 120.0];
const COLUMN_TITLES: [&str; 7] = ["Partition", "Capacity", "Used", "Unused", "File System", "Type", "Status"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Selection {
    disk: usize,
    /// Start offset of the selected block; None selects the whole disk.
    start: Option<u64>,
}

struct Pending {
    description: String,
    before: Vec<Disk>,
    /// Windows commands for Real Disk Mode, or why the change stays practice-only.
    real: Result<Vec<RealStep>, String>,
}

/// Progress messages from the thread that applies changes to real disks.
pub(crate) enum ApplyEvent {
    Started(usize, String),
    /// How far the running operation has got (0 to 1), with a short note.
    Progress(f32, String),
    Failed(usize, String),
    Finished,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Action {
    MoveResize,
    Extend,
    Split,
    Merge,
    Copy,
    Create,
    Delete,
    Format,
    Label,
    Letter,
    Cluster,
    Hide,
    Unhide,
    SetActive,
    SetInactive,
    SetPrimary,
    SetLogical,
    Serial,
    TypeId,
    Align,
    CheckFs,
    Explore,
    SurfaceTest,
    WipePartition,
    Properties,
    FatToNtfs,
    NtfsToFat,
    CopyDisk,
    DeleteAll,
    RebuildMbr,
    AlignAll,
    ToGpt,
    ToMbr,
    InitMbr,
    InitGpt,
    WipeDisk,
    DiskSurfaceTest,
    DiskProperties,
    MigrateOs,
    SpaceAnalyzer,
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Action::MoveResize => "Move/Resize Partition",
            Action::Extend => "Extend Partition",
            Action::Split => "Split Partition",
            Action::Merge => "Merge Partition",
            Action::Copy => "Copy Partition",
            Action::Create => "Create Partition",
            Action::Delete => "Delete Partition",
            Action::Format => "Format Partition",
            Action::Label => "Set Label",
            Action::Letter => "Change Letter",
            Action::Cluster => "Change Cluster Size",
            Action::Hide => "Hide Partition",
            Action::Unhide => "Unhide Partition",
            Action::SetActive => "Set Active",
            Action::SetInactive => "Set Inactive",
            Action::SetPrimary => "Set Partition as Primary",
            Action::SetLogical => "Set Partition as Logical",
            Action::Serial => "Change Serial Number",
            Action::TypeId => "Change Partition Type ID",
            Action::Align => "Align Partition",
            Action::CheckFs => "Check File System",
            Action::Explore => "Explore Partition",
            Action::SurfaceTest => "Surface Test",
            Action::WipePartition => "Wipe Partition",
            Action::Properties => "Partition Properties",
            Action::FatToNtfs => "Convert FAT to NTFS",
            Action::NtfsToFat => "Convert NTFS to FAT",
            Action::CopyDisk => "Copy Disk",
            Action::DeleteAll => "Delete All Partitions",
            Action::RebuildMbr => "Rebuild MBR",
            Action::AlignAll => "Align All Partitions",
            Action::ToGpt => "Convert MBR Disk to GPT Disk",
            Action::ToMbr => "Convert GPT Disk to MBR Disk",
            Action::InitMbr => "Initialize to MBR Disk",
            Action::InitGpt => "Initialize to GPT Disk",
            Action::WipeDisk => "Wipe Disk",
            Action::DiskSurfaceTest => "Surface Test",
            Action::DiskProperties => "Disk Properties",
            Action::MigrateOs => "Migrate OS to SSD/HD Wizard",
            Action::SpaceAnalyzer => "Disk Analyzer",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Action::MoveResize => "⬌",
            Action::Extend => "⏩",
            Action::Split => "✂",
            Action::Merge => "🔀",
            Action::Copy | Action::CopyDisk => "🗐",
            Action::Create => "✚",
            Action::Delete => "✖",
            Action::DeleteAll | Action::WipePartition | Action::WipeDisk => "🗑",
            Action::Format => "💾",
            Action::Label => "🏷",
            Action::Letter => "🔠",
            Action::Cluster => "📐",
            Action::Hide | Action::Unhide => "⛶",
            Action::SetActive | Action::SetInactive => "★",
            Action::SetPrimary | Action::SetLogical => "⬍",
            Action::Serial | Action::TypeId => "🔧",
            Action::Align | Action::AlignAll => "☰",
            Action::CheckFs => "✔",
            Action::Explore => "🔍",
            Action::SurfaceTest | Action::DiskSurfaceTest => "▣",
            Action::Properties | Action::DiskProperties => "ℹ",
            Action::FatToNtfs | Action::NtfsToFat | Action::ToGpt | Action::ToMbr => "🔄",
            Action::RebuildMbr => "⚒",
            Action::InitMbr | Action::InitGpt => "◎",
            Action::MigrateOs => "➡",
            Action::SpaceAnalyzer => "📊",
        }
    }
}

pub(crate) enum Dialog {
    Message { title: String, text: String },
    Create(CreateForm),
    Format { disk: usize, part: usize, fs: FileSystem, label: String, cluster: u32, error: String },
    Resize { disk: usize, part: usize, before: f64, size: f64, after: f64, min: f64, error: String },
    Extend { disk: usize, part: usize, source: Option<usize>, amount: f64, error: String },
    Split { disk: usize, part: usize, left: f64, error: String },
    Merge { disk: usize, part: usize, other: Option<usize>, error: String },
    CopyPart { disk: usize, part: usize, target: Option<(usize, u64, u64)>, error: String },
    Label { disk: usize, part: usize, text: String, error: String },
    Letter { disk: usize, part: usize, letter: Option<char>, error: String },
    Cluster { disk: usize, part: usize, cluster: u32, error: String },
    Serial { disk: usize, part: usize, text: String, error: String },
    TypeId { disk: usize, part: usize, text: String, error: String },
    Wipe { disk: usize, part: Option<usize>, method: usize },
    Properties { disk: usize, part: Option<usize> },
    Confirm { title: String, text: String, then: Action, disk: usize },
    SurfaceTest { title: String, cells: usize, done: usize, bad: Vec<usize>, running: bool },
    CheckFs { name: String, fix: bool, progress: f32, running: bool },
    CopyDisk { src: usize, dst: Option<usize>, fit: bool, error: String },
    /// `agreed`: the consequences box is ticked (needed for real disks); `show_terms`: the full terms are open.
    ApplyConfirm { agreed: bool, show_terms: bool },
    Applying { done: usize, total: usize, progress: f32 },
    ApplyingReal { current: usize, total: usize, text: String, step: Option<(f32, String)>, failed: Option<String>, finished: bool },
    /// Turning on Real Disk Mode without administrator rights: offers the restart that gets them.
    UnlockReal { error: String },
    ReloadConfirm,
    QuitConfirm,
}

impl Dialog {
    fn apply_confirm() -> Self {
        Dialog::ApplyConfirm { agreed: false, show_terms: false }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    Partitions,
    Analyzer,
    Health,
    Settings,
    About,
}

pub(crate) struct CreateForm {
    disk: usize,
    gap_start: u64,
    gap_size: u64,
    allow_primary: bool,
    allow_logical: bool,
    kind: PartKind,
    label: String,
    letter: Option<char>,
    fs: FileSystem,
    cluster: u32,
    before: f64,
    size: f64,
    after: f64,
    error: String,
}

struct ScreenshotState {
    path: PathBuf,
    frames: u32,
    requested: bool,
}

pub struct PartitionApp {
    /// Which page fills the window.
    page: Page,
    analyzer: analyzer_page::AnalyzerPage,
    health: health_page::HealthPage,
    settings_page: settings_page::SettingsPage,
    egui_ctx: egui::Context,
    disks: Vec<Disk>,
    pending: Vec<Pending>,
    selection: Selection,
    dialog: Option<Dialog>,
    show_action_panel: bool,
    show_legend: bool,
    map_on_top: bool,
    source_note: String,
    loading: Option<mpsc::Receiver<Result<Vec<Disk>, String>>>,
    screenshot: Option<ScreenshotState>,
    allow_close: bool,
    /// The layout on screen came from this computer's disks (not practice disks).
    real_disks_loaded: bool,
    /// Real Disk Mode: Apply runs the queued changes on the real disks.
    real_mode: bool,
    /// Running with administrator rights (asked for at start, see `main`).
    admin: bool,
    apply_events: Option<mpsc::Receiver<ApplyEvent>>,
    /// What the drive watcher noticed (see `drive_watch`).
    drive_changes: Option<mpsc::Receiver<String>>,
    /// A drive change not yet followed by a reload: it waits while changes are queued or a dialog is open.
    drives_changed: Option<String>,
    /// A short note after an automatic reload, shown for a few seconds.
    drive_notice: Option<(String, std::time::Instant)>,
}

const DRIVE_NOTICE_SECONDS: f32 = 6.0;

pub(crate) fn mb(bytes: u64) -> f64 {
    bytes as f64 / MIB as f64
}

pub(crate) fn bytes(mb_value: f64) -> u64 {
    (mb_value.max(0.0) * MIB as f64).round() as u64
}

fn kind_color(disk: &Disk, part: Option<&Partition>) -> Color32 {
    match part {
        None => COLOR_UNALLOCATED,
        Some(p) if disk.style == PartitionStyle::Mbr && p.kind == PartKind::Logical => COLOR_LOGICAL,
        Some(_) => COLOR_PRIMARY,
    }
}

fn type_text(disk: &Disk, part: Option<&Partition>) -> String {
    match (disk.style, part) {
        (PartitionStyle::Gpt, Some(p)) => format!("GPT ({})", p.type_name),
        (PartitionStyle::Gpt, None) => "GPT".to_string(),
        (PartitionStyle::Mbr, Some(p)) if p.kind == PartKind::Logical => "Logical".to_string(),
        (PartitionStyle::Mbr, Some(_)) => "Primary".to_string(),
        (PartitionStyle::Mbr, None) => "Logical".to_string(),
    }
}

fn spawn_reader(ctx: &egui::Context) -> mpsc::Receiver<Result<Vec<Disk>, String>> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(read_real_disks());
        ctx.request_repaint();
    });
    rx
}

impl PartitionApp {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>, background: bool) -> Self {
        let ctx = &cc.egui_ctx;
        apply_style(ctx);

        let practice = screenshot.is_some();
        let loading = if practice { None } else { Some(spawn_reader(ctx)) };
        // The drive monitor runs from the start, so alerts work even while the window is hidden.
        crate::events::set_quiet(practice);
        let repaint = ctx.clone();
        let monitor = crate::health::Monitor::start(move || repaint.request_repaint());
        let settings = crate::events::settings();
        // Started hidden, the tray icon is the only way back to the window, so it is always shown then.
        if !practice && (settings.tray_icon || background) {
            let wake = ctx.clone();
            crate::tray::start(move || wake.request_repaint());
        }
        let drive_changes = (!practice).then(|| {
            let (tx, rx) = mpsc::channel();
            let wake = ctx.clone();
            crate::drive_watch::start(move |text| {
                let _ = tx.send(text);
                wake.request_repaint();
            });
            rx
        });
        let start_page = if practice {
            Page::Partitions
        } else {
            match settings.start_page {
                crate::events::StartPage::Partitions => Page::Partitions,
                crate::events::StartPage::Analyzer => Page::Analyzer,
                crate::events::StartPage::Health => Page::Health,
            }
        };
        let disks = sample_disks();
        // Screenshot runs may preselect "disk:block" (e.g. "0:2") to picture a partition's actions.
        let selection = std::env::var("PARTITION_STUDIO_SELECT")
            .ok()
            .filter(|_| practice)
            .and_then(|text| {
                let (d, b) = text.split_once(':')?;
                let disk: usize = d.parse().ok()?;
                let block: usize = b.parse().ok()?;
                let start = disks.get(disk)?.segments().get(block)?.start;
                Some(Selection { disk, start: Some(start) })
            })
            .unwrap_or(Selection { disk: 0, start: None });
        let mut app = Self {
            disks,
            pending: Vec::new(),
            selection,
            dialog: None,
            show_action_panel: true,
            show_legend: true,
            map_on_top: true,
            source_note: if practice { "Practice disks".to_string() } else { "Reading your disks…".to_string() },
            loading,
            screenshot: screenshot.map(|path| ScreenshotState { path, frames: 0, requested: false }),
            allow_close: false,
            real_disks_loaded: false,
            real_mode: false,
            admin: !practice && real::is_admin(),
            apply_events: None,
            drive_changes,
            drives_changed: None,
            drive_notice: None,
            page: start_page,
            settings_page: settings_page::SettingsPage::new(),
            analyzer: analyzer_page::AnalyzerPage::new(),
            health: health_page::HealthPage::new(monitor),
            egui_ctx: ctx.clone(),
        };
        // Screenshot runs may also open a dialog ("create", "format", "resize") for a picture of it.
        if practice {
            let action = match std::env::var("PARTITION_STUDIO_DIALOG").as_deref() {
                Ok("create") => Some(Action::Create),
                Ok("format") => Some(Action::Format),
                Ok("resize") => Some(Action::MoveResize),
                _ => None,
            };
            if let Some(action) = action {
                app.start(action);
            }
            // PARTITION_STUDIO_DRIVE_CHANGE=<text> shows the notice after an automatic reload.
            if let Ok(text) = std::env::var("PARTITION_STUDIO_DRIVE_CHANGE") {
                app.drive_notice = Some((format!("{text} — disks reloaded."), std::time::Instant::now() + std::time::Duration::from_secs(3600)));
            }
            // "apply" pictures the dry-run version, "apply-real" the real-disk version with one change queued.
            match std::env::var("PARTITION_STUDIO_DIALOG").as_deref() {
                Ok("apply") => app.dialog = Some(Dialog::apply_confirm()),
                Ok("apply-real") => {
                    app.real_mode = true;
                    app.real_disks_loaded = true;
                    let before = app.disks.clone();
                    app.pending.push(Pending { description: "Change Drive Letter: Disk 1 Partition 5".into(), before, real: Ok(Vec::new()) });
                    app.dialog = Some(Dialog::apply_confirm());
                }
                _ => {}
            }
            // PARTITION_STUDIO_PAGE=analyzer opens the Disk Analyzer; PARTITION_STUDIO_SCAN=<folder> scans it.
            if std::env::var("PARTITION_STUDIO_PAGE").as_deref() == Ok("health") {
                app.page = Page::Health;
            }
            if std::env::var("PARTITION_STUDIO_PAGE").as_deref() == Ok("settings") {
                app.page = Page::Settings;
            }
            if std::env::var("PARTITION_STUDIO_PAGE").as_deref() == Ok("about") {
                app.page = Page::About;
            }
            if std::env::var("PARTITION_STUDIO_PAGE").as_deref() == Ok("analyzer") {
                app.page = Page::Analyzer;
                if let Ok(folder) = std::env::var("PARTITION_STUDIO_SCAN") {
                    let title = std::path::Path::new(&folder).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| folder.clone());
                    app.analyzer.start_scan(ctx, PathBuf::from(&folder), title, None);
                }
            }
        }
        app
    }

    // ---------- selection ----------

    fn selected_segment(&self) -> Option<Segment> {
        let disk = self.disks.get(self.selection.disk)?;
        disk.segment_at(self.selection.start?)
    }

    fn selected_part(&self) -> Option<(usize, usize)> {
        let seg = self.selected_segment()?;
        seg.part.map(|p| (self.selection.disk, p))
    }

    fn fix_selection(&mut self) {
        if self.disks.is_empty() {
            return;
        }
        if self.selection.disk >= self.disks.len() {
            self.selection = Selection { disk: 0, start: None };
        }
        if let Some(start) = self.selection.start {
            let segments = self.disks[self.selection.disk].segments();
            if !segments.iter().any(|s| s.start == start) {
                self.selection.start = segments.iter().min_by_key(|s| s.start.abs_diff(start)).map(|s| s.start);
            }
        }
    }

    // ---------- pending operations ----------

    fn commit(&mut self, op: impl FnOnce(&mut [Disk]) -> OpResult) -> Result<(), String> {
        let before = self.disks.clone();
        match op(&mut self.disks) {
            Ok(description) => {
                let real = real::plan(&description, &before, &self.disks);
                self.pending.push(Pending { description, before, real });
                self.fix_selection();
                Ok(())
            }
            Err(error) => {
                self.disks = before;
                Err(error)
            }
        }
    }

    fn commit_or_message(&mut self, op: impl FnOnce(&mut [Disk]) -> OpResult) {
        if let Err(error) = self.commit(op) {
            self.dialog = Some(Dialog::Message { title: "Partition Studio".into(), text: error });
        }
    }

    fn undo(&mut self) {
        if let Some(last) = self.pending.pop() {
            self.disks = last.before;
            self.fix_selection();
        }
    }

    fn discard(&mut self) {
        if !self.pending.is_empty() {
            self.disks = self.pending[0].before.clone();
            self.pending.clear();
            self.fix_selection();
        }
    }

    fn reload(&mut self, ctx: &egui::Context) {
        self.discard();
        self.loading = Some(spawn_reader(ctx));
        self.source_note = "Reading your disks…".to_string();
    }

    fn ask_reload(&mut self, ctx: &egui::Context) {
        if self.pending.is_empty() {
            self.reload(ctx);
        } else {
            self.dialog = Some(Dialog::ReloadConfirm);
        }
    }

    // ---------- which actions apply ----------

    fn partition_actions(&self, disk: usize, part: usize) -> Vec<Action> {
        let d = &self.disks[disk];
        let p = &d.partitions[part];
        let mut list = vec![
            Action::MoveResize,
            Action::Extend,
            Action::Split,
            Action::Merge,
            Action::Copy,
            Action::Format,
            Action::Delete,
            Action::Label,
            Action::Letter,
            Action::Cluster,
        ];
        if p.fs.is_fat() {
            list.push(Action::FatToNtfs);
        }
        if p.fs == FileSystem::Ntfs {
            list.push(Action::NtfsToFat);
        }
        list.push(if p.hidden { Action::Unhide } else { Action::Hide });
        if d.style == PartitionStyle::Mbr {
            if p.kind == PartKind::Primary {
                list.push(if p.active { Action::SetInactive } else { Action::SetActive });
                list.push(Action::SetLogical);
            } else {
                list.push(Action::SetPrimary);
            }
        }
        list.extend([
            Action::Serial,
            Action::TypeId,
            Action::Align,
            Action::CheckFs,
            Action::Explore,
            Action::SpaceAnalyzer,
            Action::SurfaceTest,
            Action::WipePartition,
            Action::Properties,
        ]);
        list
    }

    fn disk_actions(&self, disk: usize) -> Vec<Action> {
        let d = &self.disks[disk];
        let mut list = vec![Action::CopyDisk];
        list.push(match d.style {
            PartitionStyle::Mbr => Action::ToGpt,
            PartitionStyle::Gpt => Action::ToMbr,
        });
        if d.partitions.is_empty() {
            list.push(match d.style {
                PartitionStyle::Mbr => Action::InitGpt,
                PartitionStyle::Gpt => Action::InitMbr,
            });
        }
        list.extend([
            Action::DeleteAll,
            Action::AlignAll,
            Action::RebuildMbr,
            Action::WipeDisk,
            Action::DiskSurfaceTest,
            Action::DiskProperties,
        ]);
        list
    }

    // ---------- header ----------

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Partitions").font(bold(theme::DISPLAY)).color(LABEL));
                let summary = format!(
                    "{} disk{} · {}",
                    self.disks.len(),
                    if self.disks.len() == 1 { "" } else { "s" },
                    self.source_note
                );
                ui.label(RichText::new(summary).size(13.0).color(DETAIL_TEXT));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.menu_button(RichText::new("•••").font(bold(15.0)).color(theme::TEXT_DIM), |ui| self.more_menu(ui))
                    .response
                    .on_hover_text("More");
                if capsule(ui, "⟳ Reload", Capsule::Utility, true, CAPSULE_SMALL).clicked() {
                    self.ask_reload(ui.ctx());
                }
                let inspector = if self.show_action_panel { "Hide Tools" } else { "Show Tools" };
                if capsule(ui, inspector, Capsule::Utility, true, CAPSULE_SMALL).clicked() {
                    self.show_action_panel = !self.show_action_panel;
                }
                self.real_mode_pill(ui);
            });
        });
    }

    fn real_mode_pill(&mut self, ui: &mut Ui) {
        let (text, kind) = if self.real_mode { ("🔓 Real Disk Mode", Capsule::Danger) } else { ("🔒 Dry run", Capsule::Utility) };
        let hint = if self.real_mode {
            "Apply changes your real disks after you agree to the consequences. Click for a dry run instead."
        } else {
            "Changes stay on screen. Click to apply them to your real disks."
        };
        if capsule(ui, text, kind, true, CAPSULE_SMALL).on_hover_text(hint).clicked() {
            self.toggle_real_mode();
        }
    }

    /// The tab row at the top of every page: the open page is a capsule with its label, the others
    /// are icons. The selection glides between tabs.
    fn page_tabs(&mut self, ui: &mut Ui) {
        const TABS: [(Page, &str, &str); 5] = [
            (Page::Partitions, "🖴", "Partitions"),
            (Page::Analyzer, "📊", "Disk Analyzer"),
            (Page::Health, "❤", "Disk Health"),
            (Page::Settings, "⚙", "Settings"),
            (Page::About, "ℹ", "About"),
        ];
        let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::hover());
        let y = row.center().y;
        let mut x = row.left();
        let mut tabs = Vec::with_capacity(TABS.len());
        for (page, icon, label) in TABS {
            let label_galley = (self.page == page).then(|| ui.painter().layout_no_wrap(label.to_string(), bold(13.0), theme::TEXT));
            let width = label_galley.as_ref().map(|g| 34.0 + g.size().x + 14.0).unwrap_or(30.0);
            let rect = Rect::from_min_size(Pos2::new(x, y - 14.0), Vec2::new(width, 28.0));
            x += width + 2.0;
            tabs.push((page, icon, label, rect, label_galley));
        }

        let target = tabs.iter().find(|t| t.4.is_some()).map(|t| t.3).unwrap_or(Rect::NOTHING);
        let ctx = ui.ctx().clone();
        let left = ctx.animate_value_with_time(egui::Id::new("tab_selection_left"), target.left(), 0.22);
        let width = ctx.animate_value_with_time(egui::Id::new("tab_selection_width"), target.width(), 0.22);
        ui.painter().rect_filled(Rect::from_min_size(Pos2::new(left, target.top()), Vec2::new(width, 28.0)), 14.0, theme::SURFACE_HOVER);

        let mut picked = None;
        for (page, icon, label, rect, label_galley) in tabs {
            let response = ui.interact(rect, ui.id().with(("page_tab", label)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let painter = ui.painter();
            match label_galley {
                Some(galley) => {
                    painter.text(rect.left_center() + Vec2::new(20.0, 0.0), Align2::CENTER_CENTER, icon, FontId::proportional(15.0), theme::TEXT);
                    painter.galley(Pos2::new(rect.left() + 34.0, y - galley.size().y / 2.0), galley, theme::TEXT);
                }
                None => {
                    if response.hovered() {
                        painter.rect_filled(rect, 14.0, theme::SURFACE);
                    }
                    let color = if response.hovered() { theme::TEXT } else { theme::TEXT_DIM };
                    painter.text(rect.center(), Align2::CENTER_CENTER, icon, FontId::proportional(15.0), color);
                    if response.on_hover_text(label).clicked() {
                        picked = Some(page);
                    }
                }
            }
        }
        if let Some(page) = picked {
            self.page = page;
        }

        if self.page == Page::Partitions {
            return; // its own header already says this
        }
        let status = if self.real_mode { "Real Disk Mode" } else if self.real_disks_loaded { "Dry run" } else { "Practice disks" };
        let note = format!("{} disk{} · {status}", self.disks.len(), if self.disks.len() == 1 { "" } else { "s" });
        ui.painter().text(row.right_center(), Align2::RIGHT_CENTER, note, FontId::proportional(theme::FOOTNOTE), theme::TEXT_FAINT);
    }

    fn mode_note(&self) -> String {
        if self.real_mode {
            "Your disks - Real Disk Mode: Apply changes them".into()
        } else {
            "Your disks - dry run, nothing is written".into()
        }
    }

    /// Switches between Real Disk Mode and dry run in one click. Only turning it on without
    /// administrator rights needs a step: restarting with them.
    fn toggle_real_mode(&mut self) {
        if self.real_mode {
            self.real_mode = false;
        } else if !self.real_disks_loaded {
            self.dialog = Some(Dialog::Message {
                title: "Real Disk Mode".into(),
                text: "Real Disk Mode needs your real disks on screen. These are practice disks, so it can't be turned on.".into(),
            });
            return;
        } else if self.admin {
            self.real_mode = true;
        } else {
            self.dialog = Some(Dialog::UnlockReal { error: String::new() });
            return;
        }
        self.source_note = self.mode_note();
    }

    fn more_menu(&mut self, ui: &mut Ui) {
        let has_pending = !self.pending.is_empty();
        let disk = self.selection.disk;
        let mut chosen: Option<(Action, bool)> = None;
        ui.menu_button("General", |ui| {
            if ui.add_enabled(has_pending, egui::Button::new("Apply Changes").shortcut_text("Ctrl+A")).clicked() {
                self.dialog = Some(Dialog::apply_confirm());
            }
            if ui.add_enabled(has_pending, egui::Button::new("Undo Last Changes").shortcut_text("Ctrl+Z")).clicked() {
                self.undo();
            }
            if ui.add_enabled(has_pending, egui::Button::new("Discard All Changes").shortcut_text("Ctrl+D")).clicked() {
                self.discard();
            }
            if ui.add(egui::Button::new("Reload Disk").shortcut_text("F5")).clicked() {
                self.ask_reload(ui.ctx());
            }
            let label = if self.real_mode { "Turn Off Real Disk Mode" } else { "Real Disk Mode…" };
            if ui.button(label).clicked() {
                self.toggle_real_mode();
            }
            ui.separator();
            if ui.button("Exit").clicked() {
                // Really quit (closing the window only hides it in the tray).
                if self.pending.is_empty() {
                    crate::tray::shutdown();
                    self.allow_close = true;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                } else {
                    self.dialog = Some(Dialog::QuitConfirm);
                }
            }
        });
        ui.menu_button("View", |ui| {
            ui.checkbox(&mut self.show_action_panel, "Tools Panel");
            ui.checkbox(&mut self.show_legend, "Legend");
            ui.menu_button("Storage Bar Position", |ui| {
                ui.radio_value(&mut self.map_on_top, true, "Top");
                ui.radio_value(&mut self.map_on_top, false, "Bottom");
            });
        });
        ui.menu_button("Disk", |ui| {
            if disk < self.disks.len() {
                for action in self.disk_actions(disk) {
                    if ui.button(action.label()).clicked() {
                        chosen = Some((action, true));
                    }
                }
            }
        });
        ui.menu_button("Partition", |ui| match self.selected_segment() {
            Some(Segment { part: Some(p), .. }) => {
                for action in self.partition_actions(disk, p) {
                    if ui.button(action.label()).clicked() {
                        chosen = Some((action, false));
                    }
                }
            }
            Some(_) => {
                if ui.button("Create Partition").clicked() {
                    chosen = Some((Action::Create, false));
                }
            }
            None => {
                ui.label(RichText::new("Select a partition first").color(DETAIL_TEXT));
            }
        });
        ui.menu_button("Dynamic Disk", |ui| {
            ui.label(RichText::new("No dynamic disks were found.").color(DETAIL_TEXT));
        });
        ui.menu_button("Wizard", |ui| {
            for action in [Action::MigrateOs, Action::Copy, Action::CopyDisk] {
                if ui.button(action.label()).clicked() {
                    chosen = Some((action, action == Action::CopyDisk));
                }
            }
        });
        ui.menu_button("Tools", |ui| {
            if ui.button("📊  Disk Analyzer").clicked() {
                chosen = Some((Action::SpaceAnalyzer, false));
            }
            if ui.button("❤  Disk Health").clicked() {
                self.page = Page::Health;
                ui.close();
            }
            if ui.button("⚙  Settings").clicked() {
                self.page = Page::Settings;
                ui.close();
            }
        });
        ui.menu_button("Help", |ui| {
            if ui.button("ⓘ  About Partition Studio").clicked() {
                self.page = Page::About;
                ui.close();
            }
        });
        if let Some((action, whole_disk)) = chosen {
            if whole_disk {
                self.selection.start = None;
            }
            self.start(action);
            ui.close();
        }
    }

    // ---------- tools panel (inspector) ----------

    fn inspector(&mut self, ui: &mut Ui) {
        const ORANGE: Color32 = theme::ORANGE;
        const GREEN: Color32 = theme::GREEN;
        const PURPLE: Color32 = theme::PURPLE;
        const INDIGO: Color32 = theme::CYAN;
        const RED: Color32 = theme::RED;

        let disk = self.selection.disk;
        let seg = self.selected_segment();
        let mut chosen: Option<Action> = None;

        egui::ScrollArea::vertical().id_salt("inspector").auto_shrink([false, false]).show(ui, |ui| {
            self.summary_card(ui);
            match seg {
                Some(Segment { part: Some(p), .. }) => {
                    let all = self.partition_actions(disk, p);
                    let pick = |list: &[Action]| -> Vec<Action> { list.iter().copied().filter(|a| all.contains(a)).collect() };
                    action_group(ui, "Change Partition", ACCENT, &pick(&[Action::MoveResize, Action::Extend, Action::Split, Action::Merge, Action::Copy]), &mut chosen);
                    let management = pick(&[
                        Action::Format, Action::Delete, Action::Label, Action::Letter, Action::Cluster,
                        Action::FatToNtfs, Action::NtfsToFat, Action::SetActive, Action::SetInactive,
                        Action::SetPrimary, Action::SetLogical, Action::Hide, Action::Unhide,
                        Action::Serial, Action::TypeId, Action::Align, Action::WipePartition, Action::Properties,
                    ]);
                    action_group(ui, "Partition Management", ORANGE, &management, &mut chosen);
                    action_group(ui, "Check Partition", GREEN, &[Action::CheckFs, Action::Explore, Action::SpaceAnalyzer, Action::SurfaceTest], &mut chosen);
                }
                Some(_) => {
                    action_group(ui, "Partition Management", ORANGE, &[Action::Create], &mut chosen);
                    action_group(ui, "Check Disk", GREEN, &[Action::DiskSurfaceTest], &mut chosen);
                }
                None if disk < self.disks.len() => {
                    let all = self.disk_actions(disk);
                    let pick = |list: &[Action]| -> Vec<Action> { list.iter().copied().filter(|a| all.contains(a)).collect() };
                    action_group(ui, "Convert Disk", INDIGO, &pick(&[Action::ToGpt, Action::ToMbr, Action::InitGpt, Action::InitMbr]), &mut chosen);
                    action_group(ui, "Clean Disk", RED, &pick(&[Action::WipeDisk, Action::DeleteAll]), &mut chosen);
                    action_group(ui, "Check Disk", GREEN, &pick(&[Action::AlignAll, Action::RebuildMbr, Action::DiskSurfaceTest, Action::DiskProperties]), &mut chosen);
                }
                None => {}
            }
            action_group(ui, "Wizard", PURPLE, &[Action::MigrateOs, Action::Copy, Action::CopyDisk], &mut chosen);
            self.pending_card(ui);
            ui.add_space(12.0);
        });

        if let Some(action) = chosen {
            if action == Action::CopyDisk {
                self.selection.start = None;
            }
            self.start(action);
        }
    }

    fn summary_card(&self, ui: &mut Ui) {
        let Some(disk) = self.disks.get(self.selection.disk) else { return };
        let seg = self.selected_segment();
        let part = seg.and_then(|s| s.part).map(|i| &disk.partitions[i]);
        let (title, subtitle, used, size, color, glyph) = match (seg, part) {
            (Some(_), Some(p)) => (
                p.display_name(),
                format!("{} · {}", p.fs.name(), type_text(disk, Some(p))),
                p.used,
                p.size,
                kind_color(disk, Some(p)),
                "💾",
            ),
            (Some(s), None) => ("Unallocated".to_string(), format!("Free space on Disk {}", disk.number), 0, s.size, COLOR_UNALLOCATED, "✚"),
            _ => (
                format!("Disk {}", disk.number),
                format!("{} · {}", if disk.model.is_empty() { "Disk" } else { disk.model.as_str() }, disk.style.name()),
                disk.used_total(),
                disk.size,
                Color32::from_gray(0x48),
                "🖴",
            ),
        };
        ui.add_space(4.0);
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
                icon_tile(ui.painter(), rect.center(), 46.0, color, glyph);
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).font(bold(theme::VALUE)).color(LABEL));
                    ui.label(RichText::new(subtitle).size(theme::FOOTNOTE).color(DETAIL_TEXT));
                });
            });
            ui.add_space(10.0);
            let frac = if size > 0 { used as f32 / size as f32 } else { 0.0 };
            let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 5.0), Sense::hover());
            ui.painter().rect_filled(bar, 2.5, theme::TRACK);
            let fill = Rect::from_min_size(bar.min, Vec2::new(bar.width() * frac.clamp(0.0, 1.0), bar.height()));
            ui.painter().rect_filled(fill, 2.5, color);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} used", size_text(used))).size(12.0).color(DETAIL_TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(format!("{} total", size_text(size))).size(12.0).color(DETAIL_TEXT));
                });
            });
        });
    }

    fn pending_card(&self, ui: &mut Ui) {
        section_caption(ui, &format!("{} Operations Pending", self.pending.len()));
        card_frame().inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.pending.is_empty() {
                ui.label(RichText::new("No changes yet. Pick a partition, then a tool above.").size(theme::FOOTNOTE).color(theme::TEXT_FAINT));
            }
            for (index, op) in self.pending.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                    ui.painter().circle_filled(rect.center(), 10.0, theme::tint(ACCENT, 28));
                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, format!("{}", index + 1), bold(11.0), ACCENT);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&op.description).size(theme::FOOTNOTE).color(LABEL));
                        if self.real_mode {
                            match &op.real {
                                Ok(_) => ui.label(RichText::new("Will run on the real disk").size(theme::CAPTION).color(theme::GREEN)),
                                Err(why) => ui.label(RichText::new(format!("Practice only: {why}")).size(theme::CAPTION).color(theme::ORANGE)),
                            };
                        }
                    });
                });
            }
        });
    }

    // ---------- disk cards: storage bar + partition rows ----------

    fn disk_cards(&mut self, ui: &mut Ui) {
        let mut clicked: Option<Selection> = None;
        let mut double = false;
        egui::ScrollArea::vertical().id_salt("disks").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(4.0);
            for (disk_index, disk) in self.disks.iter().enumerate() {
                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let disk_sel = Selection { disk: disk_index, start: None };
                    let resp = self.disk_header(ui, disk, self.selection == disk_sel);
                    if resp.clicked() || resp.secondary_clicked() {
                        clicked = Some(disk_sel);
                    }
                    self.row_menu(&resp, disk_index, None);
                    ui.add_space(8.0);
                    if self.map_on_top {
                        self.storage_bar(ui, disk_index, disk, &mut clicked, &mut double);
                        ui.add_space(10.0);
                        self.partition_rows(ui, disk_index, disk, &mut clicked, &mut double);
                    } else {
                        self.partition_rows(ui, disk_index, disk, &mut clicked, &mut double);
                        ui.add_space(10.0);
                        self.storage_bar(ui, disk_index, disk, &mut clicked, &mut double);
                    }
                });
                ui.add_space(14.0);
            }
        });
        self.apply_click(clicked, double);
    }

    fn disk_header(&self, ui: &mut Ui, disk: &Disk, selected: bool) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect.expand(4.0), theme::RADIUS_ROW, SELECT_FILL);
        } else if resp.hovered() {
            painter.rect_filled(rect.expand(4.0), theme::RADIUS_ROW, theme::ROW_HOVER);
        }
        let tile = if disk.removable { theme::ORANGE } else { Color32::from_gray(0x48) };
        icon_tile(painter, rect.left_center() + Vec2::new(18.0, 0.0), 34.0, tile, "🖴");
        painter.text(rect.left_center() + Vec2::new(46.0, -9.0), Align2::LEFT_CENTER, format!("Disk {}", disk.number), bold(theme::HEADLINE), LABEL);
        let model = if disk.model.is_empty() { "Disk".to_string() } else { disk.model.clone() };
        let detail = format!("{model}{} · {} · {}", if disk.removable { " · Removable" } else { "" }, disk.style.name(), size_text(disk.size));
        painter.text(rect.left_center() + Vec2::new(46.0, 10.0), Align2::LEFT_CENTER, detail, FontId::proportional(theme::FOOTNOTE), DETAIL_TEXT);
        let used = format!("{} of {} used", size_text(disk.used_total()), size_text(disk.size));
        painter.text(rect.right_center() - Vec2::new(4.0, 0.0), Align2::RIGHT_CENTER, used, FontId::proportional(theme::FOOTNOTE), DETAIL_TEXT);
        resp
    }

    /// The disk map as a storage capsule: used space solid, free space tinted.
    fn storage_bar(&self, ui: &mut Ui, disk_index: usize, disk: &Disk, clicked: &mut Option<Selection>, double: &mut bool) {
        let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
        let segments = disk.segments();
        let widths = block_widths(&segments, bar.width(), 40.0);
        ui.painter().rect_filled(bar, 17.0, theme::TRACK);
        let mut x = bar.left();
        let count = segments.len();
        for (index, (seg, w)) in segments.iter().zip(widths).enumerate() {
            let rect = Rect::from_min_size(Pos2::new(x, bar.top()), Vec2::new(w, bar.height()));
            x += w;
            let sel = Selection { disk: disk_index, start: Some(seg.start) };
            let resp = ui.interact(rect, ui.id().with(("bar", disk_index, seg.start)), Sense::click());
            let part = seg.part.map(|i| &disk.partitions[i]);
            let color = kind_color(disk, part);
            let left = if index == 0 { 17 } else { 0 };
            let right = if index + 1 == count { 17 } else { 0 };
            let radius = CornerRadius { nw: left, sw: left, ne: right, se: right };
            let inner = rect.shrink2(Vec2::new(1.0, 0.0));
            let painter = ui.painter();
            match part {
                Some(p) if p.fs != FileSystem::Other => {
                    painter.rect_filled(inner, radius, color.gamma_multiply(0.35));
                    let frac = (p.used as f32 / p.size.max(1) as f32).clamp(0.0, 1.0);
                    let used_rect = Rect::from_min_size(inner.min, Vec2::new(inner.width() * frac, inner.height()));
                    let end = if frac >= 0.999 { right } else { 0 };
                    painter.rect_filled(used_rect, CornerRadius { ne: end, se: end, ..radius }, color);
                }
                Some(_) => {
                    painter.rect_filled(inner, radius, color);
                }
                None => {
                    painter.rect_filled(inner, radius, COLOR_UNALLOCATED);
                }
            }
            if resp.hovered() {
                painter.rect_filled(inner, radius, Color32::from_white_alpha(50));
            }
            if self.selection == sel {
                painter.rect_stroke(inner.shrink(1.0), radius, Stroke::new(2.5, LABEL), StrokeKind::Inside);
            }
            let name = match part {
                Some(p) => p.display_name(),
                None => "Free".to_string(),
            };
            let text_color = if part.is_some() { theme::ON_ACCENT } else { DETAIL_TEXT };
            painter.with_clip_rect(inner.shrink(6.0)).text(inner.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, name, bold(12.0), text_color);
            if resp.clicked() || resp.secondary_clicked() {
                *clicked = Some(sel);
            }
            if resp.double_clicked() {
                *double = true;
            }
            self.row_menu(&resp, disk_index, Some(*seg));
            resp.on_hover_text(match part {
                Some(p) => format!("{}\n{} · {}\nUsed {} of {}", p.display_name(), p.fs.name(), type_text(disk, Some(p)), size_text(p.used), size_text(p.size)),
                None => format!("Unallocated\n{}", size_text(seg.size)),
            });
        }
    }

    fn partition_rows(&self, ui: &mut Ui, disk_index: usize, disk: &Disk, clicked: &mut Option<Selection>, double: &mut bool) {
        let width = ui.available_width();
        let mut columns = COLUMN_WIDTHS;
        let fixed: f32 = columns[..6].iter().sum();
        columns[6] = (width - fixed - 16.0).max(90.0);
        if width < fixed + 106.0 {
            columns[5] = 100.0;
        }

        let (header, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
        let mut x = header.left() + 12.0;
        for (title, w) in COLUMN_TITLES.iter().zip(columns) {
            ui.painter().text(Pos2::new(x, header.center().y), Align2::LEFT_CENTER, title.to_uppercase(), FontId::proportional(theme::CAPTION), theme::TEXT_FAINT);
            x += w;
        }

        let segments = disk.segments();
        for seg in &segments {
            let sel = Selection { disk: disk_index, start: Some(seg.start) };
            let part = seg.part.map(|i| &disk.partitions[i]);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 31.0), Sense::click());
            let painter = ui.painter();
            if self.selection == sel {
                painter.rect_filled(rect, theme::RADIUS_ROW, SELECT_FILL);
            } else if resp.hovered() {
                painter.rect_filled(rect, theme::RADIUS_ROW, theme::ROW_HOVER);
            }
            let y = rect.center().y;
            let other = part.map(|p| p.fs == FileSystem::Other).unwrap_or(false);
            let cells: [String; 7] = match part {
                Some(p) => [
                    p.display_name(),
                    size_text(p.size),
                    if other { "-".into() } else { size_text(p.used) },
                    if other { "-".into() } else { size_text(p.unused()) },
                    p.fs.name().to_string(),
                    type_text(disk, Some(p)),
                    p.status(),
                ],
                None => [
                    "Unallocated".into(),
                    size_text(seg.size),
                    "0 B".into(),
                    size_text(seg.size),
                    "-".into(),
                    type_text(disk, None),
                    "None".into(),
                ],
            };
            painter.circle_filled(Pos2::new(rect.left() + 16.0, y), 5.0, kind_color(disk, part));
            let mut x = rect.left() + 12.0;
            for (index, (text, w)) in cells.iter().zip(columns).enumerate() {
                let (font, color, offset) = match index {
                    0 => (bold(theme::BODY), LABEL, 16.0),
                    1 => (FontId::proportional(theme::BODY), LABEL, 0.0),
                    _ => (FontId::proportional(theme::BODY), DETAIL_TEXT, 0.0),
                };
                let clip = Rect::from_min_max(Pos2::new(x, rect.top()), Pos2::new(x + w - 6.0, rect.bottom()));
                painter.with_clip_rect(clip).text(Pos2::new(x + offset, y), Align2::LEFT_CENTER, text, font, color);
                x += w;
            }
            if resp.clicked() || resp.secondary_clicked() {
                *clicked = Some(sel);
            }
            if resp.double_clicked() {
                *double = true;
            }
            self.row_menu(&resp, disk_index, Some(*seg));
        }
    }

    fn apply_click(&mut self, clicked: Option<Selection>, double: bool) {
        let Some(sel) = clicked else { return };
        self.selection = sel;
        if double {
            if self.selected_part().is_some() {
                self.start(Action::Properties);
            } else if sel.start.is_some() {
                self.start(Action::Create);
            }
        }
    }

    /// Right-click menu for a disk header or a partition/unallocated row or bar block.
    fn row_menu(&self, response: &egui::Response, disk: usize, seg: Option<Segment>) {
        let actions: Vec<Action> = match seg {
            Some(Segment { part: Some(p), .. }) => self.partition_actions(disk, p),
            Some(_) => vec![Action::Create],
            None => self.disk_actions(disk),
        };
        let target = Selection { disk, start: seg.map(|s| s.start) };
        response.context_menu(|ui| {
            for action in actions {
                if ui.button(format!("{}  {}", action.icon(), action.label())).clicked() {
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("menu_action"), Some((target.disk, target.start, action))));
                    ui.close();
                }
            }
        });
    }

    fn take_menu_action(&mut self, ctx: &egui::Context) {
        let picked: Option<(usize, Option<u64>, Action)> =
            ctx.data_mut(|d| d.remove_temp::<Option<(usize, Option<u64>, Action)>>(egui::Id::new("menu_action"))).flatten();
        if let Some((disk, start, action)) = picked {
            self.selection = Selection { disk, start };
            self.start(action);
        }
    }

    // ---------- bottom: legend + floating action bar ----------

    fn bottom_bar(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let (row, _) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::hover());

        if self.show_legend {
            let items = [
                ("GPT/Primary", COLOR_PRIMARY),
                ("Logical", COLOR_LOGICAL),
                ("Simple", COLOR_SIMPLE),
                ("Spanned", COLOR_SPANNED),
                ("Striped", COLOR_STRIPED),
                ("Mirrored", COLOR_MIRRORED),
                ("RAID5", COLOR_RAID5),
                ("Unallocated", COLOR_UNALLOCATED),
            ];
            let mut x = row.left() + 6.0;
            let y = row.center().y;
            for (name, color) in items {
                ui.painter().circle_filled(Pos2::new(x + 4.0, y), 4.5, color);
                let galley = ui.painter().layout_no_wrap(name.to_string(), FontId::proportional(11.5), DETAIL_TEXT);
                let w = galley.size().x;
                ui.painter().galley(Pos2::new(x + 13.0, y - galley.size().y / 2.0), galley, DETAIL_TEXT);
                x += w + 26.0;
            }
        }

        // A black capsule with the pending count, Discard, Undo and Apply.
        let bar_size = Vec2::new(500.0, 48.0);
        let bar = Rect::from_min_size(Pos2::new(row.right() - bar_size.x, row.center().y - bar_size.y / 2.0), bar_size);
        ui.painter().rect_filled(bar, 24.0, theme::SURFACE);
        ui.painter().rect_stroke(bar, 24.0, Stroke::new(1.0, theme::BORDER), StrokeKind::Inside);
        let has_pending = !self.pending.is_empty();
        let inner = bar.shrink2(Vec2::new(7.0, 7.0));
        let mut bar_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::right_to_left(Align::Center)));
        bar_ui.spacing_mut().item_spacing.x = 6.0;
        let apply_text = if self.real_mode { "✔ Apply to Disks" } else { "✔ Apply (Dry Run)" };
        if pill(&mut bar_ui, apply_text, true, has_pending).clicked() {
            self.dialog = Some(Dialog::apply_confirm());
        }
        if capsule(&mut bar_ui, "⟲ Undo", Capsule::Utility, has_pending, CAPSULE_REGULAR).clicked() {
            self.undo();
        }
        if capsule(&mut bar_ui, "Discard", Capsule::Utility, has_pending, CAPSULE_REGULAR).clicked() {
            self.discard();
        }
        let count = self.pending.len();
        let dot = if count > 0 { theme::ORANGE } else { theme::GREEN };
        let text = if count == 0 { "All saved".to_string() } else { format!("{count} pending") };
        let y = bar.center().y;
        ui.painter().circle_filled(Pos2::new(bar.left() + 20.0, y), 5.0, dot);
        ui.painter().text(Pos2::new(bar.left() + 32.0, y), Align2::LEFT_CENTER, text, bold(13.0), LABEL);
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() || ctx.egui_wants_keyboard_input() {
            return;
        }
        let (apply, undo, discard, reload, delete) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::COMMAND, Key::A),
                i.consume_key(egui::Modifiers::COMMAND, Key::Z),
                i.consume_key(egui::Modifiers::COMMAND, Key::D),
                i.consume_key(egui::Modifiers::NONE, Key::F5),
                i.consume_key(egui::Modifiers::NONE, Key::Delete),
            )
        });
        if apply && !self.pending.is_empty() {
            self.dialog = Some(Dialog::apply_confirm());
        }
        if undo {
            self.undo();
        }
        if discard {
            self.discard();
        }
        if reload {
            self.ask_reload(ctx);
        }
        if delete && self.selected_part().is_some() {
            self.start(Action::Delete);
        }
    }

    fn poll_loading(&mut self) {
        let Some(rx) = &self.loading else { return };
        if let Ok(result) = rx.try_recv() {
            self.loading = None;
            match result {
                Ok(disks) => {
                    self.disks = disks;
                    // The first reading starts in Real Disk Mode when the rights to change disks are there;
                    // later readings keep whatever the person chose.
                    if !self.real_disks_loaded {
                        self.real_mode = self.admin;
                    }
                    self.real_disks_loaded = true;
                    self.source_note = self.mode_note();
                }
                Err(error) => {
                    self.disks = sample_disks();
                    self.real_disks_loaded = false;
                    self.real_mode = false;
                    self.source_note = format!("Practice disks ({error})");
                }
            }
            self.pending.clear();
            self.fix_selection();
        }
    }

    /// Reads the disks again after a drive change, as soon as nothing would be lost by it: no queued
    /// changes, no open dialog and no reading already under way.
    fn follow_drive_changes(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.drive_changes {
            while let Ok(text) = rx.try_recv() {
                self.drives_changed = Some(text);
            }
        }
        let Some(text) = self.drives_changed.clone() else { return };
        let idle = self.loading.is_none() && self.pending.is_empty() && self.dialog.is_none();
        if crate::events::settings().auto_reload && idle {
            self.drives_changed = None;
            self.reload(ctx);
            self.drive_notice = Some((format!("{text} — disks reloaded."), std::time::Instant::now()));
        }
    }

    /// The note after an automatic reload, or a banner when a drive change is waiting for a reload.
    fn drive_change_notice(&mut self, ctx: &egui::Context) {
        if let Some((_, since)) = &self.drive_notice {
            if since.elapsed().as_secs_f32() > DRIVE_NOTICE_SECONDS {
                self.drive_notice = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
        let waiting = self.drives_changed.clone().filter(|_| self.dialog.is_none());
        let text = match (&self.drive_notice, &waiting) {
            (_, Some(change)) if !self.pending.is_empty() => format!("{change}. Your queued changes are kept; reload to see the new layout."),
            (_, Some(change)) if !crate::events::settings().auto_reload => format!("{change}."),
            (Some((note, _)), _) => note.clone(),
            _ => return,
        };
        let mut reload = false;
        egui::Area::new(egui::Id::new("drive_change_notice"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -72.0))
            .show(ctx, |ui| {
                // The notice shape: a black capsule with an icon disc at the left end and the action at the right end.
                egui::Frame::NONE
                    .fill(theme::ISLAND)
                    .stroke(FLOATING_EDGE)
                    .corner_radius(CornerRadius::same(26))
                    .inner_margin(Margin { left: 10, right: 10, top: 9, bottom: 9 })
                    .show(ui, |ui| {
                        ui.set_min_width(352.0);
                        ui.horizontal(|ui| {
                            let (disc, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                            ui.painter().circle_filled(disc.center(), 17.0, theme::tint(theme::ACCENT, 28));
                            ui.painter().text(disc.center(), Align2::CENTER_CENTER, "🖴", FontId::proportional(16.0), theme::ACCENT);
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.label(RichText::new("Drives changed").font(bold(theme::BODY)).color(theme::TEXT));
                                ui.label(RichText::new(&text).size(theme::FOOTNOTE).color(theme::TEXT_DIM));
                            });
                            if waiting.is_some() {
                                ui.add_space(8.0);
                                reload = capsule(ui, "Reload", Capsule::Primary, true, CAPSULE_SMALL).clicked();
                            }
                        });
                    });
            });
        if reload {
            self.drives_changed = None;
            self.ask_reload(ctx);
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.screenshot else { return };
        ctx.request_repaint();
        shot.frames += 1;
        if shot.frames >= 120 && !shot.requested {
            shot.requested = true;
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
            let mut rgba = Vec::with_capacity(w * h * 4);
            for pixel in &image.pixels {
                rgba.extend_from_slice(&pixel.to_srgba_unmultiplied());
            }
            if let Some(parent) = shot.path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(e) = image::save_buffer(&shot.path, &rgba, w as u32, h as u32, image::ColorType::Rgba8) {
                eprintln!("could not save screenshot: {e}");
            }
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Fonts, the black theme and capsule-shaped widgets shared by every window of the program.
fn apply_style(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_visuals(egui::Visuals::dark());
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.interact_size.y = 28.0;
        style.text_styles.insert(egui::TextStyle::Body, FontId::proportional(theme::BODY));
        style.text_styles.insert(egui::TextStyle::Button, FontId::proportional(theme::BODY));
        style.text_styles.insert(egui::TextStyle::Small, FontId::proportional(theme::CAPTION));
        let v = &mut style.visuals;
        v.override_text_color = None;
        v.panel_fill = theme::ISLAND;
        v.window_fill = theme::ISLAND;
        v.extreme_bg_color = theme::SURFACE;
        v.text_edit_bg_color = Some(theme::SURFACE);
        v.faint_bg_color = theme::ROW_HOVER;
        v.code_bg_color = theme::SURFACE;
        v.selection.bg_fill = theme::tint(theme::ACCENT, 45);
        v.selection.stroke = Stroke::new(1.0, theme::TEXT);
        v.hyperlink_color = theme::ACCENT;
        v.warn_fg_color = theme::ORANGE;
        v.error_fg_color = theme::RED;
        v.window_corner_radius = CornerRadius::same(theme::RADIUS_INNER);
        v.menu_corner_radius = CornerRadius::same(theme::RADIUS_INNER);
        v.window_stroke = Stroke::new(1.0, Color32::from_gray(0x2A));
        v.window_shadow = Shadow::NONE;
        v.popup_shadow = Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(82) };
        v.slider_trailing_fill = true;
        v.text_cursor.stroke = Stroke::new(1.5, theme::TEXT);
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = CornerRadius::same(theme::RADIUS_CONTROL);
            w.bg_stroke = Stroke::NONE;
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_fill = theme::ISLAND;
        v.widgets.noninteractive.weak_bg_fill = theme::SURFACE;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, theme::BORDER);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, theme::TEXT);
        v.widgets.inactive.bg_fill = theme::TRACK;
        v.widgets.inactive.weak_bg_fill = theme::SURFACE;
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, theme::TEXT);
        v.widgets.hovered.bg_fill = theme::SURFACE_HOVER;
        v.widgets.hovered.weak_bg_fill = theme::SURFACE_HOVER;
        v.widgets.hovered.fg_stroke = Stroke::new(1.0, theme::TEXT);
        v.widgets.active.bg_fill = theme::SURFACE_PRESSED;
        v.widgets.active.weak_bg_fill = theme::SURFACE_PRESSED;
        v.widgets.active.fg_stroke = Stroke::new(1.0, theme::TEXT);
        v.widgets.open.bg_fill = theme::SURFACE_HOVER;
        v.widgets.open.weak_bg_fill = theme::SURFACE_HOVER;
        v.widgets.open.fg_stroke = Stroke::new(1.0, theme::TEXT);
    });
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let read = |name: &str| std::fs::read(format!("C:\\Windows\\Fonts\\{name}")).ok();
    let mut regular = defaults.clone();
    let mut heavy = defaults.clone();
    if let Some(data) = read("segoeui.ttf") {
        fonts.font_data.insert("system".into(), std::sync::Arc::new(egui::FontData::from_owned(data)));
        regular.insert(0, "system".into());
        heavy.insert(0, "system".into());
    }
    if let Some(data) = read("seguisb.ttf").or_else(|| read("segoeuib.ttf")) {
        fonts.font_data.insert("system-bold".into(), std::sync::Arc::new(egui::FontData::from_owned(data)));
        heavy.insert(0, "system-bold".into());
    }
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(FontFamily::Name("bold".into()), heavy);
    ctx.set_fonts(fonts);
}

impl eframe::App for PartitionApp {
    /// Runs even while the window is hidden in the tray: acts on the tray menu.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let show = |ctx: &egui::Context| {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        };
        self.follow_drive_changes(ctx);
        match crate::tray::take_request() {
            crate::tray::Request::Open => show(ctx),
            crate::tray::Request::OpenHealth => {
                self.page = Page::Health;
                show(ctx);
            }
            crate::tray::Request::Exit => {
                crate::tray::shutdown();
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            crate::tray::Request::None => {}
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_loading();
        if self.loading.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        self.drive_change_notice(&ctx);

        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            if crate::events::settings().tray_on_close && crate::tray::is_running() && self.screenshot.is_none() {
                // Keep watching the drives from the notification area.
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            } else if !self.pending.is_empty() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.dialog = Some(Dialog::QuitConfirm);
            } else {
                crate::tray::shutdown();
            }
        }

        egui::Panel::top("page_tabs")
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(theme::ISLAND).inner_margin(Margin { left: 18, right: 20, top: 8, bottom: 2 }))
            .show(ui, |ui| self.page_tabs(ui));

        if self.page == Page::Settings {
            let mut back = false;
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                back = self.settings_page.show(ui);
            });
            if back {
                self.page = Page::Partitions;
            }
            self.dialogs(&ctx);
            self.handle_screenshot(&ctx);
            return;
        }

        if self.page == Page::About {
            let mut action = about_page::PageAction::Stay;
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                action = about_page::show(ui);
            });
            match action {
                about_page::PageAction::Back => self.page = Page::Partitions,
                about_page::PageAction::Open(page) => self.page = page,
                about_page::PageAction::Stay => {}
            }
            self.dialogs(&ctx);
            self.handle_screenshot(&ctx);
            return;
        }

        if self.page == Page::Health {
            let mut action = health_page::PageAction::Stay;
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                action = self.health.show(ui, &self.disks);
            });
            match action {
                health_page::PageAction::Back => self.page = Page::Partitions,
                health_page::PageAction::Settings => self.page = Page::Settings,
                health_page::PageAction::Stay => {}
            }
            self.dialogs(&ctx);
            self.handle_screenshot(&ctx);
            return;
        }

        if self.page == Page::Analyzer {
            let mut back = false;
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                back = matches!(self.analyzer.show(ui, &self.disks), analyzer_page::PageAction::Back);
            });
            if back {
                self.page = Page::Partitions;
            }
            self.dialogs(&ctx);
            self.handle_screenshot(&ctx);
            return;
        }

        self.shortcuts(&ctx);

        egui::Panel::top("header")
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(BACKGROUND).inner_margin(Margin { left: 22, right: 18, top: 14, bottom: 8 }))
            .show(ui, |ui| self.header(ui));

        egui::Panel::bottom("bottom")
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(BACKGROUND).inner_margin(Margin { left: 18, right: 18, top: 2, bottom: 8 }))
            .show(ui, |ui| self.bottom_bar(ui));

        if self.show_action_panel {
            egui::Panel::right("tools")
                .exact_size(320.0)
                .show_separator_line(false)
                .frame(egui::Frame::NONE.fill(BACKGROUND).inner_margin(Margin { left: 4, right: 18, top: 4, bottom: 4 }))
                .show(ui, |ui| self.inspector(ui));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BACKGROUND).inner_margin(Margin { left: 18, right: 14, top: 4, bottom: 4 }))
            .show(ui, |ui| self.disk_cards(ui));

        self.take_menu_action(&ctx);
        self.dialogs(&ctx);
        self.handle_screenshot(&ctx);
    }
}
