//! The Disk Analyzer page: a dedicated screen with a drive list, a ring (sunburst) chart of
//! what fills a drive or folder, a contents panel, and a tray for moving items to the Recycle Bin.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Instant;

use eframe::egui::{self, epaint, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};

use super::theme;
use super::widgets::{bold, capsule, choice_capsule, modal, right_buttons, Capsule, CAPSULE_REGULAR, CAPSULE_SMALL};
use crate::analyzer::{self, Node, Progress, ScanResult};
use crate::model::*;

// Same palette as the Partitions page; panels are opaque so colours mixed with them stay exact.
const BG: Color32 = super::BACKGROUND;
const PANEL: Color32 = Color32::from_gray(0x14);
const PANEL_HI: Color32 = Color32::from_gray(0x29);
const BORDER: Color32 = super::SEPARATOR;
const TEXT: Color32 = super::LABEL;
const MUTED: Color32 = super::DETAIL_TEXT;
const ACCENT: Color32 = super::ACCENT;
const SELECT: Color32 = super::SELECT_FILL;
const GREEN: Color32 = super::COLOR_SIMPLE;
const ORANGE: Color32 = super::COLOR_SPANNED;
const RED: Color32 = super::COLOR_RAID5;
const GREY_TILE: Color32 = Color32::from_gray(0x48);

/// Rings drawn outside the centre circle.
const RINGS: usize = 5;
/// Slices narrower than this (radians) are not drawn.
const MIN_ANGLE: f32 = 0.006;

pub enum PageAction {
    Stay,
    Back,
}

struct DriveInfo {
    root: String,
    name: String,
    detail: String,
    size: Option<u64>,
    used: Option<u64>,
    removable: bool,
}

struct FolderPicker {
    root: String,
    drives: Vec<String>,
    subfolders: Vec<String>,
}

impl FolderPicker {
    fn new(drives: Vec<String>) -> Self {
        let start = drives.first().cloned().unwrap_or_else(|| "C:\\".into());
        let mut picker = FolderPicker { root: String::new(), drives, subfolders: Vec::new() };
        picker.open(start);
        picker
    }

    fn open(&mut self, folder: String) {
        let mut subfolders: Vec<String> = std::fs::read_dir(&folder)
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .collect()
            })
            .unwrap_or_default();
        subfolders.sort_by_key(|name| name.to_lowercase());
        self.subfolders = subfolders;
        self.root = folder;
    }
}

struct ScanState {
    root: PathBuf,
    title: String,
    free: Option<u64>,
    progress: Arc<Progress>,
    receiver: Option<mpsc::Receiver<ScanResult>>,
    result: Option<ScanResult>,
    /// Folder shown in the middle of the chart, as child indexes from the root.
    focus: Vec<usize>,
    /// Items ticked for moving to the Recycle Bin.
    collected: Vec<Target>,
    tab: usize,
    view: ChartView,
}

/// How the scanned tree is drawn.
#[derive(Clone, Copy, PartialEq)]
enum ChartView {
    Rings,
    Treemap,
}

/// One slice of the ring chart.
struct Slice {
    path: Vec<usize>,
    depth: usize,
    a0: f32,
    a1: f32,
    color: Color32,
}

pub struct AnalyzerPage {
    scan: Option<ScanState>,
    picker: Option<FolderPicker>,
    confirm_recycle: bool,
    recycling: Option<Recycling>,
    message: Option<String>,
}

/// Items being moved to the Recycle Bin by a background worker, so the window keeps responding.
struct Recycling {
    /// In the order the worker handles them: later siblings first, so tree indexes stay valid.
    items: Vec<Target>,
    receiver: mpsc::Receiver<Result<(), String>>,
    stop: Arc<AtomicBool>,
    finished: usize,
    moved: usize,
    errors: Vec<String>,
    started: Instant,
}

fn available_drives() -> Vec<String> {
    ('C'..='Z').map(|l| format!("{l}:\\")).filter(|d| std::path::Path::new(d).is_dir()).collect()
}

fn drive_infos(disks: &[Disk]) -> Vec<DriveInfo> {
    available_drives()
        .into_iter()
        .map(|root| {
            let letter = root.chars().next();
            let found = disks
                .iter()
                .find_map(|d| d.partitions.iter().find(|p| p.letter == letter).map(|p| (d, p)));
            match found {
                Some((disk, part)) => {
                    let label = if part.label.is_empty() { "Local Disk".to_string() } else { part.label.clone() };
                    let model = if disk.model.is_empty() { format!("Disk {}", disk.number) } else { disk.model.clone() };
                    DriveInfo {
                        name: format!("{label} ({})", &root[..2]),
                        detail: format!(
                            "{} · {}{} · {model}",
                            size_text(part.size),
                            part.fs.name(),
                            if disk.removable { " · removable" } else { "" }
                        ),
                        size: Some(part.size),
                        used: Some(part.used),
                        removable: disk.removable,
                        root,
                    }
                }
                None => DriveInfo {
                    name: format!("Drive ({})", &root[..2]),
                    detail: "Size not known".into(),
                    size: None,
                    used: None,
                    removable: false,
                    root,
                },
            }
        })
        .collect()
}

/// `fill` picks the capsule: the accent for the main action, red for deleting, otherwise neutral.
fn dark_button(ui: &mut Ui, text: &str, fill: Color32, enabled: bool) -> egui::Response {
    let kind = match fill {
        ACCENT => Capsule::Primary,
        RED => Capsule::Danger,
        _ => Capsule::Neutral,
    };
    capsule(ui, text, kind, enabled, CAPSULE_REGULAR)
}

fn caption(ui: &mut Ui, text: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(text.to_uppercase()).size(11.0).color(MUTED));
    ui.add_space(4.0);
}

fn panel_frame() -> egui::Frame {
    super::widgets::card_frame()
}

/// A surface card behind `rect`, like the Partitions page's cards.
fn card_behind(ui: &Ui, rect: Rect, radius: u8) {
    ui.painter().rect_filled(rect, radius as f32, PANEL);
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

/// Indigo → violet → pink around the circle, lighter further out.
fn slice_color(turn: f32, depth: usize, group: bool) -> Color32 {
    if group {
        return Color32::from_gray(0x55);
    }
    let blue = super::COLOR_PRIMARY;
    let indigo = Color32::from_rgb(0x58, 0x56, 0xD6);
    let purple = super::COLOR_STRIPED;
    let base = if turn < 0.5 { lerp(blue, indigo, turn * 2.0) } else { lerp(indigo, purple, (turn - 0.5) * 2.0) };
    lerp(base, Color32::WHITE, depth.saturating_sub(1) as f32 * 0.11)
}

fn layout_slices(node: &Node, path: &mut Vec<usize>, depth: usize, a0: f32, a1: f32, turn: Option<(f32, f32)>, out: &mut Vec<Slice>) {
    if node.size == 0 || depth > RINGS {
        return;
    }
    let mut angle = a0;
    for (index, child) in node.children.iter().enumerate() {
        let span = (a1 - a0) * child.size as f32 / node.size as f32;
        let start = angle;
        angle += span;
        if span < MIN_ANGLE {
            continue;
        }
        path.push(index);
        // Colour follows the top-level slice's place on the circle.
        let range = turn.unwrap_or((start, start + span));
        let mid = (range.0 + range.1) / 2.0 / std::f32::consts::TAU;
        out.push(Slice { path: path.clone(), depth, a0: start, a1: start + span, color: slice_color(mid, depth, child.is_group) });
        if child.is_dir {
            layout_slices(child, path, depth + 1, start, start + span, Some(range), out);
        }
        path.pop();
    }
}

fn polar(center: Pos2, radius: f32, angle: f32) -> Pos2 {
    center + Vec2::new(angle.sin(), -angle.cos()) * radius
}

fn add_ring_segment(mesh: &mut epaint::Mesh, center: Pos2, inner: f32, outer: f32, a0: f32, a1: f32, color: Color32) {
    let steps = (((a1 - a0) * outer / 3.0).ceil() as usize).clamp(1, 512);
    let base = mesh.vertices.len() as u32;
    for k in 0..=steps {
        let a = a0 + (a1 - a0) * k as f32 / steps as f32;
        mesh.colored_vertex(polar(center, inner, a), color);
        mesh.colored_vertex(polar(center, outer, a), color);
    }
    for k in 0..steps as u32 {
        let i = base + k * 2;
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 3, i + 2);
    }
}

