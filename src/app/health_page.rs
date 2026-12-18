//! The Disk Health page: per-drive Overview, Temperature, S.M.A.R.T., Information and Performance,
//! in the same black style as the Partitions page. Readings come from `crate::health`.

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};

use super::theme;
use super::widgets::{bold, capsule, card_frame, choice_capsule, Capsule, CAPSULE_REGULAR, CAPSULE_SMALL};
use crate::health::{self, DriveState, Monitor, NvmeHealth, Rating};
use crate::model::*;
use crate::surface::{self, Cell, Running, SeekState, SurfaceMode, SurfaceState};

const BG: Color32 = super::BACKGROUND;
const CARD: Color32 = super::CARD;
const FILL: Color32 = theme::TRACK;
const LINE: Color32 = super::SEPARATOR;
const TEXT: Color32 = super::LABEL;
const MUTED: Color32 = super::DETAIL_TEXT;
const ACCENT: Color32 = super::ACCENT;
const SELECT: Color32 = super::SELECT_FILL;
const GREEN: Color32 = super::COLOR_SIMPLE;
const ORANGE: Color32 = super::COLOR_SPANNED;
const RED: Color32 = super::COLOR_RAID5;
const YELLOW: Color32 = super::COLOR_MIRRORED;
const GREY_TILE: Color32 = Color32::from_gray(0x48);

const TABS: [&str; 7] = ["✅ Overview", "🔥 Temperature", "📋 S.M.A.R.T.", "ℹ Information", "📈 Performance", "⏱ Tests", "🔔 Log & Alerts"];

pub enum PageAction {
    Stay,
    Back,
    Settings,
}

pub struct HealthPage {
    monitor: Option<Monitor>,
    selected: usize,
    tab: usize,
    temp_tab: usize,
    smart_row: usize,
    surface: Option<Running<SurfaceState>>,
    surface_mode: SurfaceMode,
    seek: Option<Running<SeekState>>,
    test_message: Option<String>,
    /// Set by the "Settings" button on the Log & Alerts tab.
    open_settings: bool,
}

fn rating_color(rating: Rating) -> Color32 {
    match rating {
        Rating::Excellent => GREEN,
        Rating::Good => Color32::from_rgb(0x9A, 0xD8, 0x4A),
        Rating::Fair => ORANGE,
        Rating::Poor | Rating::Bad => RED,
    }
}

fn band_color(band: u8) -> Color32 {
    match band {
        0 => GREEN,
        1 => ORANGE,
        _ => RED,
    }
}

/// 1234567 → "1,234,567"
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn duration_text(hours: u64) -> String {
    let days = hours / 24;
    let rest = hours % 24;
    match days {
        0 => format!("{rest} hours"),
        _ => format!("{days} days, {rest} hours"),
    }
}

fn rate_text(bytes_per_second: f64) -> String {
    if bytes_per_second < 1024.0 * 1024.0 {
        format!("{:.0} KB/s", bytes_per_second / 1024.0)
    } else {
        format!("{:.1} MB/s", bytes_per_second / 1024.0 / 1024.0)
    }
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// A bar filled up to `fraction` with a red → yellow → green gradient, with its value written on it.
fn gradient_bar(ui: &mut Ui, width: f32, fraction: f32, label: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 5.0, FILL);
    let filled = rect.width() * fraction.clamp(0.0, 1.0);
    if filled > 1.0 {
        let mut mesh = egui::epaint::Mesh::default();
        let steps = 24;
        for k in 0..=steps {
            let t = k as f32 / steps as f32;
            let x = rect.left() + filled * t;
            let at = (filled * t) / rect.width();
            let color = if at < 0.5 { mix(RED, YELLOW, at * 2.0) } else { mix(YELLOW, GREEN, (at - 0.5) * 2.0) };
            mesh.colored_vertex(Pos2::new(x, rect.top()), color);
            mesh.colored_vertex(Pos2::new(x, rect.bottom()), color);
            if k > 0 {
                let i = (k as u32) * 2;
                mesh.add_triangle(i - 2, i - 1, i);
                mesh.add_triangle(i - 1, i + 1, i);
            }
        }
        let clip = Rect::from_min_size(rect.min, Vec2::new(filled, rect.height()));
        painter.with_clip_rect(clip).add(egui::Shape::mesh(mesh));
    }
    // Dark ink where the label sits on the bright gradient, so it keeps its contrast.
    let ink = if fraction >= 0.5 { Color32::from_black_alpha(230) } else { TEXT };
    painter.text(rect.center(), Align2::CENTER_CENTER, label, bold(12.0), ink);
}

/// A plain coloured bar for temperatures.
fn value_bar(ui: &mut Ui, width: f32, fraction: f32, color: Color32, label: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 11.0, FILL);
    let filled = Rect::from_min_size(rect.min, Vec2::new((rect.width() * fraction.clamp(0.02, 1.0)).max(22.0), rect.height()));
    painter.rect_filled(filled, 11.0, color);
    painter.text(rect.center(), Align2::CENTER_CENTER, label, bold(12.0), TEXT);
}

/// A left-aligned label in a fixed-width slot.
fn fixed_label(ui: &mut Ui, width: f32, text: RichText) {
    ui.allocate_ui_with_layout(Vec2::new(width, 22.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(width);
        ui.label(text);
    });
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(title.to_uppercase()).size(11.0).color(MUTED));
    ui.add_space(2.0);
}

fn fact_grid(ui: &mut Ui, id: &str, rows: &[(String, String)]) {
    egui::Grid::new(id).num_columns(2).spacing([28.0, 7.0]).striped(false).show(ui, |ui| {
        for (key, value) in rows {
            ui.label(RichText::new(key).size(13.0).color(MUTED));
            ui.label(RichText::new(value).size(13.0).color(TEXT));
            ui.end_row();
        }
    });
}

