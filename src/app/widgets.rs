use eframe::egui::{self, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};

use super::theme;
use super::{bytes, Action, DETAIL_TEXT, LABEL};
use crate::model::*;

pub(super) fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// An inner card: one surface fill on the black ground, no shadow.
pub(super) fn card_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(theme::SURFACE)
        .corner_radius(CornerRadius::same(theme::RADIUS_INNER))
        .inner_margin(egui::Margin::same(14))
}

/// Small caption above a group, in dim tracked capitals.
pub(super) fn section_caption(ui: &mut Ui, text: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(text.to_uppercase()).size(theme::CAPTION).color(theme::TEXT_FAINT));
    ui.add_space(2.0);
}

/// A small coloured rounded square with a white glyph.
pub(super) fn icon_tile(painter: &egui::Painter, center: Pos2, size: f32, color: Color32, glyph: &str) {
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    painter.rect_filled(rect, size * 0.28, color);
    painter.text(center, Align2::CENTER_CENTER, glyph, FontId::proportional(size * 0.55), theme::ON_ACCENT);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Capsule {
    /// The page's one main action: accent label on an accent tint.
    Primary,
    /// A destructive main action, drawn like Primary in red.
    Danger,
    /// Surface fill with a full-strength label.
    Neutral,
    /// Surface fill with a dim label, for secondary actions.
    Utility,
}

/// Capsules come in two heights: 28 (12 label, 12 padding) and 34 (13 label, 16 padding).
pub(super) const CAPSULE_SMALL: f32 = 28.0;
pub(super) const CAPSULE_REGULAR: f32 = 34.0;

pub(super) fn capsule(ui: &mut Ui, text: &str, kind: Capsule, enabled: bool, height: f32) -> egui::Response {
    capsule_sized(ui, text, kind, enabled, height, 0.0)
}

pub(super) fn capsule_sized(ui: &mut Ui, text: &str, kind: Capsule, enabled: bool, height: f32, min_width: f32) -> egui::Response {
    let enabled = enabled && ui.is_enabled();
    let small = height < 31.0;
    let (label_size, padding) = if small { (12.0, 12.0) } else { (13.0, 16.0) };
    let galley = ui.painter().layout_no_wrap(text.to_string(), bold(label_size), Color32::PLACEHOLDER);
    let size = Vec2::new((galley.size().x + padding * 2.0).max(min_width), height);
    let (rect, response) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let pressed = enabled && response.is_pointer_button_down_on();
    let hovered = enabled && response.hovered();
    let step = if pressed { 2 } else if hovered { 1 } else { 0 };
    let (fill, color) = match (kind, enabled) {
        (_, false) => (theme::SURFACE, theme::DISABLED),
        (Capsule::Primary, true) => (theme::tint(theme::ACCENT, [20, 28, 36][step]), theme::ACCENT),
        (Capsule::Danger, true) => (theme::tint(theme::RED, [20, 28, 36][step]), theme::RED),
        (Capsule::Neutral, true) => ([theme::SURFACE, theme::SURFACE_HOVER, theme::SURFACE_PRESSED][step], theme::TEXT),
        (Capsule::Utility, true) => ([theme::SURFACE, theme::SURFACE_HOVER, theme::SURFACE_PRESSED][step], if step > 0 { theme::TEXT } else { theme::TEXT_DIM }),
    };
    let painter = ui.painter();
    painter.rect_filled(rect, height / 2.0, fill);
    painter.galley(rect.center() - galley.size() / 2.0, galley, color);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// One option of a segmented row (tabs, ranges, views): the chosen one sits on a lighter capsule,
/// the others are dim labels that light up on hover.
pub(super) fn choice_capsule(ui: &mut Ui, text: &str, selected: bool, height: f32) -> egui::Response {
    let small = height < 31.0;
    let (label_size, padding) = if small { (12.0, 12.0) } else { (13.0, 16.0) };
    let galley = ui.painter().layout_no_wrap(text.to_string(), bold(label_size), Color32::PLACEHOLDER);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(galley.size().x + padding * 2.0, height), Sense::click());
    let fill = if selected {
        theme::SURFACE_HOVER
    } else if response.is_pointer_button_down_on() {
        theme::SURFACE_PRESSED
    } else if response.hovered() {
        theme::SURFACE
    } else {
        Color32::TRANSPARENT
    };
    let color = if selected || response.hovered() { theme::TEXT } else { theme::TEXT_DIM };
    ui.painter().rect_filled(rect, height / 2.0, fill);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A regular capsule; `filled` makes it the page's primary action.
pub(super) fn pill(ui: &mut Ui, text: &str, filled: bool, enabled: bool) -> egui::Response {
    capsule(ui, text, if filled { Capsule::Primary } else { Capsule::Neutral }, enabled, CAPSULE_REGULAR)
}

/// A group of tappable rows with coloured icon tiles and chevrons, split by space, not lines.
pub(super) fn action_group(ui: &mut Ui, title: &str, tint: Color32, actions: &[Action], chosen: &mut Option<Action>) {
    if actions.is_empty() {
        return;
    }
    section_caption(ui, title);
    card_frame().inner_margin(egui::Margin::same(4)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = ui.available_width();
        for action in actions {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
            let painter = ui.painter();
            if resp.is_pointer_button_down_on() {
                painter.rect_filled(rect, theme::RADIUS_ROW, theme::SURFACE_HOVER);
            } else if resp.hovered() {
                painter.rect_filled(rect, theme::RADIUS_ROW, theme::ROW_HOVER);
            }
            icon_tile(painter, rect.left_center() + Vec2::new(17.0, 0.0), 22.0, tint, action.icon());
            painter.text(rect.left_center() + Vec2::new(38.0, 0.0), Align2::LEFT_CENTER, action.label(), FontId::proportional(theme::BODY), LABEL);
            painter.text(rect.right_center() - Vec2::new(10.0, 0.0), Align2::RIGHT_CENTER, "›", FontId::proportional(17.0), theme::TEXT_FAINT);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *chosen = Some(*action);
            }
        }
    });
}