impl AnalyzerPage {
    pub fn new() -> Self {
        AnalyzerPage { scan: None, picker: None, confirm_recycle: false, recycling: None, message: None }
    }

    /// Starts scanning `root` in the background and shows the chart page.
    pub fn start_scan(&mut self, ctx: &egui::Context, root: PathBuf, title: String, free: Option<u64>) {
        if let Some(old) = &self.scan {
            old.progress.cancel.store(true, Ordering::Relaxed);
        }
        let progress = Arc::new(Progress::default());
        let (tx, rx) = mpsc::channel();
        let worker = progress.clone();
        let repaint = ctx.clone();
        let scan_root = root.clone();
        // Deep folder trees are walked recursively, so the worker gets a roomy stack.
        let spawned = std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(move || {
            let _ = tx.send(analyzer::scan(&scan_root, &worker));
            repaint.request_repaint();
        });
        if let Err(e) = spawned {
            self.message = Some(format!("Could not start the scan: {e}"));
            return;
        }
        self.scan = Some(ScanState {
            root,
            title,
            free,
            progress,
            receiver: Some(rx),
            result: None,
            focus: Vec::new(),
            collected: Vec::new(),
            tab: 0,
            view: if std::env::var("PARTITION_STUDIO_VIEW").as_deref() == Ok("treemap") { ChartView::Treemap } else { ChartView::Rings },
        });
        self.picker = None;
    }

    /// Scans a drive by letter, filling in its free space from the disk list.
    pub fn scan_drive(&mut self, ctx: &egui::Context, letter: char, disks: &[Disk]) {
        let root = format!("{letter}:\\");
        if !std::path::Path::new(&root).is_dir() {
            self.message = Some(format!("{letter}: can't be opened on this computer."));
            return;
        }
        let info = drive_infos(disks).into_iter().find(|d| d.root == root);
        let free = info.as_ref().and_then(|d| Some(d.size? - d.used?));
        let title = info.map(|d| d.name).unwrap_or_else(|| format!("{letter}:"));
        self.start_scan(ctx, PathBuf::from(root), title, free);
    }

    pub fn show(&mut self, ui: &mut Ui, disks: &[Disk]) -> PageAction {
        let ctx = ui.ctx().clone();
        ui.painter().rect_filled(ui.max_rect(), 0.0, BG);
        let mut action = PageAction::Stay;

        if let Some(scan) = &mut self.scan {
            if let Some(rx) = &scan.receiver {
                match rx.try_recv() {
                    Ok(mut result) => {
                        result.root.name = scan.title.clone();
                        // Picture previews: PARTITION_STUDIO_TAB picks a list, PARTITION_STUDIO_TICK ticks largest files.
                        if std::env::var("PARTITION_STUDIO_PAGE").is_ok() {
                            if let Some(tab) = std::env::var("PARTITION_STUDIO_TAB").ok().and_then(|t| t.parse().ok()) {
                                scan.tab = tab;
                            }
                            let ticks: usize = std::env::var("PARTITION_STUDIO_TICK").ok().and_then(|t| t.parse().ok()).unwrap_or(0);
                            for (path, size) in result.largest_files.iter().take(ticks) {
                                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                                let tree = resolve(&result.root, &scan.root, path);
                                scan.collected.push(Target { tree, full: path.clone(), size: *size, is_dir: false, name });
                            }
                        }
                        scan.result = Some(result);
                        scan.receiver = None;
                    }
                    Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(120)),
                }
            }
        }

        // While items are being moved, Escape must not close the scan their tree positions point into.
        let escape = self.recycling.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if self.scan.is_some() {
            if self.scan_view(ui) || (escape && self.scan.as_ref().map(|s| s.focus.is_empty()).unwrap_or(false)) {
                if let Some(scan) = self.scan.take() {
                    scan.progress.cancel.store(true, Ordering::Relaxed);
                }
            } else if escape {
                if let Some(scan) = &mut self.scan {
                    scan.focus.pop();
                }
            }
        } else {
            if self.home_view(ui, disks) || escape {
                action = PageAction::Back;
            }
        }