/// A simple line chart on a white card: points are (x, y); y labels on the left, x labels below.
fn line_chart(ui: &mut Ui, size: Vec2, points: &[(f32, f32)], y_range: Option<(f32, f32)>, unit: &str, x_labels: (&str, &str), color: Color32) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    let plot = Rect::from_min_max(rect.min + Vec2::new(44.0, 8.0), rect.max - Vec2::new(10.0, 24.0));
    painter.rect_filled(plot, 6.0, theme::ROW_HOVER);
    let (mut lo, mut hi) = y_range.unwrap_or_else(|| {
        let lo = points.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
        let hi = points.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
        if lo.is_finite() { (lo, hi) } else { (0.0, 1.0) }
    });
    if hi - lo < 1.0 {
        lo -= 2.0;
        hi += 2.0;
    }
    if y_range.is_none() {
        lo = (lo - (hi - lo) * 0.15).floor();
        hi = (hi + (hi - lo) * 0.15).ceil();
    }
    for k in 0..=4 {
        let t = k as f32 / 4.0;
        let y = plot.bottom() - plot.height() * t;
        painter.hline(plot.x_range(), y, Stroke::new(0.6, LINE));
        let value = lo + (hi - lo) * t;
        painter.text(Pos2::new(plot.left() - 6.0, y), Align2::RIGHT_CENTER, format!("{value:.0}{unit}"), FontId::proportional(10.5), MUTED);
    }
    painter.text(Pos2::new(plot.left(), plot.bottom() + 12.0), Align2::LEFT_CENTER, x_labels.0, FontId::proportional(10.5), MUTED);
    painter.text(Pos2::new(plot.right(), plot.bottom() + 12.0), Align2::RIGHT_CENTER, x_labels.1, FontId::proportional(10.5), MUTED);
    if points.is_empty() {
        painter.text(plot.center(), Align2::CENTER_CENTER, "Collecting readings…", FontId::proportional(12.0), MUTED);
        return;
    }
    let x0 = points.first().map(|p| p.0).unwrap_or(0.0);
    let x1 = points.last().map(|p| p.0).unwrap_or(1.0).max(x0 + 1e-3);
    let to_screen = |p: &(f32, f32)| {
        let tx = if points.len() == 1 { 0.5 } else { (p.0 - x0) / (x1 - x0) };
        let ty = ((p.1 - lo) / (hi - lo)).clamp(0.0, 1.0);
        Pos2::new(plot.left() + plot.width() * tx, plot.bottom() - plot.height() * ty)
    };
    let screen: Vec<Pos2> = points.iter().map(to_screen).collect();
    // Soft area under the line.
    let mut mesh = egui::epaint::Mesh::default();
    let fill = color.gamma_multiply(0.15);
    for (i, p) in screen.iter().enumerate() {
        mesh.colored_vertex(*p, fill);
        mesh.colored_vertex(Pos2::new(p.x, plot.bottom()), fill);
        if i > 0 {
            let k = (i as u32) * 2;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k + 1, k);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.add(egui::Shape::line(screen.clone(), Stroke::new(2.0, color)));
    if let Some(last) = screen.last() {
        painter.circle_filled(*last, 3.5, color);
        let value = points.last().map(|p| p.1).unwrap_or(0.0);
        painter.text(*last + Vec2::new(-6.0, -12.0), Align2::RIGHT_CENTER, format!("{value:.0}{unit}"), bold(11.0), TEXT);
    }
    if let Some(pos) = response.hover_pos() {
        if plot.contains(pos) {
            if let Some((i, _)) = screen.iter().enumerate().min_by(|a, b| (a.1.x - pos.x).abs().total_cmp(&(b.1.x - pos.x).abs())) {
                painter.vline(screen[i].x, plot.y_range(), Stroke::new(1.0, MUTED));
                painter.circle_filled(screen[i], 4.0, color);
                painter.text(screen[i] + Vec2::new(6.0, -12.0), Align2::LEFT_CENTER, format!("{:.0}{unit}", points[i].1), bold(11.0), TEXT);
            }
        }
    }
}

fn tab_pill(ui: &mut Ui, label: &str, selected: bool, small: bool) -> bool {
    choice_capsule(ui, label, selected, if small { CAPSULE_SMALL } else { CAPSULE_REGULAR }).clicked()
}

/// An action button: `main` makes it the primary capsule.
fn action_pill(ui: &mut Ui, label: &str, main: bool, small: bool) -> bool {
    let kind = if main { Capsule::Primary } else { Capsule::Neutral };
    capsule(ui, label, kind, true, if small { CAPSULE_SMALL } else { CAPSULE_REGULAR }).clicked()
}

impl HealthPage {
    pub fn new(monitor: Monitor) -> Self {
        let tab = std::env::var("PARTITION_STUDIO_HEALTH_TAB").ok().and_then(|t| t.parse().ok()).unwrap_or(0).min(TABS.len() - 1);
        HealthPage {
            monitor: Some(monitor),
            selected: 0,
            tab,
            temp_tab: 0,
            smart_row: 0,
            surface: None,
            surface_mode: SurfaceMode::Quick,
            seek: None,
            test_message: None,
            open_settings: false,
        }
    }

    fn is_admin(&self) -> bool {
        self.monitor.as_ref().map(|m| m.admin.load(std::sync::atomic::Ordering::Relaxed)).unwrap_or(false)
    }