/// Proportional widths with a minimum per block, scaled to fit the row.
pub(super) fn block_widths(segments: &[Segment], total: f32, min: f32) -> Vec<f32> {
    if segments.is_empty() {
        return Vec::new();
    }
    let sum: f64 = segments.iter().map(|s| s.size as f64).sum::<f64>().max(1.0);
    let mut widths: Vec<f32> = segments.iter().map(|s| (s.size as f64 / sum) as f32 * total).collect();
    let needed: f32 = widths.iter().map(|w| (min - w).max(0.0)).sum();
    let spare: f32 = widths.iter().map(|w| (w - min).max(0.0)).sum();
    for w in &mut widths {
        if *w < min {
            *w = min;
        } else if spare > 0.0 {
            *w -= (*w - min) / spare * needed.min(spare);
        }
    }
    let scale = total / widths.iter().sum::<f32>();
    widths.iter().map(|w| w * scale.min(1.0)).collect()
}

/// The black edge that frames every card floating over the page (dialogs, pop-ups).
pub(super) const FLOATING_EDGE: Stroke = Stroke { width: 1.0, color: Color32::from_gray(0x2E) };

/// A dialog: the black card shape (radius 30, padding 18) over a dimmed page.
pub(super) fn modal(ctx: &egui::Context, title: &str, width: f32, add: impl FnOnce(&mut Ui)) {
    let frame = egui::Frame::NONE
        .fill(theme::ISLAND)
        .stroke(FLOATING_EDGE)
        .corner_radius(CornerRadius::same(theme::RADIUS_CARD))
        .inner_margin(egui::Margin::same(22));
    egui::Modal::new(egui::Id::new(("dialog", title)))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(150))
        .show(ctx, |ui| {
            ui.set_width(width - 44.0);
            ui.label(RichText::new(title).font(bold(theme::VALUE)).color(LABEL));
            ui.add_space(12.0);
            add(ui);
        });
}

/// Capsules sharing the row; the first label is the main action and sits on the right.
pub(super) fn right_buttons(ui: &mut Ui, labels: &[&str]) -> Option<usize> {
    right_buttons_gated(ui, labels, true)
}

/// Like `right_buttons`, with the main action greyed out until `main_enabled`.
pub(super) fn right_buttons_gated(ui: &mut Ui, labels: &[&str], main_enabled: bool) -> Option<usize> {
    let mut chosen = None;
    ui.add_space(16.0);
    let gap = 8.0;
    let width = ((ui.available_width() - gap * (labels.len() as f32 - 1.0)) / labels.len() as f32).max(80.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for index in (0..labels.len()).rev() {
            let kind = if index == 0 { Capsule::Primary } else { Capsule::Neutral };
            let enabled = index != 0 || main_enabled;
            if capsule_sized(ui, labels[index], kind, enabled, CAPSULE_REGULAR, width).clicked() {
                chosen = Some(index);
            }
        }
    });
    chosen
}