        self.recycle_dialog(&ctx);
        self.recycling_progress(&ctx);
        if let Some(text) = self.message.clone() {
            modal(&ctx, "Disk Analyzer", 440.0, |ui| {
                ui.label(text);
                if right_buttons(ui, &["OK"]).is_some() {
                    self.message = None;
                }
            });
        }
        action
    }

    // ---------- home: drive list ----------

    /// Returns true when the person asks to go back to the partitions page.
    fn home_view(&mut self, ui: &mut Ui, disks: &[Disk]) -> bool {
        let ctx = ui.ctx().clone();
        let mut back = false;
        let drives = drive_infos(disks);
        let mut scan_request: Option<(PathBuf, String, Option<u64>)> = None;

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let width = ui.available_width().min(680.0);
            let side = ((ui.available_width() - width) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.add_space(34.0);
                    ui.horizontal(|ui| {
                        let (tile, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                        ui.painter().rect_filled(tile, 12.0, ACCENT);
                        ui.painter().text(tile.center(), Align2::CENTER_CENTER, "📊", FontId::proportional(22.0), Color32::WHITE);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Disk Analyzer").font(bold(30.0)).color(TEXT));
                            ui.label(RichText::new("See what's using your disk space, and clean it up safely.").size(12.5).color(MUTED));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if dark_button(ui, "‹ Partitions", PANEL_HI, true).clicked() {
                                back = true;
                            }
                        });
                    });

                    caption(ui, "Disks");
                    if drives.is_empty() {
                        ui.label(RichText::new("No drives could be opened.").color(MUTED));
                    }
                    for drive in &drives {
                        panel_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (tile, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                                ui.painter().rect_filled(tile, 9.0, if drive.removable { ORANGE } else { GREY_TILE });
                                ui.painter().text(tile.center(), Align2::CENTER_CENTER, "🖴", FontId::proportional(18.0), Color32::WHITE);
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&drive.name).font(bold(14.5)).color(TEXT));
                                    ui.label(RichText::new(&drive.detail).size(11.5).color(MUTED));
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if dark_button(ui, "⚡ Scan", PANEL_HI, true).clicked() {
                                        let free = drive.size.zip(drive.used).map(|(s, u)| s.saturating_sub(u));
                                        scan_request = Some((PathBuf::from(&drive.root), drive.name.clone(), free));
                                    }
                                    ui.add_space(12.0);
                                    if let (Some(size), Some(used)) = (drive.size, drive.used) {
                                        ui.vertical(|ui| {
                                            ui.set_width(150.0);
                                            let (bar, _) = ui.allocate_exact_size(Vec2::new(150.0, 7.0), Sense::hover());
                                            ui.painter().rect_filled(bar, 4.0, PANEL_HI);
                                            let frac = (used as f32 / size.max(1) as f32).clamp(0.0, 1.0);
                                            ui.painter().rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * frac, bar.height())), 4.0, ACCENT);
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new(format!("{} used", size_text(used))).size(11.0).color(MUTED));
                                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                    ui.label(RichText::new(format!("{} free", size_text(size.saturating_sub(used)))).font(bold(11.0)).color(GREEN));
                                                });
                                            });
                                        });
                                    }
                                });
                            });
                        });
                        ui.add_space(8.0);
                    }

                    caption(ui, "Scan something else");
                    panel_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (tile, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                            ui.painter().rect_filled(tile, 8.0, PANEL_HI);
                            ui.painter().text(tile.center(), Align2::CENTER_CENTER, "📁", FontId::proportional(15.0), ACCENT);
                            ui.vertical(|ui| {
                                ui.label(RichText::new("A folder").font(bold(14.0)).color(TEXT));
                                ui.label(RichText::new("Pick any folder from the lists below").size(11.5).color(MUTED));
                            });
                        });
                        if self.picker.is_none() {
                            self.picker = Some(FolderPicker::new(drives.iter().map(|d| d.root.clone()).collect()));
                        }
                        if let Some(picker) = &mut self.picker {
                            ui.add_space(8.0);
                            if let Some(chosen) = folder_picker_ui(ui, picker) {
                                let title = std::path::Path::new(&chosen)
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| chosen.clone());
                                let free = drives
                                    .iter()
                                    .find(|d| chosen.to_ascii_uppercase().starts_with(&d.root.to_ascii_uppercase()))
                                    .and_then(|d| Some(d.size?.saturating_sub(d.used?)));
                                scan_request = Some((PathBuf::from(&chosen), title, free));
                            }
                        }
                    });

                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("Scanning only reads your files · Esc goes back").size(11.0).color(MUTED));
                    });
                    ui.add_space(20.0);
                });
            });
        });

        if let Some((root, title, free)) = scan_request {
            self.start_scan(&ctx, root, title, free);
        }
        back
    }

    // ---------- scan: ring chart + contents ----------

    /// Returns true when the person asks to go back to the drive list.
    fn scan_view(&mut self, ui: &mut Ui) -> bool {
        let Some(scan) = &mut self.scan else { return true };
        let mut back = false;
        let full = ui.max_rect().shrink(16.0);

        // Top bar: back, breadcrumb, rescan.
        let top = Rect::from_min_size(full.min, Vec2::new(full.width(), 34.0));
        let mut rescan = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(top).layout(Layout::left_to_right(Align::Center)), |ui| {
            if dark_button(ui, "‹", PANEL_HI, true).on_hover_text("Back to the drive list").clicked() {
                back = true;
            }
            ui.add_space(6.0);
            if ui.add(egui::Label::new(RichText::new("Disks").size(13.0).color(MUTED)).sense(Sense::click())).clicked() {
                back = true;
            }
            let mut crumbs: Vec<(String, usize)> = vec![(scan.title.clone(), 0)];
            if let Some(result) = &scan.result {
                for depth in 1..=scan.focus.len() {
                    if let Some(node) = result.root.at(&scan.focus[..depth]) {
                        crumbs.push((node.name.clone(), depth));
                    }
                }
            }
            let last = crumbs.len() - 1;
            for (index, (name, depth)) in crumbs.into_iter().enumerate() {
                ui.label(RichText::new("/").size(13.0).color(MUTED));
                let text = RichText::new(name).size(13.0);
                let text = if index == last { text.font(bold(13.0)).color(TEXT) } else { text.color(MUTED) };
                if ui.add(egui::Label::new(text).sense(Sense::click())).clicked() {
                    scan.focus.truncate(depth);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if dark_button(ui, "⟳ Rescan", PANEL_HI, scan.receiver.is_none()).clicked() {
                    rescan = true;
                }
                ui.add_space(8.0);
                // Rings / Treemap switch, right to left.
                for (view, label) in [(ChartView::Treemap, "▣ Treemap"), (ChartView::Rings, "◎ Rings")] {
                    if choice_capsule(ui, label, scan.view == view, CAPSULE_REGULAR).clicked() {
                        scan.view = view;
                    }
                }
            });
        });
        if rescan {
            let (root, title, free) = (scan.root.clone(), scan.title.clone(), scan.free);
            let ctx = ui.ctx().clone();
            self.start_scan(&ctx, root, title, free);
            return false;
        }

        let body = Rect::from_min_max(Pos2::new(full.left(), top.bottom() + 12.0), full.max);
        let panel_width = 330.0_f32.min(body.width() * 0.45);
        let side = Rect::from_min_max(Pos2::new(body.right() - panel_width, body.top()), body.max);
        let left = Rect::from_min_max(body.min, Pos2::new(side.left() - 16.0, body.bottom()));
        let tray = Rect::from_min_max(Pos2::new(left.left(), left.bottom() - 58.0), left.max);
        let chart = Rect::from_min_max(left.min, Pos2::new(left.right(), tray.top() - 8.0));

        let mut menu_pick: Option<Pick> = None;
        match scan.view {
            ChartView::Rings => Self::draw_chart(ui, scan, chart, &mut menu_pick),
            ChartView::Treemap => draw_treemap(ui, scan, chart, &mut menu_pick),
        }
        Self::draw_side_panel(ui, scan, side, &mut menu_pick);
        let open_confirm = Self::draw_tray(ui, scan, tray);
        if open_confirm {
            self.confirm_recycle = true;
        }

        if let Some(pick) = menu_pick {
            if let Some(scan) = &mut self.scan {
                match pick {
                    Pick::Open(path) => scan.focus = path,
                    Pick::Toggle(target) => {
                        if let Err(why) = toggle(scan, target) {
                            self.message = Some(why);
                        }
                    }
                    Pick::Reveal(path, is_file) => show_in_explorer(&path, is_file),
                    Pick::OpenFolderOf(file) => {
                        let tree = file.parent().and_then(|parent| scan.result.as_ref().and_then(|r| resolve(&r.root, &scan.root, parent)));
                        match tree {
                            Some(path) => {
                                scan.focus = path;
                                scan.tab = 0;
                            }
                            None => show_in_explorer(&file, true),
                        }
                    }
                }
            }
        }
        back
    }

    fn draw_chart(ui: &mut Ui, scan: &mut ScanState, area: Rect, pick: &mut Option<Pick>) {
        let painter = ui.painter_at(area);
        let center = area.center() + Vec2::new(0.0, 14.0);
        let radius = (area.width().min(area.height() - 60.0) / 2.0 - 22.0).max(60.0);
        let core_outer = radius * 0.36;
        let core_inner = radius * 0.25;
        let ring = (radius - core_outer - 6.0) / RINGS as f32;

        // Faint background disc, as in the reference.
        card_behind(ui, area, 16);
        painter.circle_filled(center, radius + 16.0, Color32::from_gray(0x1C));

        let scanning = scan.receiver.is_some();
        let live: Node;
        let (root_node, focus_path): (&Node, Vec<usize>) = match &scan.result {
            Some(result) => {
                if result.root.at(&scan.focus).is_none() {
                    scan.focus.clear();
                }
                (&result.root, scan.focus.clone())
            }
            None => {
                let partial = scan.progress.partial.lock().map(|p| p.clone()).unwrap_or_default();
                let bytes = scan.progress.bytes.load(Ordering::Relaxed);
                let mut children = partial;
                children.sort_by(|a, b| b.size.cmp(&a.size));
                let sum: u64 = children.iter().map(|c| c.size).sum();
                live = Node { name: scan.title.clone(), size: sum.max(bytes), is_dir: true, children, ..Default::default() };
                (&live, Vec::new())
            }
        };
        let focus = root_node.at(&focus_path).unwrap_or(root_node);

        let mut slices = Vec::new();
        let mut path = focus_path.clone();
        layout_slices(focus, &mut path, 1, 0.0, std::f32::consts::TAU, None, &mut slices);

        // Hit test.
        let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|p| area.contains(*p));
        let hovered = pointer.and_then(|p| {
            let offset = p - center;
            let distance = offset.length();
            let mut angle = offset.x.atan2(-offset.y);
            if angle < 0.0 {
                angle += std::f32::consts::TAU;
            }
            slices.iter().position(|s| {
                let inner = core_outer + 6.0 + ring * (s.depth - 1) as f32;
                distance >= inner && distance < inner + ring && angle >= s.a0 && angle < s.a1
            })
        });
        let over_core = pointer.map(|p| (p - center).length() < core_outer).unwrap_or(false);

        let mut mesh = epaint::Mesh::default();
        for (index, s) in slices.iter().enumerate() {
            let inner = core_outer + 6.0 + ring * (s.depth - 1) as f32 + 1.0;
            let outer = inner + ring - 2.0;
            let gap = (1.0 / outer).min((s.a1 - s.a0) * 0.2);
            let color = if Some(index) == hovered { lerp(s.color, Color32::BLACK, 0.18) } else { s.color };
            add_ring_segment(&mut mesh, center, inner, outer, s.a0 + gap, s.a1 - gap, color);
        }
        // Centre ring: grey track with a pink arc (scan progress, or this folder's share).
        add_ring_segment(&mut mesh, center, core_inner, core_outer, 0.0, std::f32::consts::TAU, if over_core { Color32::from_gray(0x38) } else { PANEL_HI });
        let time = ui.input(|i| i.time) as f32;
        let (p0, p1) = if scanning {
            let start = (time * 2.2) % std::f32::consts::TAU;
            (start, start + 1.2)
        } else {
            let share = focus.size as f32 / root_node.size.max(1) as f32;
            (0.0, std::f32::consts::TAU * share.clamp(0.01, 1.0))
        };
        add_ring_segment(&mut mesh, center, core_outer - 4.0, core_outer - 1.0, p0, p1, ACCENT);
        painter.add(egui::Shape::mesh(mesh));

        painter.circle_filled(center, core_inner, PANEL);
        painter.text(center - Vec2::new(0.0, 8.0), Align2::CENTER_CENTER, size_text(focus.size), bold(22.0), TEXT);
        painter.text(center + Vec2::new(0.0, 14.0), Align2::CENTER_CENTER, &focus.name, FontId::proportional(11.5), MUTED);

        if scanning {
            let files = scan.progress.files.load(Ordering::Relaxed);
            let bytes = scan.progress.bytes.load(Ordering::Relaxed);
            let text = format!("Scanning · {files} files · {}", size_text(bytes));
            let galley = painter.layout_no_wrap(text, FontId::proportional(12.0), TEXT);
            let pill = Rect::from_center_size(Pos2::new(area.center().x, area.top() + 14.0), galley.size() + Vec2::new(34.0, 12.0));
            painter.rect_filled(pill, 14.0, PANEL_HI);
            painter.circle_filled(pill.left_center() + Vec2::new(13.0, 0.0), 3.5, ACCENT);
            painter.galley(pill.left_center() + Vec2::new(22.0, -galley.size().y / 2.0), galley, TEXT);
            let stop = ui.interact(pill, ui.id().with("scan_pill"), Sense::click()).on_hover_text("Click to stop scanning");
            if stop.clicked() {
                scan.progress.cancel.store(true, Ordering::Relaxed);
            }
        }

        // Interaction with the chart (only once the scan has finished).
        let response = ui.interact(area, ui.id().with("ring_chart"), Sense::click());
        if scan.result.is_none() {
            return;
        }
        if let Some(index) = hovered {
            let s = &slices[index];
            if let Some(node) = root_node.at(&s.path) {
                let full = root_node.full_path(&scan.root, &s.path);
                let share = node.size as f64 * 100.0 / focus.size.max(1) as f64;
                response.clone().on_hover_text(format!("{}\n{} · {share:.1}% of {}", full.display(), size_text(node.size), focus.name));
                if response.clicked() && node.is_dir {
                    *pick = Some(Pick::Open(s.path.clone()));
                }
                let target = Target::from_tree(root_node, &scan.root, &s.path);
                let selected = is_selected(scan, &target.full);
                let group = node.is_group;
                response.context_menu(|ui| item_menu(ui, pick, &target, selected, group, false));
            }
        } else if over_core && response.clicked() && !scan.focus.is_empty() {
            let mut up = scan.focus.clone();
            up.pop();
            *pick = Some(Pick::Open(up));
        }
    }

    fn draw_side_panel(ui: &mut Ui, scan: &mut ScanState, area: Rect, pick: &mut Option<Pick>) {
        card_behind(ui, area, 16);
        let inner = area.shrink(14.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)), |ui| {
            let (name, size, files, items) = match &scan.result {
                Some(result) => {
                    let node = result.root.at(&scan.focus).unwrap_or(&result.root);
                    (node.name.clone(), node.size, node.files, node.children.len())
                }
                None => (scan.title.clone(), scan.progress.bytes.load(Ordering::Relaxed), scan.progress.files.load(Ordering::Relaxed), 0),
            };
            ui.horizontal(|ui| {
                let size_label = RichText::new(size_text(size)).font(bold(17.0)).color(TEXT);
                let name_width = (ui.available_width() - 110.0).max(60.0);
                ui.allocate_ui_with_layout(Vec2::new(name_width, 24.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(&name).font(bold(17.0)).color(TEXT)).truncate());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(size_label);
                });
            });
            ui.label(RichText::new(format!("{files} files · {items} items")).size(11.5).color(MUTED));
            if let Some(result) = &scan.result {
                let mut notes = vec![format!("{} folders scanned", result.folder_count)];
                if result.skipped > 0 {
                    notes.push(format!("{} skipped (no permission)", result.skipped));
                }
                if result.cancelled {
                    notes.push("stopped early".into());
                }
                ui.label(RichText::new(notes.join(" · ")).size(11.0).color(MUTED));
            }
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                for (index, label) in ["Contents", "Largest files", "Types"].iter().enumerate() {
                    if choice_capsule(ui, label, scan.tab == index, CAPSULE_SMALL).clicked() {
                        scan.tab = index;
                    }
                }
            });
            ui.add_space(2.0);
            if scan.tab < 2 {
                ui.label(RichText::new("Tick ○ to select for deleting · 📂 shows it in File Explorer · right-click for more").size(10.5).color(MUTED));
            }
            ui.add_space(4.0);

            let list_height = (ui.available_height() - 90.0).max(60.0);
            egui::ScrollArea::vertical().id_salt("analyzer_side").max_height(list_height).auto_shrink([false, false]).show(ui, |ui| {
                let Some(result) = &scan.result else {
                    ui.label(RichText::new("The list fills in when the scan finishes.").size(12.0).color(MUTED));
                    return;
                };
                let focus = result.root.at(&scan.focus).unwrap_or(&result.root);
                match scan.tab {
                    0 => {
                        let mut angle_turn = 0.0f32;
                        for (index, child) in focus.children.iter().enumerate() {
                            let share = child.size as f32 / focus.size.max(1) as f32;
                            let color = slice_color(angle_turn + share / 2.0, 1, child.is_group);
                            angle_turn += share;
                            let mut path = scan.focus.clone();
                            path.push(index);
                            let target = Target::from_tree(&result.root, &scan.root, &path);
                            let selected = is_selected_in(&scan.collected, &target.full);
                            let kind = if child.is_group { RowKind::Plain } else if child.is_dir { RowKind::Folder } else { RowKind::File };
                            let row = side_row(ui, color, &child.name, child.size, kind, selected);
                            let row_response = row.row.clone().on_hover_text(target.full.display().to_string());
                            if row.check_clicked {
                                *pick = Some(Pick::Toggle(target.clone()));
                            } else if row.reveal_clicked {
                                *pick = Some(Pick::Reveal(target.full.clone(), !target.is_dir));
                            } else if row_response.double_clicked() && !child.is_dir {
                                *pick = Some(Pick::Reveal(target.full.clone(), true));
                            } else if row_response.clicked() {
                                if child.is_dir {
                                    *pick = Some(Pick::Open(path.clone()));
                                } else if !child.is_group {
                                    *pick = Some(Pick::Toggle(target.clone()));
                                }
                            }
                            let group = child.is_group;
                            row_response.context_menu(|ui| item_menu(ui, pick, &target, selected, group, false));
                        }
                    }
                    1 => {
                        for (path, bytes) in &result.largest_files {
                            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                            let target = Target {
                                tree: resolve(&result.root, &scan.root, path),
                                full: path.clone(),
                                size: *bytes,
                                is_dir: false,
                                name: name.clone(),
                            };
                            let selected = is_selected_in(&scan.collected, path);
                            let row = side_row(ui, ACCENT, &name, *bytes, RowKind::File, selected);
                            let folder = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
                            let row_response = row.row.clone().on_hover_text(format!("{name}\nin {folder}"));
                            if row.check_clicked {
                                *pick = Some(Pick::Toggle(target.clone()));
                            } else if row.reveal_clicked || row_response.double_clicked() {
                                *pick = Some(Pick::Reveal(path.clone(), true));
                            } else if row_response.clicked() {
                                *pick = Some(Pick::Toggle(target.clone()));
                            }
                            row_response.context_menu(|ui| item_menu(ui, pick, &target, selected, false, true));
                        }
                    }
                    _ => {
                        for (ext, bytes, count) in &result.types {
                            side_row(ui, super::COLOR_STRIPED, &format!("{ext}  ·  {count} files"), *bytes, RowKind::Plain, false);
                        }
                    }
                }
            });

            // Free space footer.
            ui.add_space(4.0);
            let (line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(line, 0.0, BORDER);
            ui.add_space(6.0);
            let collected = collected_size(scan);
            footer_row(ui, "Free space", scan.free.map(size_text).unwrap_or_else(|| "—".into()), MUTED, TEXT);
            footer_row(
                ui,
                "Free + collected",
                scan.free.map(|f| size_text(f + collected)).unwrap_or_else(|| size_text(collected)),
                MUTED,
                ACCENT,
            );
        });
    }

    /// Returns true when the person presses the Recycle Bin button.
    fn draw_tray(ui: &mut Ui, scan: &mut ScanState, area: Rect) -> bool {
        card_behind(ui, area, 16);
        let mut pressed = false;
        let mut remove: Option<usize> = None;
        // Right side first (button, then the total), so the chips only get the space that is left.
        ui.scope_builder(egui::UiBuilder::new().max_rect(area.shrink2(Vec2::new(12.0, 10.0))).layout(Layout::right_to_left(Align::Center)), |ui| {
            let total = collected_size(scan);
            if dark_button(ui, "🗑 Move to Recycle Bin", RED, !scan.collected.is_empty()).clicked() {
                pressed = true;
            }
            if !scan.collected.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("{} selected · {}", scan.collected.len(), size_text(total))).font(bold(12.5)).color(ACCENT));
                ui.add_space(8.0);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let room = ui.available_width().max(40.0);
                if scan.collected.is_empty() {
                    ui.add(egui::Label::new(RichText::new("Tick files or folders, or right-click slices, to select them for deleting").size(12.5).color(MUTED)).truncate());
                    return;
                }
                egui::ScrollArea::horizontal().id_salt("tray").max_width(room).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (index, item) in scan.collected.iter().enumerate() {
                            let chip = egui::Button::new(RichText::new(format!("{}  ×", short_name(&item.name, 28))).size(11.5).color(TEXT))
                                .fill(PANEL_HI)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(255));
                            if ui.add(chip).on_hover_text(format!("{}\n{}\nClick to unselect", item.full.display(), size_text(item.size))).clicked() {
                                remove = Some(index);
                            }
                        }
                    });
                });
            });
        });
        if let Some(index) = remove {
            scan.collected.remove(index);
        }
        pressed
    }

    fn recycle_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm_recycle {
            return;
        }
        let Some(scan) = &self.scan else {
            self.confirm_recycle = false;
            return;
        };
        if scan.result.is_none() {
            self.confirm_recycle = false;
            return;
        }
        let items: Vec<Target> = scan.collected.clone();
        let total: u64 = items.iter().map(|i| i.size).sum();
        let mut go = false;
        let mut cancel = false;
        modal(ctx, "Move to Recycle Bin?", 520.0, |ui| {
            ui.label(format!("These {} item(s), {} in total, will be moved to the Recycle Bin. You can restore them from there.", items.len(), size_text(total)));
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                for item in &items {
                    ui.label(RichText::new(format!("{}  ({})", item.full.display(), size_text(item.size))).size(12.0));
                }
            });
            ui.label(RichText::new("Space is freed when the Recycle Bin is emptied.").size(12.0));
            match right_buttons(ui, &["Move to Recycle Bin", "Cancel"]) {
                Some(0) => go = true,
                Some(_) => cancel = true,
                None => {}
            }
        });
        if cancel {
            self.confirm_recycle = false;
        }
        if go {
            self.confirm_recycle = false;
            self.start_recycling(ctx, items);
        }
    }

    /// Hands the items to a worker thread; results come back one per item, in order.
    fn start_recycling(&mut self, ctx: &egui::Context, mut items: Vec<Target>) {
        // Later siblings first, so earlier indexes stay valid while removing.
        items.sort_by(|a, b| b.tree.cmp(&a.tree));
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let work: Vec<(PathBuf, bool)> = items.iter().map(|i| (i.full.clone(), i.is_dir)).collect();
        let worker_stop = stop.clone();
        let repaint = ctx.clone();
        let spawned = std::thread::Builder::new().name("recycle".into()).spawn(move || {
            for (path, is_dir) in work {
                if worker_stop.load(Ordering::Relaxed) {
                    break;
                }
                if tx.send(analyzer::recycle(&path, is_dir)).is_err() {
                    break;
                }
                repaint.request_repaint();
            }
            repaint.request_repaint();
        });
        if let Err(e) = spawned {
            self.message = Some(format!("Could not start moving to the Recycle Bin: {e}"));
            return;
        }
        self.recycling = Some(Recycling { items, receiver: rx, stop, finished: 0, moved: 0, errors: Vec::new(), started: Instant::now() });
    }

    /// Takes in finished items, shows progress, and reports when the worker is done.
    fn recycling_progress(&mut self, ctx: &egui::Context) {
        let Some(job) = &mut self.recycling else {
            return;
        };
        let mut worker_done = false;
        loop {
            match job.receiver.try_recv() {
                Ok(outcome) => {
                    let item = &job.items[job.finished];
                    job.finished += 1;
                    match outcome {
                        Ok(()) => {
                            job.moved += 1;
                            if let Some(scan) = &mut self.scan {
                                remove_from_scan(scan, item);
                            }
                        }
                        Err(e) => job.errors.push(e),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    worker_done = true;
                    break;
                }
            }
        }

        if worker_done {
            let Some(job) = self.recycling.take() else { return };
            let handled = &job.items[..job.finished];
            if let Some(scan) = &mut self.scan {
                // Items the person stopped before stay selected.
                scan.collected.retain(|c| !handled.iter().any(|h| h.full == c.full));
                if let Some(result) = &scan.result {
                    if result.root.at(&scan.focus).is_none() {
                        scan.focus.clear();
                    }
                }
            }
            let mut text = format!("{} item(s) moved to the Recycle Bin.", job.moved);
            let skipped = job.items.len() - job.finished;
            if skipped > 0 {
                text.push_str(&format!(" Stopped before {skipped} item(s); they are still selected."));
            }
            if !job.errors.is_empty() {
                text.push_str(&format!("\n\nNot moved:\n{}", job.errors.join("\n")));
            }
            self.message = Some(text);
            return;
        }

        let total = job.items.len();
        let current = job.items.get(job.finished).map(|i| i.full.display().to_string()).unwrap_or_default();
        let stopping = job.stop.load(Ordering::Relaxed);
        let seconds = job.started.elapsed().as_secs();
        let mut stop_pressed = false;
        modal(ctx, "Moving to the Recycle Bin…", 520.0, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(16.0).color(ACCENT));
                ui.label(RichText::new(format!("{} of {}", (job.finished + 1).min(total), total)).strong());
                ui.label(RichText::new(format!("· {}:{:02}", seconds / 60, seconds % 60)).color(MUTED));
            });
            ui.add_space(4.0);
            ui.add(egui::ProgressBar::new(job.finished as f32 / total.max(1) as f32).desired_height(6.0).fill(ACCENT));
            ui.add_space(6.0);
            ui.label(RichText::new(current).size(12.0).color(MUTED));
            ui.add_space(4.0);
            ui.label(
                RichText::new("Folders with many files can take a few minutes. Windows is still working; the window stays open.")
                    .size(12.0),
            );
            let label = if stopping { "Stopping after this item…" } else { "Stop after this item" };
            ui.add_enabled_ui(!stopping, |ui| {
                if right_buttons(ui, &[label]).is_some() {
                    stop_pressed = true;
                }
            });
        });
        if stop_pressed {
            job.stop.store(true, Ordering::Relaxed);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

/// A file or folder that can be selected for deleting, revealed or opened.
#[derive(Clone, Debug)]
struct Target {
    /// Where it sits in the scanned tree; None for a file summed into a "smaller files" slice.
    tree: Option<Vec<usize>>,
    full: PathBuf,
    size: u64,
    is_dir: bool,
    name: String,
}

impl Target {
    fn from_tree(root: &Node, scan_root: &std::path::Path, path: &[usize]) -> Target {
        let node = root.at(path);
        Target {
            tree: Some(path.to_vec()),
            full: root.full_path(scan_root, path),
            size: node.map(|n| n.size).unwrap_or(0),
            is_dir: node.map(|n| n.is_dir).unwrap_or(false),
            name: node.map(|n| n.name.clone()).unwrap_or_default(),
        }
    }
}

enum Pick {
    Open(Vec<usize>),
    Toggle(Target),
    Reveal(PathBuf, bool),
    OpenFolderOf(PathBuf),
}

/// Takes a moved item out of the scanned tree and the largest-files list.
fn remove_from_scan(scan: &mut ScanState, item: &Target) {
    let Some(result) = &mut scan.result else { return };
    match &item.tree {
        Some(path) => {
            result.root.remove(path);
        }
        // A file summed into a "smaller files" slice: take it off that slice.
        None => {
            if let Some(parent) = item.full.parent().and_then(|p| resolve(&result.root, &scan.root, p)) {
                result.root.subtract_from_group(&parent, item.size);
            }
        }
    }
    result.largest_files.retain(|(p, _)| !p.starts_with(&item.full));
}

/// Finds the tree position of a path on disk, or None when it isn't listed by name.
fn resolve(root: &Node, scan_root: &std::path::Path, full: &std::path::Path) -> Option<Vec<usize>> {
    let relative = full.strip_prefix(scan_root).ok()?;
    let mut node = root;
    let mut path = Vec::new();
    for part in relative.components() {
        let name = part.as_os_str().to_string_lossy();
        let index = node.children.iter().position(|c| !c.is_group && c.name == name)?;
        path.push(index);
        node = &node.children[index];
    }
    Some(path)
}

fn is_selected_in(collected: &[Target], full: &std::path::Path) -> bool {
    collected.iter().any(|c| c.full == full)
}

fn is_selected(scan: &ScanState, full: &std::path::Path) -> bool {
    is_selected_in(&scan.collected, full)
}

/// Selects or unselects an item for the Recycle Bin.
fn toggle(scan: &mut ScanState, target: Target) -> Result<(), String> {
    if let Some(index) = scan.collected.iter().position(|c| c.full == target.full) {
        scan.collected.remove(index);
        return Ok(());
    }
    if analyzer::is_protected_path(&target.full) {
        return Err(format!("{} is a Windows or system location, so it can't be deleted here.", target.full.display()));
    }
    // A selected folder already covers everything inside it.
    if scan.collected.iter().any(|c| c.is_dir && target.full.starts_with(&c.full)) {
        return Err(format!("{} is inside a folder you already selected.", target.name));
    }
    // Selecting a folder replaces anything selected inside it.
    scan.collected.retain(|c| !c.full.starts_with(&target.full));
    scan.collected.push(target);
    Ok(())
}

/// Shortens long names in the middle ("db-postgres…20241017.zip") so chips stay small.
fn short_name(name: &str, max: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= max {
        return name.to_string();
    }
    let head = (max - 1) * 3 / 5;
    let tail = max - 1 - head;
    let start: String = chars[..head].iter().collect();
    let end: String = chars[chars.len() - tail..].iter().collect();
    format!("{start}…{end}")
}

fn collected_size(scan: &ScanState) -> u64 {
    scan.collected.iter().map(|c| c.size).sum()
}

/// The right-click menu shared by slices and list rows.
fn item_menu(ui: &mut Ui, pick: &mut Option<Pick>, target: &Target, selected: bool, group: bool, from_file_list: bool) {
    if group {
        ui.label(RichText::new("Many small files; open their folder to see them").size(12.0));
        return;
    }
    if target.is_dir {
        if let Some(path) = &target.tree {
            if ui.button("📁  Open").clicked() {
                *pick = Some(Pick::Open(path.clone()));
                ui.close();
            }
        }
    } else if from_file_list && ui.button("📁  Open its folder here").clicked() {
        *pick = Some(Pick::OpenFolderOf(target.full.clone()));
        ui.close();
    }
    if ui.button("📂  Show in File Explorer").clicked() {
        *pick = Some(Pick::Reveal(target.full.clone(), !target.is_dir));
        ui.close();
    }
    let label = if selected { "↩  Unselect" } else { "🗑  Select for deleting" };
    if ui.button(label).clicked() {
        *pick = Some(Pick::Toggle(target.clone()));
        ui.close();
    }
}

#[derive(Clone, Copy, PartialEq)]
enum RowKind {
    Folder,
    File,
    /// Not selectable (types, "smaller files").
    Plain,
}

struct RowResponse {
    row: egui::Response,
    check_clicked: bool,
    reveal_clicked: bool,
}

/// A list row: a tick circle (for files and folders), the name, a reveal button on hover, and the size.
fn side_row(ui: &mut Ui, color: Color32, name: &str, size: u64, kind: RowKind, selected: bool) -> RowResponse {
    let (rect, row) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    let selectable = kind != RowKind::Plain;
    let check_rect = Rect::from_center_size(rect.left_center() + Vec2::new(11.0, 0.0), Vec2::splat(22.0));
    let reveal_rect = Rect::from_center_size(rect.right_center() - Vec2::new(86.0, 0.0), Vec2::new(24.0, 22.0));
    let check = selectable.then(|| ui.interact(check_rect, row.id.with("check"), Sense::click()));
    let reveal = (selectable && (row.hovered() || selected)).then(|| ui.interact(reveal_rect, row.id.with("reveal"), Sense::click()));

    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 8.0, SELECT);
    } else if row.hovered() || reveal.as_ref().map(|r| r.hovered()).unwrap_or(false) || check.as_ref().map(|c| c.hovered()).unwrap_or(false) {
        painter.rect_filled(rect, 7.0, PANEL_HI);
    }
    let dot = check_rect.center();
    if selected {
        painter.circle_filled(dot, 7.0, ACCENT);
        let tick = [dot + Vec2::new(-3.2, 0.2), dot + Vec2::new(-0.8, 2.6), dot + Vec2::new(3.4, -2.4)];
        painter.line_segment([tick[0], tick[1]], Stroke::new(1.8, Color32::WHITE));
        painter.line_segment([tick[1], tick[2]], Stroke::new(1.8, Color32::WHITE));
    } else {
        let hot = check.as_ref().map(|c| c.hovered()).unwrap_or(false);
        match kind {
            RowKind::Folder => painter.circle_filled(dot, 4.5, color),
            RowKind::File => painter.circle_stroke(dot, 4.0, Stroke::new(1.5, color)),
            RowKind::Plain => painter.circle_filled(dot, 4.5, color),
        };
        if hot {
            painter.circle_stroke(dot, 7.0, Stroke::new(1.5, TEXT));
        }
    }
    let name_right = if reveal.is_some() { reveal_rect.left() - 4.0 } else { rect.right() - 80.0 };
    let clip = Rect::from_min_max(rect.min, Pos2::new(name_right, rect.bottom()));
    painter.with_clip_rect(clip).text(rect.left_center() + Vec2::new(26.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(13.0), TEXT);
    if let Some(reveal) = &reveal {
        let fill = if reveal.hovered() { BORDER } else { Color32::TRANSPARENT };
        painter.rect_filled(reveal_rect, 6.0, fill);
        painter.text(reveal_rect.center(), Align2::CENTER_CENTER, "📂", FontId::proportional(13.0), MUTED);
    }
    painter.text(rect.right_center() - Vec2::new(8.0, 0.0), Align2::RIGHT_CENTER, size_text(size), FontId::proportional(12.5), MUTED);

    let check_clicked = check.map(|c| c.on_hover_text(if selected { "Unselect" } else { "Select for deleting" }).clicked()).unwrap_or(false);
    let reveal_clicked = reveal.map(|r| r.on_hover_text("Show in File Explorer").clicked()).unwrap_or(false);
    RowResponse { row, check_clicked, reveal_clicked }
}