    /// A card asking for administrator rights, with the button that restarts the program elevated.
    fn admin_card(&mut self, ui: &mut Ui, why: &str) {
        card_frame().fill(theme::tint(ORANGE, 18)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Administrator rights needed").font(bold(15.0)).color(TEXT));
            ui.label(RichText::new(why).size(13.0).color(TEXT));
            ui.add_space(4.0);
            if action_pill(ui, "Restart as Administrator", true, false) {
                match crate::real::restart_as_admin() {
                    Ok(()) => {
                        crate::tray::shutdown();
                        // Give the tray thread a moment to remove its icon.
                        std::thread::sleep(std::time::Duration::from_millis(200));
                        std::process::exit(0);
                    }
                    Err(e) => self.test_message = Some(format!("Could not restart: {e}")),
                }
            }
        });
    }

    pub fn show(&mut self, ui: &mut Ui, disks: &[Disk]) -> PageAction {
        let ctx = ui.ctx().clone();
        ui.painter().rect_filled(ui.max_rect(), 0.0, BG);
        let drives: Vec<DriveState> = self.monitor.as_ref().and_then(|m| m.drives.lock().ok().map(|d| d.clone())).unwrap_or_default();
        if self.selected >= drives.len() {
            self.selected = 0;
        }
        let mut back = ctx.input(|i| i.key_pressed(egui::Key::Escape));

        let full = ui.max_rect().shrink2(Vec2::new(22.0, 14.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(full).layout(Layout::top_down(Align::Min)), |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Disk Health").font(bold(theme::DISPLAY)).color(TEXT));
                    let note = if self.is_admin() {
                        "Health, temperature, S.M.A.R.T., performance and tests of every drive. Running as administrator."
                    } else {
                        "Health, temperature, S.M.A.R.T. and performance of NVMe drives without administrator rights; SATA/USB and tests need them."
                    };
                    ui.label(RichText::new(note).size(13.0).color(MUTED));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_pill(ui, "‹ Partitions", false, false) {
                        back = true;
                    }
                });
            });
            ui.add_space(10.0);

            let body = ui.available_rect_before_wrap();
            let list_rect = Rect::from_min_size(body.min, Vec2::new(300.0, body.height()));
            let detail_rect = Rect::from_min_max(Pos2::new(list_rect.right() + 16.0, body.top()), body.max);

            ui.scope_builder(egui::UiBuilder::new().max_rect(list_rect).layout(Layout::top_down(Align::Min)), |ui| {
                egui::ScrollArea::vertical().id_salt("health_drives").auto_shrink([false, false]).show(ui, |ui| {
                    if drives.is_empty() {
                        ui.add_space(20.0);
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Looking for drives…").color(MUTED));
                        });
                    }
                    for (index, drive) in drives.iter().enumerate() {
                        if self.drive_card(ui, drive, index == self.selected) {
                            self.selected = index;
                        }
                        ui.add_space(10.0);
                    }
                });
            });

            ui.scope_builder(egui::UiBuilder::new().max_rect(detail_rect).layout(Layout::top_down(Align::Min)), |ui| {
                let Some(drive) = drives.get(self.selected) else { return };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(drive.info.title()).font(bold(22.0)).color(TEXT));
                    ui.label(RichText::new(format!("Disk {} · {} · {}", drive.info.index, drive.info.bus, size_text(drive.info.size))).size(13.0).color(MUTED));
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    for (index, name) in TABS.iter().enumerate() {
                        if tab_pill(ui, name, self.tab == index, false) {
                            self.tab = index;
                        }
                    }
                });
                ui.add_space(10.0);
                let mut scroll = egui::ScrollArea::vertical().id_salt(("health_tab", self.tab)).auto_shrink([false, false]);
                // Picture previews only: PARTITION_STUDIO_HEALTH_SCROLL scrolls the tab down by that many points.
                if let Some(offset) = std::env::var("PARTITION_STUDIO_HEALTH_SCROLL").ok().and_then(|v| v.parse::<f32>().ok()) {
                    scroll = scroll.vertical_scroll_offset(offset);
                }
                scroll.show(ui, |ui| {
                    ui.set_width(ui.available_width() - 8.0);
                    match self.tab {
                        0 => self.overview(ui, drive),
                        1 => self.temperature(ui, drive),
                        2 => self.smart(ui, drive),
                        3 => self.information(ui, drive, disks),
                        4 => self.performance(ui, drive),
                        5 => self.tests(ui, drive),
                        _ => self.log(ui),
                    }
                    ui.add_space(12.0);
                });
            });
        });
        if std::mem::take(&mut self.open_settings) {
            PageAction::Settings
        } else if back {
            PageAction::Back
        } else {
            PageAction::Stay
        }
    }

    fn drive_card(&self, ui: &mut Ui, drive: &DriveState, selected: bool) -> bool {
        let frame = card_frame().fill(if selected { SELECT } else { CARD });
        let response = frame
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (tile, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    let color = if drive.info.bus == "USB" { ORANGE } else { GREY_TILE };
                    ui.painter().rect_filled(tile, 9.0, color);
                    ui.painter().text(tile.center(), Align2::CENTER_CENTER, "🖴", FontId::proportional(18.0), Color32::WHITE);
                    ui.vertical(|ui| {
                        ui.add(egui::Label::new(RichText::new(drive.info.title()).font(bold(14.0)).color(TEXT)).truncate());
                        ui.label(RichText::new(format!("{} · {}", size_text(drive.info.size), drive.info.bus)).size(11.5).color(MUTED));
                    });
                });
                ui.add_space(6.0);
                match drive.summary() {
                    Some(summary) => {
                        let health = summary.health;
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Health").size(12.0).color(MUTED));
                            let (bar, _) = ui.allocate_exact_size(Vec2::new(110.0, 8.0), Sense::hover());
                            ui.painter().rect_filled(bar, 4.0, FILL);
                            ui.painter().rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * health as f32 / 100.0, bar.height())), 4.0, rating_color(summary.rating));
                            ui.label(RichText::new(format!("{health}%")).font(bold(12.0)).color(TEXT));
                            if let Some(c) = summary.celsius {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let band = band_color(health::temperature_band(c, drive.warning_k()));
                                    let chip = egui::Button::new(RichText::new(format!("{c} °C")).font(bold(11.5)).color(band))
                                        .fill(theme::tint(band, 22))
                                        .stroke(Stroke::NONE)
                                        .corner_radius(CornerRadius::same(255))
                                        .sense(Sense::hover());
                                    ui.add(chip);
                                });
                            }
                        });
                    }
                    None => {
                        let text = if self.is_admin() { "This drive doesn't report health data" } else { "Health data needs administrator rights" };
                        ui.label(RichText::new(text).size(11.5).color(MUTED));
                    }
                }
            })
            .response;
        response.interact(Sense::click()).clicked()
    }

    fn no_smart(&mut self, ui: &mut Ui, drive: &DriveState) {
        if !self.is_admin() {
            self.admin_card(
                ui,
                &format!("Windows only shares S.M.A.R.T. of {} drives with programs running as administrator. Information and Performance work without it.", drive.info.bus),
            );
            return;
        }
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("No health data").font(bold(15.0)).color(TEXT));
            ui.label(
                RichText::new(format!(
                    "This {} drive didn't answer S.M.A.R.T. requests. Many USB flash drives and some USB enclosures and RAID controllers don't support them. Information and Performance still work.",
                    drive.info.bus
                ))
                .size(13.0)
                .color(MUTED),
            );
        });
    }

    // ---------- Overview ----------

    fn overview(&mut self, ui: &mut Ui, drive: &DriveState) {
        let Some(summary) = drive.summary() else {
            self.no_smart(ui, drive);
            return;
        };
        let performance = summary.performance;
        let health = summary.health;
        let (rating, lines) = (summary.rating, summary.lines.clone());
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let bar_width = (ui.available_width() - 260.0).clamp(160.0, 420.0);
            for (label, value) in [("Performance", performance), ("Health", health)] {
                ui.horizontal(|ui| {
                    let r = Rating::of(value);
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 8.0, rating_color(r));
                    ui.painter().text(dot.center(), Align2::CENTER_CENTER, if r == Rating::Excellent || r == Rating::Good { "✔" } else { "!" }, FontId::proportional(10.0), Color32::WHITE);
                    fixed_label(ui, 100.0, RichText::new(label).size(14.0).color(TEXT));
                    gradient_bar(ui, bar_width, value as f32 / 100.0, &format!("{value} %"));
                    ui.label(RichText::new(r.name()).font(bold(14.0)).color(TEXT));
                });
                ui.add_space(6.0);
            }
        });
        ui.add_space(10.0);
        let tint = match rating {
            Rating::Excellent | Rating::Good => theme::tint(GREEN, 18),
            Rating::Fair => theme::tint(ORANGE, 18),
            _ => theme::tint(RED, 18),
        };
        card_frame().fill(tint).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let last = lines.len() - 1;
            for (i, line) in lines.iter().enumerate() {
                if i == last {
                    ui.add_space(6.0);
                    ui.label(RichText::new(line).font(bold(13.5)).color(TEXT));
                } else {
                    ui.label(RichText::new(line).size(13.5).color(TEXT));
                }
            }
        });
        ui.add_space(10.0);
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let remaining = match summary.remaining_days {
                    Some(d) if d > 1000 => "more than 1000 days".to_string(),
                    Some(d) => format!("about {d} days"),
                    None => "not enough data to estimate".to_string(),
                };
                let dash = || "—".to_string();
                fact_grid(
                    ui,
                    "overview_facts",
                    &[
                        ("Power on time".into(), summary.power_on_hours.map(duration_text).unwrap_or_else(dash)),
                        ("Estimated remaining lifetime".into(), remaining),
                        ("Lifetime writes".into(), summary.written.map(size_text).unwrap_or_else(dash)),
                        ("Lifetime reads".into(), summary.read.map(size_text).unwrap_or_else(dash)),
                        ("Power cycles".into(), summary.power_cycles.map(grouped).unwrap_or_else(dash)),
                        ("Unsafe shutdowns".into(), summary.unsafe_shutdowns.map(grouped).unwrap_or_else(dash)),
                    ],
                );
                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                    if action_pill(ui, "⟳ Repeat Test", false, false) {
                        if let Some(m) = &self.monitor {
                            m.refresh.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                });
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Health and performance percentages use this app's own rules from the drive's readings.").size(11.0).color(MUTED));
        });
    }

    // ---------- Temperature ----------

    fn temperature(&mut self, ui: &mut Ui, drive: &DriveState) {
        let Some(current) = drive.celsius() else {
            self.no_smart(ui, drive);
            return;
        };
        let warning_k = drive.warning_k();
        let critical_k = drive.identify.as_ref().map(|i| i.critical_temp_k).unwrap_or(0);
        let scale_top = if critical_k > 273 { (critical_k as i32 - 273) as f32 } else { 90.0 };
        let today = drive.stats.days.get(&health::today()).copied();
        let nvme = drive.health.clone();
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let width = (ui.available_width() - 300.0).clamp(160.0, 360.0);
            let row = |ui: &mut Ui, label: &str, value: Option<f32>| {
                ui.horizontal(|ui| {
                    fixed_label(ui, 250.0, RichText::new(label).size(13.5).color(TEXT));
                    match value {
                        Some(v) => {
                            let band = health::temperature_band(v.round() as i32, warning_k);
                            value_bar(ui, width, v / scale_top, band_color(band).gamma_multiply(0.9), &format!("{v:.1} °C").replace(".0 °C", " °C"));
                        }
                        None => {
                            ui.label(RichText::new("No readings yet").size(13.0).color(MUTED));
                        }
                    }
                });
                ui.add_space(4.0);
            };
            row(ui, "Current temperature", Some(current as f32));
            row(ui, "Average temperature (today)", today.map(|d| d.0 as f32 / d.1.max(1) as f32));
            row(ui, "Maximum temperature (today)", today.map(|d| d.2 as f32));
            row(ui, "Minimum temperature (today)", today.map(|d| d.3 as f32));
            row(ui, "Maximum temperature (ever measured)", (!drive.stats.days.is_empty()).then_some(drive.stats.lifetime_max as f32));
            row(ui, "Minimum temperature (ever measured)", (!drive.stats.days.is_empty()).then_some(drive.stats.lifetime_min as f32));
            let Some(h) = &nvme else { return };
            if !h.sensors.is_empty() {
                let sensors: Vec<String> = h.sensors.iter().enumerate().map(|(i, k)| format!("sensor {}: {} °C", i + 1, *k as i32 - 273)).collect();
                ui.label(RichText::new(format!("Extra sensors — {}", sensors.join(" · "))).size(12.0).color(MUTED));
            }
            if warning_k > 273 {
                ui.label(
                    RichText::new(format!(
                        "The drive's own limits: warning at {} °C, critical at {} °C. Time spent above them: {} min warning, {} min critical.",
                        warning_k as i32 - 273,
                        critical_k as i32 - 273,
                        h.warning_temp_minutes,
                        h.critical_temp_minutes
                    ))
                    .size(12.0)
                    .color(MUTED),
                );
            }
        });
        ui.add_space(10.0);
        let advice = match health::temperature_band(current, warning_k) {
            0 => "The temperature is fine.",
            1 => "The drive is warm. If it keeps getting hotter, improve airflow or add a heatsink.",
            _ => "The drive is too hot and may slow itself down. Improve cooling as soon as possible.",
        };
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(advice).size(13.5).color(TEXT));
        });
        ui.add_space(10.0);
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                for (index, name) in ["Current (°C)", "Daily average", "Daily maximum", "Daily minimum"].iter().enumerate() {
                    if tab_pill(ui, name, self.temp_tab == index, true) {
                        self.temp_tab = index;
                    }
                }
            });
            ui.add_space(6.0);
            let size = Vec2::new(ui.available_width(), 300.0);
            if self.temp_tab == 0 {
                let points: Vec<(f32, f32)> = drive.temps.iter().map(|(t, c)| (*t, *c as f32)).collect();
                let span = drive.temps.last().map(|l| l.0 - drive.temps[0].0).unwrap_or(0.0);
                let left = format!("{} min ago", (span / 60.0).ceil() as i32);
                line_chart(ui, size, &points, None, "°", (&left, "now"), ACCENT);
            } else {
                let days: Vec<(&String, &(i64, u32, i32, i32))> = drive.stats.days.iter().collect();
                let points: Vec<(f32, f32)> = days
                    .iter()
                    .enumerate()
                    .map(|(i, (_, d))| {
                        let value = match self.temp_tab {
                            1 => d.0 as f32 / d.1.max(1) as f32,
                            2 => d.2 as f32,
                            _ => d.3 as f32,
                        };
                        (i as f32, value)
                    })
                    .collect();
                let first = days.first().map(|d| d.0.as_str()).unwrap_or("");
                let last = days.last().map(|d| d.0.as_str()).unwrap_or("");
                line_chart(ui, size, &points, None, "°", (first, last), ORANGE);
            }
            ui.label(RichText::new("Readings every 5 seconds while this page has been open; daily values are kept between sessions.").size(11.0).color(MUTED));
        });
    }

    // ---------- S.M.A.R.T. ----------

    fn smart(&mut self, ui: &mut Ui, drive: &DriveState) {
        let rows = match (&drive.health, &drive.ata) {
            (Some(h), _) => smart_rows(h, drive),
            (None, Some(a)) => ata_rows(a),
            _ => {
                self.no_smart(ui, drive);
                return;
            }
        };
        if let Some(a) = &drive.ata {
            ui.label(RichText::new(format!("ATA S.M.A.R.T. read over {}. Value is the drive's normalized score (higher is better); raw is the counter behind it.", a.via)).size(12.0).color(MUTED));
            ui.add_space(6.0);
        }
        if self.smart_row >= rows.len() {
            self.smart_row = 0;
        }
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let width = ui.available_width();
            let columns = [width * 0.46, width * 0.18, width * 0.16, width * 0.20];
            let header = ["Attribute", "Value", "Threshold", "Status"];
            let (head, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
            let mut x = head.left() + 8.0;
            for (title, w) in header.iter().zip(columns) {
                ui.painter().text(Pos2::new(x, head.center().y), Align2::LEFT_CENTER, title.to_uppercase(), FontId::proportional(10.5), MUTED);
                x += w;
            }
            for (index, row) in rows.iter().enumerate() {
                let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
                let painter = ui.painter();
                if index == self.smart_row {
                    painter.rect_filled(rect, 8.0, SELECT);
                } else if response.hovered() {
                    painter.rect_filled(rect, 8.0, theme::ROW_HOVER);
                }
                let mut x = rect.left() + 8.0;
                let status_color = match row.status {
                    0 => GREEN,
                    1 => ORANGE,
                    _ => RED,
                };
                let cells = [row.name.clone(), row.value.clone(), row.threshold.clone(), ["OK", "Watch", "Problem"][row.status as usize].to_string()];
                for (i, (text, w)) in cells.iter().zip(columns).enumerate() {
                    let clip = Rect::from_min_max(Pos2::new(x, rect.top()), Pos2::new(x + w - 6.0, rect.bottom()));
                    let (font, color) = match i {
                        0 => (FontId::proportional(13.0), TEXT),
                        1 => (bold(13.0), TEXT),
                        3 => (bold(12.0), status_color),
                        _ => (FontId::proportional(12.5), MUTED),
                    };
                    if i == 3 {
                        painter.circle_filled(Pos2::new(x + 4.0, rect.center().y), 4.0, status_color);
                        painter.with_clip_rect(clip).text(Pos2::new(x + 14.0, rect.center().y), Align2::LEFT_CENTER, text, font, color);
                    } else {
                        painter.with_clip_rect(clip).text(Pos2::new(x, rect.center().y), Align2::LEFT_CENTER, text, font, color);
                    }
                    x += w;
                }
                if response.clicked() {
                    self.smart_row = index;
                }
            }
        });
        ui.add_space(10.0);
        if let Some(row) = rows.get(self.smart_row) {
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(&row.name).font(bold(15.0)).color(TEXT));
                ui.label(RichText::new(row.about).size(13.0).color(MUTED));
                ui.label(RichText::new(format!("Raw value: {}", row.raw)).size(12.0).color(MUTED));
            });
        }
    }

    // ---------- Tests ----------

    fn tests(&mut self, ui: &mut Ui, drive: &DriveState) {
        let admin = self.is_admin();
        if !admin {
            self.admin_card(ui, "The surface test and random seek test read the drive directly, and self-tests are started with a drive command. Windows only allows that for programs running as administrator.");
            ui.add_space(10.0);
        }
        if let Some(message) = self.test_message.clone() {
            card_frame().fill(theme::tint(RED, 18)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(message).size(13.0).color(TEXT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if action_pill(ui, "OK", false, true) {
                            self.test_message = None;
                        }
                    });
                });
            });
            ui.add_space(10.0);
        }
        self.surface_card(ui, drive, admin);
        ui.add_space(10.0);
        self.seek_card(ui, drive, admin);
        ui.add_space(10.0);
        self.self_test_card(ui, drive, admin);
    }

    fn surface_card(&mut self, ui: &mut Ui, drive: &DriveState, admin: bool) {
        let ctx = ui.ctx().clone();
        let state = self.surface.as_ref().and_then(|r| r.snapshot());
        let running = state.as_ref().map(|s| !s.finished).unwrap_or(false);
        let mine = state.as_ref().filter(|s| s.drive == drive.info.index);
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Surface test (read-only)").font(bold(15.0)).color(TEXT));
                    ui.label(RichText::new("Reads the drive block by block and marks blocks that are slow or can't be read. Nothing is written.").size(12.5).color(MUTED));
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                for (mode, label) in [(SurfaceMode::Quick, "Quick (samples every block)"), (SurfaceMode::Full, "Full (reads everything)")] {
                    if tab_pill(ui, label, self.surface_mode == mode, true) && !running {
                        self.surface_mode = mode;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if running {
                        if action_pill(ui, "⏹ Stop", false, false) {
                            if let Some(r) = &self.surface {
                                r.stop();
                            }
                        }
                    } else if ui.add_enabled_ui(admin, |ui| action_pill(ui, "▶ Start", true, false)).inner {
                        let repaint = ctx.clone();
                        self.surface = Some(surface::start_surface(drive.info.index, drive.info.size, self.surface_mode, move || repaint.request_repaint()));
                    }
                });
            });
            if let Some(s) = state.as_ref().filter(|s| s.drive != drive.info.index && !s.finished) {
                ui.label(RichText::new(format!("A surface test is running on Disk {}.", s.drive)).size(12.5).color(MUTED));
            }
            ui.add_space(8.0);
            // The block grid: 50 × 20.
            let cols = 50usize;
            let rows = surface::CELLS / cols;
            let width = ui.available_width();
            let cell = (width / cols as f32).min(18.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(cell * cols as f32, cell * rows as f32), Sense::hover());
            for i in 0..surface::CELLS {
                let r = Rect::from_min_size(rect.min + Vec2::new((i % cols) as f32 * cell, (i / cols) as f32 * cell), Vec2::splat(cell - 2.0));
                let color = match mine.map(|s| s.cells[i]).unwrap_or(Cell::Waiting) {
                    Cell::Waiting => FILL,
                    Cell::Good => GREEN,
                    Cell::Slow => ORANGE,
                    Cell::Error => RED,
                };
                ui.painter().rect_filled(r, 2.0, color);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                for (color, label) in [(GREEN, "Readable"), (ORANGE, "Slow (under ⅕ of the typical speed)"), (RED, "Read error"), (FILL, "Not tested yet")] {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter().rect_filled(dot, 2.0, color);
                    ui.label(RichText::new(label).size(11.5).color(MUTED));
                    ui.add_space(8.0);
                }
            });
            if let Some(s) = mine {
                let done = s.cells.iter().filter(|c| **c != Cell::Waiting).count();
                ui.add(egui::ProgressBar::new(done as f32 / surface::CELLS as f32).show_percentage());
                let speeds: Vec<f32> = s.speeds.iter().copied().filter(|v| *v > 0.0).collect();
                let avg = if speeds.is_empty() { 0.0 } else { speeds.iter().sum::<f32>() / speeds.len() as f32 };
                let min = speeds.iter().copied().fold(f32::INFINITY, f32::min);
                let slow = s.cells.iter().filter(|c| **c == Cell::Slow).count();
                fact_grid(
                    ui,
                    "surface_facts",
                    &[
                        (
                            "Data read".into(),
                            match s.mode {
                                SurfaceMode::Full => format!("{} of {} in {:.0} s", size_text(s.bytes_read), size_text(s.bytes_total), s.seconds),
                                SurfaceMode::Quick => format!("{} sampled across {} in {:.0} s", size_text(s.bytes_read), size_text(s.bytes_total), s.seconds),
                            },
                        ),
                        ("Average speed".into(), format!("{avg:.0} MB/s")),
                        ("Slowest block".into(), if min.is_finite() { format!("{min:.0} MB/s") } else { "—".into() }),
                        ("Slow blocks".into(), slow.to_string()),
                        ("Read errors".into(), s.errors.len().to_string()),
                    ],
                );
                if s.finished {
                    let verdict = match (&s.failure, s.errors.len()) {
                        (Some(f), _) => f.clone(),
                        (None, 0) => "Finished: every tested block could be read.".into(),
                        (None, n) => format!("Finished: {n} places could not be read. Back up this drive."),
                    };
                    ui.label(RichText::new(verdict).font(bold(13.0)).color(TEXT));
                }
            }
        });
    }

    fn seek_card(&mut self, ui: &mut Ui, drive: &DriveState, admin: bool) {
        let ctx = ui.ctx().clone();
        let state = self.seek.as_ref().and_then(|r| r.snapshot());
        let running = state.as_ref().map(|s| !s.finished).unwrap_or(false);
        let mine = state.as_ref().filter(|s| s.drive == drive.info.index);
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Random seek test").font(bold(15.0)).color(TEXT));
                    ui.label(RichText::new("10 seconds of small reads at random places, to measure how quickly the drive responds. Read-only.").size(12.5).color(MUTED));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if running {
                        if action_pill(ui, "⏹ Stop", false, false) {
                            if let Some(r) = &self.seek {
                                r.stop();
                            }
                        }
                    } else if ui.add_enabled_ui(admin, |ui| action_pill(ui, "▶ Start", true, false)).inner {
                        let repaint = ctx.clone();
                        self.seek = Some(surface::start_seek(drive.info.index, drive.info.size, 10.0, move || repaint.request_repaint()));
                    }
                });
            });
            let Some(s) = mine else { return };
            ui.add_space(6.0);
            ui.add(egui::ProgressBar::new((s.seconds / 10.0).min(1.0)).show_percentage());
            let latency = s.latency_ms();
            fact_grid(
                ui,
                "seek_facts",
                &[
                    ("Reads".into(), format!("{} ({} errors)", grouped(s.reads), s.errors)),
                    ("Reads per second (IOPS)".into(), format!("{:.0}", s.iops())),
                    ("Average response".into(), latency.map(|l| format!("{:.2} ms", l.0)).unwrap_or_else(|| "—".into())),
                    ("Fastest / slowest".into(), latency.map(|l| format!("{:.2} ms / {:.2} ms", l.1, l.2)).unwrap_or_else(|| "—".into())),
                    ("95 % of reads within".into(), latency.map(|l| format!("{:.2} ms", l.3)).unwrap_or_else(|| "—".into())),
                ],
            );
            if let Some(f) = &s.failure {
                ui.label(RichText::new(f).size(12.5).color(RED));
            }
            // Response-time histogram.
            let buckets = [(0.1, "< 0.1 ms"), (0.5, "< 0.5 ms"), (1.0, "< 1 ms"), (5.0, "< 5 ms"), (20.0, "< 20 ms"), (f64::INFINITY, "≥ 20 ms")];
            let mut counts = [0usize; 6];
            for &us in &s.latencies_us {
                let ms = us as f64 / 1000.0;
                let slot = buckets.iter().position(|(limit, _)| ms < *limit).unwrap_or(5);
                counts[slot] += 1;
            }
            let total = counts.iter().sum::<usize>().max(1);
            ui.add_space(4.0);
            for (i, (_, label)) in buckets.iter().enumerate() {
                ui.horizontal(|ui| {
                    fixed_label(ui, 80.0, RichText::new(*label).size(12.0).color(MUTED));
                    let (bar, _) = ui.allocate_exact_size(Vec2::new((ui.available_width() - 70.0).max(60.0), 12.0), Sense::hover());
                    ui.painter().rect_filled(bar, 4.0, FILL);
                    ui.painter().rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * counts[i] as f32 / total as f32, bar.height())), 4.0, ACCENT);
                    ui.label(RichText::new(format!("{:.0} %", counts[i] as f32 * 100.0 / total as f32)).size(12.0).color(TEXT));
                });
            }
        });
    }

    fn self_test_card(&mut self, ui: &mut Ui, drive: &DriveState, admin: bool) {
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut start: Option<bool> = None;
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Drive self-test").font(bold(15.0)).color(TEXT));
                    ui.label(RichText::new("The drive checks itself: short takes about 2 minutes, extended can take much longer. You can keep using the computer.").size(12.5).color(MUTED));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let possible = admin && (drive.health.is_some() || drive.ata.is_some());
                    if ui.add_enabled_ui(possible, |ui| action_pill(ui, "Extended", false, false)).inner {
                        start = Some(true);
                    }
                    if ui.add_enabled_ui(possible, |ui| action_pill(ui, "▶ Short", true, false)).inner {
                        start = Some(false);
                    }
                });
            });
            if let Some(extended) = start {
                let result = if drive.health.is_some() {
                    health::nvme_start_self_test(drive.info.index, extended)
                } else if let Some(a) = &drive.ata {
                    crate::ata::start_self_test(drive.info.index, a.via, extended)
                } else {
                    Err("This drive doesn't support self-tests.".into())
                };
                match result {
                    Ok(()) => crate::events::record(crate::events::Level::Info, &drive.info.title(), if extended { "Extended self-test started." } else { "Short self-test started." }),
                    Err(e) => self.test_message = Some(e),
                }
                if let Some(m) = &self.monitor {
                    m.refresh.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            ui.add_space(6.0);
            if let Some(log) = &drive.self_test {
                if log.running != 0 {
                    let kind = if log.running == 2 { "Extended" } else { "Short" };
                    ui.label(RichText::new(format!("{kind} self-test running: {} %", log.percent)).font(bold(13.0)).color(TEXT));
                    ui.add(egui::ProgressBar::new(log.percent as f32 / 100.0).show_percentage());
                }
                if log.results.is_empty() {
                    ui.label(RichText::new("No self-test has been run on this drive yet.").size(12.5).color(MUTED));
                } else {
                    section(ui, "Self-test history (newest first)");
                    let rows: Vec<(String, String)> = log
                        .results
                        .iter()
                        .take(10)
                        .map(|(kind, code, hours)| {
                            let name = match kind {
                                1 => "Short",
                                2 => "Extended",
                                _ => "Other",
                            };
                            (format!("{name} at {} power-on hours", grouped(*hours)), health::self_test_result_text(*code).to_string())
                        })
                        .collect();
                    fact_grid(ui, "self_test_log", &rows);
                }
            } else if let Some(a) = &drive.ata {
                let (finished, percent, text) = crate::ata::self_test_text(a.self_test_status);
                if !finished {
                    ui.add(egui::ProgressBar::new(percent as f32 / 100.0).show_percentage());
                }
                ui.label(RichText::new(text).size(13.0).color(TEXT));
            } else {
                ui.label(RichText::new("Self-test results appear here for NVMe drives, and for SATA/USB drives when running as administrator.").size(12.5).color(MUTED));
            }
        });
    }

    // ---------- Log & alerts ----------

    fn log(&mut self, ui: &mut Ui) {
        let settings = crate::events::settings();
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 180.0).max(200.0));
                    ui.label(RichText::new("Background monitoring").font(bold(15.0)).color(TEXT));
                    let interval = if settings.check_seconds >= 60 { format!("{} min", settings.check_seconds / 60) } else { format!("{} s", settings.check_seconds) };
                    let popups = if settings.notify && settings.tray_icon { "on" } else { "off" };
                    ui.label(
                        RichText::new(format!(
                            "Drives are checked every {interval} while the program runs, also when hidden in the notification area. Pop-ups are {popups}. Health drops, new bad sectors, critical warnings and temperatures are logged below."
                        ))
                        .size(12.5)
                        .color(MUTED),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_pill(ui, "⚙ Settings", true, false) {
                        self.open_settings = true;
                    }
                });
            });
        });
        ui.add_space(10.0);
        let events = crate::events::events();
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Event log ({})", events.len())).font(bold(15.0)).color(TEXT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_pill(ui, "Clear", false, true) {
                        crate::events::clear();
                    }
                    if action_pill(ui, "Test pop-up", false, true) {
                        crate::tray::notify("Partition Studio", "Pop-up alerts are working.", false);
                    }
                });
            });
            ui.add_space(4.0);
            if events.is_empty() {
                ui.label(RichText::new("Nothing logged yet.").size(12.5).color(MUTED));
            }
            let width = ui.available_width();
            for event in events.iter().rev().take(300) {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::hover());
                let painter = ui.painter();
                painter.hline(rect.x_range(), rect.bottom(), Stroke::new(0.5, LINE));
                let color = match event.level {
                    crate::events::Level::Info => ACCENT,
                    crate::events::Level::Warning => ORANGE,
                    crate::events::Level::Critical => RED,
                };
                let y = rect.center().y;
                painter.circle_filled(Pos2::new(rect.left() + 6.0, y), 4.0, color);
                painter.text(Pos2::new(rect.left() + 18.0, y), Align2::LEFT_CENTER, &event.stamp, FontId::proportional(12.0), MUTED);
                let drive_rect = Rect::from_min_max(Pos2::new(rect.left() + 150.0, rect.top()), Pos2::new(rect.left() + 330.0, rect.bottom()));
                painter.with_clip_rect(drive_rect).text(Pos2::new(drive_rect.left(), y), Align2::LEFT_CENTER, &event.drive, bold(12.0), TEXT);
                let text_rect = Rect::from_min_max(Pos2::new(rect.left() + 340.0, rect.top()), rect.max);
                painter.with_clip_rect(text_rect).text(Pos2::new(text_rect.left(), y), Align2::LEFT_CENTER, &event.text, FontId::proportional(12.5), TEXT);
            }
        });
    }

    // ---------- Information ----------

    fn information(&self, ui: &mut Ui, drive: &DriveState, disks: &[Disk]) {
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, "Hard disk summary");
            let info = &drive.info;
            let serial = drive.identify.as_ref().map(|i| i.serial.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| info.serial.clone());
            let firmware = drive.identify.as_ref().map(|i| i.firmware.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| info.revision.clone());
            fact_grid(
                ui,
                "info_summary",
                &[
                    ("Hard disk number".into(), info.index.to_string()),
                    ("Interface".into(), info.bus.clone()),
                    ("Model".into(), drive.identify.as_ref().map(|i| i.model.clone()).filter(|m| !m.is_empty()).unwrap_or_else(|| info.title())),
                    ("Firmware revision".into(), firmware),
                    ("Serial number".into(), serial),
                    ("Total size".into(), format!("{} ({} MB)", size_text(info.size), grouped(info.size / MIB))),
                    ("Device type".into(), if info.removable { "Removable".into() } else { "Fixed disk".into() }),
                ],
            );

            section(ui, "Logical drives");
            let letters: Vec<(String, String)> = disks
                .iter()
                .filter(|d| d.number == info.index as usize + 1 && d.size.abs_diff(info.size) < 16 * MIB)
                .flat_map(|d| d.partitions.iter())
                .filter_map(|p| p.letter.map(|l| ("Logical drive".to_string(), format!("{l}: [{}] {} · {}", if p.label.is_empty() { "no label" } else { &p.label }, p.fs.name(), size_text(p.size)))))
                .collect();
            if letters.is_empty() {
                ui.label(RichText::new("No drive letters found on this disk").size(13.0).color(MUTED));
            } else {
                fact_grid(ui, "info_letters", &letters);
            }

            if let Some(id) = &drive.identify {
                section(ui, "NVMe properties");
                fact_grid(
                    ui,
                    "info_nvme",
                    &[
                        ("NVMe standard version".into(), format!("{}.{}", id.version.0, id.version.1)),
                        ("PCI vendor ID (VID)".into(), format!("{:#06X}", id.vendor_id).replace("0X", "0x")),
                        ("PCI subsystem vendor ID (SSVID)".into(), format!("{:#06X}", id.subsystem_vendor_id).replace("0X", "0x")),
                        ("IEEE OUI identifier".into(), format!("{:02X}-{:02X}-{:02X}", id.ieee_oui[0], id.ieee_oui[1], id.ieee_oui[2])),
                        ("Recommended arbitration burst".into(), id.arbitration_burst.to_string()),
                        ("Multi-interface capabilities".into(), id.multi_interface.to_string()),
                        ("Maximum data transfer size".into(), if id.max_transfer == 0 { "No limit".into() } else { format!("{} (2^{} pages)", 1u64 << id.max_transfer, id.max_transfer) }),
                        ("Abort command limit".into(), id.abort_limit.to_string()),
                        ("Asynchronous event request limit".into(), id.async_event_limit.to_string()),
                        ("Firmware slots".into(), id.firmware_slots.to_string()),
                        ("Maximum error log page entries".into(), id.error_log_entries.to_string()),
                        ("Number of power states".into(), id.power_states.to_string()),
                        ("Submission queue entry size".into(), format!("Max: {}, Min: {}", id.sq_entry.1, id.sq_entry.0)),
                        ("Completion queue entry size".into(), format!("Max: {}, Min: {}", id.cq_entry.1, id.cq_entry.0)),
                        ("Number of namespaces".into(), id.namespaces.to_string()),
                        ("Maximum power (mW)".into(), grouped(id.max_power_mw as u64)),
                        ("Warning temperature".into(), if id.warning_temp_k > 273 { format!("{} °C", id.warning_temp_k as i32 - 273) } else { "Not reported".into() }),
                        ("Critical temperature".into(), if id.critical_temp_k > 273 { format!("{} °C", id.critical_temp_k as i32 - 273) } else { "Not reported".into() }),
                    ],
                );
            }
        });
    }

    // ---------- Performance ----------

    fn performance(&self, ui: &mut Ui, drive: &DriveState) {
        let last = drive.samples.last();
        let count = drive.samples.len().max(1) as f64;
        let avg_transfer = (drive.samples.iter().map(|s| s.read_bps + s.write_bps).sum::<f64>() / count).max(0.0);
        let avg_activity = (drive.samples.iter().map(|s| s.activity as f64).sum::<f64>() / count).max(0.0);
        let measured = !drive.samples.is_empty();
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            section(ui, "Transfer rate information");
            let mut rows: Vec<(String, String)> = Vec::new();
            if let Some(io) = drive.io {
                rows.push(("Data read since Windows started".into(), size_text(io.bytes_read.max(0) as u64)));
                rows.push(("Data written since Windows started".into(), size_text(io.bytes_written.max(0) as u64)));
                rows.push(("Read / write operations".into(), format!("{} / {}", grouped(io.reads as u64), grouped(io.writes as u64))));
            }
            if let Some(h) = &drive.health {
                rows.push(("Total data read (lifetime)".into(), size_text(h.data_units_read * health::DATA_UNIT_BYTES)));
                rows.push(("Total data written (lifetime)".into(), size_text(h.data_units_written * health::DATA_UNIT_BYTES)));
                if h.power_on_hours >= 24 {
                    let days = h.power_on_hours as f64 / 24.0;
                    rows.push(("Average writes per day".into(), size_text(((h.data_units_written * health::DATA_UNIT_BYTES) as f64 / days) as u64)));
                }
            }
            rows.push(("Current read rate".into(), last.map(|s| rate_text(s.read_bps)).unwrap_or_else(|| "—".into())));
            rows.push(("Current write rate".into(), last.map(|s| rate_text(s.write_bps)).unwrap_or_else(|| "—".into())));
            rows.push(("Current transfer rate".into(), last.map(|s| rate_text(s.read_bps + s.write_bps)).unwrap_or_else(|| "—".into())));
            rows.push(("Average transfer rate".into(), if measured { rate_text(avg_transfer) } else { "—".into() }));
            rows.push(("Maximum transfer rate".into(), if measured { rate_text(drive.max_transfer_bps) } else { "—".into() }));
            rows.push(("Current disk activity".into(), last.map(|s| format!("{:.0} %", s.activity)).unwrap_or_else(|| "—".into())));
            rows.push(("Average disk activity".into(), if measured { format!("{avg_activity:.1} %") } else { "—".into() }));
            fact_grid(ui, "perf_facts", &rows);
            ui.add_space(4.0);
            ui.label(RichText::new("Measured every second while the program runs; averages cover this session.").size(11.0).color(MUTED));
        });
        ui.add_space(10.0);
        let span = drive.samples.last().map(|l| l.at - drive.samples[0].at).unwrap_or(0.0);
        let left = format!("{} s ago", span.round() as i32);
        let activity: Vec<(f32, f32)> = drive.samples.iter().map(|s| (s.at, s.activity)).collect();
        let transfer: Vec<(f32, f32)> = drive.samples.iter().map(|s| (s.at, ((s.read_bps + s.write_bps) / 1024.0 / 1024.0) as f32)).collect();
        let top = transfer.iter().map(|p| p.1).fold(5.0f32, f32::max).ceil();
        let chart_card = |ui: &mut Ui, title: &str, points: &[(f32, f32)], range: (f32, f32), unit: &str, color: Color32| {
            card_frame().show(ui, |ui| {
                // Card padding is 14 px on each side.
                let width = (ui.available_width()).max(160.0);
                ui.set_width(width);
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).font(bold(14.0)).color(TEXT));
                    ui.add_space(4.0);
                    line_chart(ui, Vec2::new(width, 220.0), points, Some(range), unit, (&left, "now"), color);
                });
            });
        };
        // Side by side when there is room, one under the other when the window is narrow.
        if ui.available_width() >= 640.0 {
            ui.columns(2, |columns| {
                chart_card(&mut columns[0], "Disk activity %", &activity, (0.0, 100.0), "%", ACCENT);
                chart_card(&mut columns[1], "Transfer rate (MB/s)", &transfer, (0.0, top), "", GREEN);
            });
        } else {
            chart_card(ui, "Disk activity %", &activity, (0.0, 100.0), "%", ACCENT);
            ui.add_space(10.0);
            chart_card(ui, "Transfer rate (MB/s)", &transfer, (0.0, top), "", GREEN);
        }
    }
}