pub(super) fn show_error(ui: &mut Ui, error: &str) {
    if !error.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(error).color(theme::RED));
    }
}

pub(super) fn settle(keep: &mut bool, error: &mut String, result: Option<Result<(), String>>) {
    match result {
        Some(Ok(())) => *keep = false,
        Some(Err(e)) => *error = e,
        None => {}
    }
}

pub(super) fn letter_combo(ui: &mut Ui, id: &str, letter: &mut Option<char>, options: &[char], enabled: bool) {
    ui.add_enabled_ui(enabled, |ui| {
        let text = letter.map(|l| format!("{l}:")).unwrap_or_else(|| "None".into());
        egui::ComboBox::from_id_salt(id).selected_text(text).show_ui(ui, |ui| {
            ui.selectable_value(letter, None, "None");
            for l in options {
                ui.selectable_value(letter, Some(*l), format!("{l}:"));
            }
        });
    });
}

pub(super) fn cluster_combo(ui: &mut Ui, id: &str, cluster: &mut u32, fs: FileSystem, size: u64) {
    egui::ComboBox::from_id_salt(id).selected_text(cluster_text(*cluster)).show_ui(ui, |ui| {
        for c in fs.cluster_choices(size) {
            ui.selectable_value(cluster, c, cluster_text(c));
        }
    });
}

pub(super) fn legend_square(ui: &mut Ui, color: Color32, text: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color);
    ui.label(RichText::new(text).size(12.0).color(DETAIL_TEXT));
    ui.add_space(10.0);
}

/// A capsule showing where the partition sits inside the available space.
pub(super) fn location_bar(ui: &mut Ui, total: f64, before: f64, size: f64, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 15.0, theme::TRACK);
    if total > 0.0 {
        let x0 = rect.left() + (before / total) as f32 * rect.width();
        let w = ((size / total) as f32 * rect.width()).max(14.0);
        let part = Rect::from_min_size(Pos2::new(x0, rect.top()), Vec2::new(w.min(rect.right() - x0), rect.height()));
        painter.rect_filled(part, 15.0, color);
        painter.text(part.center(), Align2::CENTER_CENTER, size_text(bytes(size)), bold(12.0), theme::ON_ACCENT);
    }
}

/// Three linked fields that always add up to `total` (all in MB).
pub(super) fn size_fields(ui: &mut Ui, before: &mut f64, size: &mut f64, after: &mut f64, total: f64, min_size: f64) {
    let min_size = min_size.min(total);
    ui.add_space(6.0);
    egui::Grid::new("size_fields").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
        ui.label(RichText::new("Unallocated Space Before").color(DETAIL_TEXT));
        let before_drag = egui::DragValue::new(before).range(0.0..=(total - min_size).max(0.0)).suffix(" MB").speed(16.0).max_decimals(0);
        if ui.add(before_drag).changed() {
            *size = size.min(total - *before).max(min_size);
            *after = (total - *before - *size).max(0.0);
        }
        ui.end_row();
        ui.label(RichText::new("Partition Size").color(DETAIL_TEXT));
        let size_drag = egui::DragValue::new(size).range(min_size..=(total - *before).max(min_size)).suffix(" MB").speed(16.0).max_decimals(0);
        if ui.add(size_drag).changed() {
            *after = (total - *before - *size).max(0.0);
        }
        ui.end_row();
        ui.label(RichText::new("Unallocated Space After").color(DETAIL_TEXT));
        let after_drag = egui::DragValue::new(after).range(0.0..=(total - *before - min_size).max(0.0)).suffix(" MB").speed(16.0).max_decimals(0);
        if ui.add(after_drag).changed() {
            *size = (total - *before - *after).max(min_size);
        }
        ui.end_row();
    });
    let mut position = *before;
    let room = (total - *size).max(0.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Position").color(DETAIL_TEXT));
        if ui.add_enabled(room > 0.0, egui::Slider::new(&mut position, 0.0..=room.max(0.0)).show_value(false)).changed() {
            *before = position.round();
            *after = (total - *before - *size).max(0.0);
        }
    });
}