fn footer_row(ui: &mut Ui, label: &str, value: String, label_color: Color32, value_color: Color32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.5).color(label_color));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(value).font(bold(12.5)).color(value_color));
        });
    });
}

/// Drive and folder chosen from lists (no typing). Returns the folder to scan when asked.
fn folder_picker_ui(ui: &mut Ui, picker: &mut FolderPicker) -> Option<String> {
    let mut go_to: Option<String> = None;
    let mut scan = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Drive").size(12.5).color(MUTED));
        let current: String = picker.root.chars().take(3).collect();
        egui::ComboBox::from_id_salt("picker_drive").selected_text(current.clone()).width(80.0).show_ui(ui, |ui| {
            for drive in &picker.drives {
                if ui.selectable_label(*drive == current, drive.as_str()).clicked() {
                    go_to = Some(drive.clone());
                }
            }
        });
        ui.label(RichText::new("Folder").size(12.5).color(MUTED));
        let inside = if picker.subfolders.is_empty() { "No folders inside" } else { "Open a folder inside…" };
        ui.add_enabled_ui(!picker.subfolders.is_empty(), |ui| {
            egui::ComboBox::from_id_salt("picker_folder").selected_text(inside).width(200.0).height(320.0).show_ui(ui, |ui| {
                for name in &picker.subfolders {
                    if ui.selectable_label(false, format!("📁 {name}")).clicked() {
                        go_to = Some(std::path::Path::new(&picker.root).join(name).display().to_string());
                    }
                }
            });
        });
        let parent = std::path::Path::new(&picker.root).parent().map(|p| p.display().to_string());
        if dark_button(ui, "⬆ Up", PANEL_HI, parent.is_some()).clicked() {
            go_to = parent;
        }
    });
    ui.horizontal(|ui| {
        ui.add(egui::Label::new(RichText::new(&picker.root).font(bold(13.0)).color(TEXT)).truncate());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if dark_button(ui, "⚡ Scan this folder", ACCENT, true).clicked() {
                scan = Some(picker.root.clone());
            }
        });
    });
    if let Some(folder) = go_to {
        picker.open(folder);
    }
    scan
}