struct SmartRow {
    name: String,
    value: String,
    threshold: String,
    raw: String,
    /// 0 OK, 1 watch, 2 problem
    status: u8,
    about: &'static str,
}

fn ata_rows(smart: &crate::ata::AtaSmart) -> Vec<SmartRow> {
    smart
        .attributes
        .iter()
        .map(|a| {
            let worrying = matches!(a.id, 5 | 187 | 197 | 198) && a.count() > 0;
            SmartRow {
                name: format!("{:02X}  {}", a.id, a.name),
                value: format!("{} (worst {}) · raw {}", a.current, a.worst, grouped(a.count())),
                threshold: if a.threshold > 0 { a.threshold.to_string() } else { "—".into() },
                raw: format!("{} (0x{:012X}), flags 0x{:04X}", a.raw, a.raw, a.flags),
                status: if a.failing() { 2 } else if worrying { 1 } else { 0 },
                about: crate::ata::attribute_about(a.id),
            }
        })
        .collect()
}

fn smart_rows(h: &NvmeHealth, drive: &DriveState) -> Vec<SmartRow> {
    let warning_k = drive.identify.as_ref().map(|i| i.warning_temp_k).unwrap_or(0);
    let critical_k = drive.identify.as_ref().map(|i| i.critical_temp_k).unwrap_or(0);
    let units = |n: u64| format!("{} ({})", grouped(n), size_text(n * health::DATA_UNIT_BYTES));
    let mut rows = vec![
        SmartRow {
            name: "Critical Warning".into(),
            value: h.critical_warning.to_string(),
            threshold: "0".into(),
            raw: format!("{:#04x}", h.critical_warning),
            status: if h.critical_warning == 0 { 0 } else { 2 },
            about: "Bits set here mean the drive itself reports a problem: low spare, temperature, degraded reliability, read-only mode or a failed backup capacitor.",
        },
        SmartRow {
            name: "Composite Temperature".into(),
            value: format!("{} K ({} °C)", h.temperature_k, h.celsius()),
            threshold: if warning_k > 0 { format!("{} K", warning_k) } else { "—".into() },
            raw: h.temperature_k.to_string(),
            status: health::temperature_band(h.celsius(), warning_k).min(2),
            about: "The drive's overall temperature, reported in kelvin. The threshold is the drive's own warning temperature.",
        },
        SmartRow {
            name: "Available Spare (percent)".into(),
            value: format!("{} %", h.available_spare),
            threshold: format!("{} %", h.spare_threshold),
            raw: h.available_spare.to_string(),
            status: if h.available_spare <= h.spare_threshold { 2 } else if h.available_spare < 50 { 1 } else { 0 },
            about: "Reserve flash blocks still free to replace worn-out ones. Below the threshold the drive is near the end of its life.",
        },
        SmartRow {
            name: "Available Spare Threshold".into(),
            value: format!("{} %", h.spare_threshold),
            threshold: "—".into(),
            raw: h.spare_threshold.to_string(),
            status: 0,
            about: "The spare level at which the drive raises its own warning.",
        },
        SmartRow {
            name: "Percentage Used".into(),
            value: format!("{} %", h.percentage_used),
            threshold: "100 %".into(),
            raw: h.percentage_used.to_string(),
            status: if h.percentage_used >= 100 { 2 } else if h.percentage_used >= 80 { 1 } else { 0 },
            about: "How much of the drive's rated write endurance has been used. It can go past 100 %.",
        },
        SmartRow {
            name: "Data Units Read".into(),
            value: units(h.data_units_read),
            threshold: "—".into(),
            raw: h.data_units_read.to_string(),
            status: 0,
            about: "Amount read from the drive, counted in units of 512,000 bytes.",
        },
        SmartRow {
            name: "Data Units Written".into(),
            value: units(h.data_units_written),
            threshold: "—".into(),
            raw: h.data_units_written.to_string(),
            status: 0,
            about: "Amount written to the drive, counted in units of 512,000 bytes.",
        },
        SmartRow {
            name: "Host Read Commands".into(),
            value: grouped(h.host_reads),
            threshold: "—".into(),
            raw: h.host_reads.to_string(),
            status: 0,
            about: "Read commands the computer has sent to the drive.",
        },
        SmartRow {
            name: "Host Write Commands".into(),
            value: grouped(h.host_writes),
            threshold: "—".into(),
            raw: h.host_writes.to_string(),
            status: 0,
            about: "Write commands the computer has sent to the drive.",
        },
        SmartRow {
            name: "Controller Busy Time (minutes)".into(),
            value: grouped(h.busy_minutes),
            threshold: "—".into(),
            raw: h.busy_minutes.to_string(),
            status: 0,
            about: "Time the drive's controller was busy with commands.",
        },
        SmartRow {
            name: "Power Cycles".into(),
            value: grouped(h.power_cycles),
            threshold: "—".into(),
            raw: h.power_cycles.to_string(),
            status: 0,
            about: "How many times the drive has been switched on.",
        },
        SmartRow {
            name: "Power On Hours".into(),
            value: grouped(h.power_on_hours),
            threshold: "—".into(),
            raw: h.power_on_hours.to_string(),
            status: 0,
            about: "Total hours the drive has been powered on.",
        },
        SmartRow {
            name: "Unsafe Shutdowns".into(),
            value: grouped(h.unsafe_shutdowns),
            threshold: "—".into(),
            raw: h.unsafe_shutdowns.to_string(),
            status: if h.unsafe_shutdowns > 50 { 1 } else { 0 },
            about: "Times power was lost without the drive being told first (power cuts, forced shutdowns).",
        },
        SmartRow {
            name: "Media and Data Integrity Errors".into(),
            value: grouped(h.media_errors),
            threshold: "0".into(),
            raw: h.media_errors.to_string(),
            status: if h.media_errors > 0 { 2 } else { 0 },
            about: "Errors the drive could not correct. Any value above zero is a sign of trouble.",
        },
        SmartRow {
            name: "Number of Error Log Entries".into(),
            value: grouped(h.error_log_entries),
            threshold: "—".into(),
            raw: h.error_log_entries.to_string(),
            status: 0,
            about: "Entries in the drive's error log over its life; many are harmless driver queries.",
        },
        SmartRow {
            name: "Warning Composite Temperature Time (minutes)".into(),
            value: grouped(h.warning_temp_minutes as u64),
            threshold: "—".into(),
            raw: h.warning_temp_minutes.to_string(),
            status: if h.warning_temp_minutes > 0 { 1 } else { 0 },
            about: "Minutes spent above the warning temperature.",
        },
        SmartRow {
            name: "Critical Composite Temperature Time (minutes)".into(),
            value: grouped(h.critical_temp_minutes as u64),
            threshold: if critical_k > 0 { format!("{} K", critical_k) } else { "—".into() },
            raw: h.critical_temp_minutes.to_string(),
            status: if h.critical_temp_minutes > 0 { 2 } else { 0 },
            about: "Minutes spent above the critical temperature, where the drive may slow down to protect itself.",
        },
    ];
    for (i, k) in h.sensors.iter().enumerate() {
        rows.push(SmartRow {
            name: format!("Temperature Sensor {}", i + 1),
            value: format!("{} K ({} °C)", k, *k as i32 - 273),
            threshold: "—".into(),
            raw: k.to_string(),
            status: 0,
            about: "An extra temperature sensor inside the drive.",
        });
    }
    rows
}