/// Opens File Explorer at a folder, or with a file selected.
fn show_in_explorer(path: &std::path::Path, is_file: bool) {
    if !cfg!(windows) {
        return;
    }
    let mut command = std::process::Command::new("explorer.exe");
    if is_file {
        command.arg(format!("/select,{}", path.display()));
    } else {
        command.arg(path);
    }
    let _ = command.spawn();
}

// ---------- treemap view ----------

/// One colour family per top-level item, from the same system palette as the Partitions page.
const TREEMAP_HUES: [Color32; 8] = [
    super::COLOR_PRIMARY,
    theme::PINK,
    super::COLOR_SPANNED,
    super::COLOR_MIRRORED,
    super::COLOR_SIMPLE,
    theme::CYAN,
    Color32::from_rgb(0x58, 0x56, 0xD6),
    super::COLOR_STRIPED,
];
const HEADER: f32 = 17.0;
const MAX_TREEMAP_DEPTH: usize = 7;

struct TreeBox {
    rect: Rect,
    path: Vec<usize>,
    depth: usize,
    hue: Color32,
    is_dir: bool,
    is_group: bool,
}

/// `family` is the colour and palette position chosen for the branch so far.
fn layout_tree(node: &Node, path: &mut Vec<usize>, depth: usize, rect: Rect, family: Option<(Color32, usize)>, out: &mut Vec<TreeBox>) {
    let sizes: Vec<u64> = node.children.iter().map(|c| c.size).collect();
    for (index, cell) in super::treemap::squarify(&sizes, rect) {
        let child = &node.children[index];
        let cell = cell.shrink(1.0);
        if cell.width() < 2.0 || cell.height() < 2.0 {
            continue;
        }
        path.push(index);
        // The first two levels get their own colours (as in the reference); deeper levels keep their parent's.
        let (hue, seed) = match (depth, family) {
            (1, _) | (_, None) => (TREEMAP_HUES[index % TREEMAP_HUES.len()], index),
            (2, Some((_, seed))) => (TREEMAP_HUES[(seed + index) % TREEMAP_HUES.len()], seed),
            (_, Some(f)) => f,
        };
        out.push(TreeBox { rect: cell, path: path.clone(), depth, hue, is_dir: child.is_dir, is_group: child.is_group });
        if child.is_dir && !child.children.is_empty() && depth < MAX_TREEMAP_DEPTH && cell.width() > 30.0 && cell.height() > HEADER + 14.0 {
            let content = Rect::from_min_max(cell.min + Vec2::new(3.0, HEADER), cell.max - Vec2::new(3.0, 3.0));
            layout_tree(child, path, depth + 1, content, Some((hue, seed)), out);
        }
        path.pop();
    }
}

fn draw_treemap(ui: &mut Ui, scan: &mut ScanState, area: Rect, pick: &mut Option<Pick>) {
    card_behind(ui, area, 16);
    let inner = area.shrink(10.0);
    let painter = ui.painter_at(area);

    let scanning = scan.receiver.is_some();
    let live: Node;
    let (root_node, focus_path): (&Node, Vec<usize>) = match &scan.result {
        Some(result) => {
            if result.root.at(&scan.focus).is_none() {
                scan.focus.clear();
            }
            (&result.root, scan.focus.clone())
        }
        None => {
            let mut children = scan.progress.partial.lock().map(|p| p.clone()).unwrap_or_default();
            children.sort_by(|a, b| b.size.cmp(&a.size));
            let sum: u64 = children.iter().map(|c| c.size).sum();
            live = Node { name: scan.title.clone(), size: sum, is_dir: true, children, ..Default::default() };
            (&live, Vec::new())
        }
    };
    let focus = root_node.at(&focus_path).unwrap_or(root_node);

    let mut boxes = Vec::new();
    let mut path = focus_path.clone();
    layout_tree(focus, &mut path, 1, inner, None, &mut boxes);

    let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|p| inner.contains(*p));
    let hovered = pointer.and_then(|p| boxes.iter().rposition(|b| b.rect.contains(p)));

    for (index, b) in boxes.iter().enumerate() {
        let Some(node) = root_node.at(&b.path) else { continue };
        let clip = painter.with_clip_rect(b.rect.intersect(inner));
        let (fill, text, sub) = if b.is_group {
            (Color32::from_gray(0x2C), TEXT, MUTED)
        } else if b.is_dir {
            let t = (0.80 - 0.06 * (b.depth - 1) as f32).max(0.5);
            (lerp(b.hue, Color32::BLACK, t), TEXT, MUTED)
        } else {
            (lerp(b.hue, Color32::BLACK, 0.45), TEXT, theme::TEXT_DIM)
        };
        painter.rect_filled(b.rect, 4.0, fill);
        if b.is_dir {
            painter.rect_stroke(b.rect, 4.0, Stroke::new(1.0, lerp(b.hue, Color32::BLACK, 0.35)), egui::StrokeKind::Inside);
        }
        if Some(index) == hovered {
            painter.rect_filled(b.rect, 4.0, theme::SURFACE_HOVER);
        }

        let w = b.rect.width();
        let h = b.rect.height();
        if b.is_dir && h >= 14.0 && w >= 34.0 {
            let y = b.rect.top() + HEADER / 2.0;
            clip.text(Pos2::new(b.rect.left() + 5.0, y), Align2::LEFT_CENTER, &node.name, bold(11.0), text);
            if w >= 120.0 {
                clip.text(Pos2::new(b.rect.right() - 5.0, y), Align2::RIGHT_CENTER, size_text(node.size), FontId::proportional(10.5), sub);
            }
        } else if !b.is_dir && w >= 40.0 && h >= 18.0 {
            clip.text(b.rect.left_top() + Vec2::new(5.0, 4.0), Align2::LEFT_TOP, &node.name, bold(11.0), text);
            if h >= 32.0 {
                clip.text(b.rect.left_top() + Vec2::new(5.0, 18.0), Align2::LEFT_TOP, size_text(node.size), FontId::proportional(10.5), sub);
            }
        }
    }
    // Selected items get an accent outline on top of everything.
    for b in &boxes {
        let full = root_node.full_path(&scan.root, &b.path);
        if is_selected(scan, &full) {
            painter.rect_stroke(b.rect, 4.0, Stroke::new(2.5, ACCENT), egui::StrokeKind::Inside);
        }
    }

    if boxes.is_empty() {
        let text = if scanning { "Folders appear here as the scan finishes them…" } else { "This folder is empty." };
        painter.text(inner.center(), Align2::CENTER_CENTER, text, FontId::proportional(13.0), MUTED);
    }
    if scanning {
        let files = scan.progress.files.load(Ordering::Relaxed);
        let bytes = scan.progress.bytes.load(Ordering::Relaxed);
        let label = format!("Scanning · {files} files · {}", size_text(bytes));
        let galley = painter.layout_no_wrap(label, FontId::proportional(12.0), TEXT);
        let pill = Rect::from_center_size(Pos2::new(inner.center().x, inner.top() + 16.0), galley.size() + Vec2::new(34.0, 12.0));
        painter.rect_filled(pill, 14.0, PANEL_HI);
        painter.circle_filled(pill.left_center() + Vec2::new(13.0, 0.0), 3.5, ACCENT);
        painter.galley(pill.left_center() + Vec2::new(22.0, -galley.size().y / 2.0), galley, TEXT);
        if ui.interact(pill, ui.id().with("treemap_pill"), Sense::click()).on_hover_text("Click to stop scanning").clicked() {
            scan.progress.cancel.store(true, Ordering::Relaxed);
        }
        return;
    }

    let response = ui.interact(inner, ui.id().with("treemap"), Sense::click());
    let Some(index) = hovered else { return };
    let b = &boxes[index];
    let Some(node) = root_node.at(&b.path) else { return };
    let target = Target::from_tree(root_node, &scan.root, &b.path);
    let share = node.size as f64 * 100.0 / focus.size.max(1) as f64;
    let response = response.on_hover_text(format!("{}\n{} · {share:.1}% of {}", target.full.display(), size_text(node.size), focus.name));
    if response.double_clicked() && !b.is_dir && !b.is_group {
        *pick = Some(Pick::Reveal(target.full.clone(), true));
    } else if response.clicked() {
        if b.is_dir {
            *pick = Some(Pick::Open(b.path.clone()));
        } else if !b.is_group {
            *pick = Some(Pick::Toggle(target.clone()));
        }
    }
    let selected = is_selected(scan, &target.full);
    let group = b.is_group;
    response.context_menu(|ui| item_menu(ui, pick, &target, selected, group, false));
}
