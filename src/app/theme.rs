//! The one colour vocabulary every page draws in: a black ground, white content at stepped
//! opacity, and eight accents used only where colour means something (status, partition kind,
//! the main action).

use eframe::egui::Color32;

const fn white(alpha_percent: u32) -> Color32 {
    let a = (alpha_percent * 255 / 100) as u8;
    Color32::from_rgba_premultiplied(a, a, a, a)
}

pub const ISLAND: Color32 = Color32::BLACK;
pub const BORDER: Color32 = white(7);
pub const TEXT: Color32 = white(96);
pub const TEXT_DIM: Color32 = white(62);
pub const TEXT_FAINT: Color32 = white(50);
pub const DISABLED: Color32 = white(30);
pub const ROW_HOVER: Color32 = white(6);
pub const SURFACE: Color32 = white(8);
pub const SURFACE_HOVER: Color32 = white(15);
pub const SURFACE_PRESSED: Color32 = white(22);
pub const TRACK: Color32 = white(16);
pub const ON_ACCENT: Color32 = Color32::WHITE;

pub const GREEN: Color32 = Color32::from_rgb(0x30, 0xD1, 0x58);
pub const ORANGE: Color32 = Color32::from_rgb(0xFF, 0x9F, 0x0A);
pub const RED: Color32 = Color32::from_rgb(0xFF, 0x45, 0x3A);
pub const BLUE: Color32 = Color32::from_rgb(0x0A, 0x84, 0xFF);
pub const CYAN: Color32 = Color32::from_rgb(0x5A, 0xC8, 0xFA);
pub const PURPLE: Color32 = Color32::from_rgb(0xBF, 0x5A, 0xF2);
pub const YELLOW: Color32 = Color32::from_rgb(0xFF, 0xD6, 0x0A);
pub const PINK: Color32 = Color32::from_rgb(0xFF, 0x37, 0x5F);

/// Primary actions and switches.
pub const ACCENT: Color32 = BLUE;

/// An accent laid over the black ground at `percent` opacity (selection fills, primary capsules,
/// tinted notices), kept opaque so it stacks predictably.
pub const fn tint(color: Color32, percent: u32) -> Color32 {
    let [r, g, b, _] = color.to_array();
    Color32::from_rgb((r as u32 * percent / 100) as u8, (g as u32 * percent / 100) as u8, (b as u32 * percent / 100) as u8)
}

// Corner radii.
pub const RADIUS_CARD: u8 = 30;
pub const RADIUS_INNER: u8 = 14;
pub const RADIUS_CONTROL: u8 = 9;
pub const RADIUS_ROW: u8 = 8;

// Type sizes.
pub const CAPTION: f32 = 11.0;
pub const FOOTNOTE: f32 = 12.0;
pub const BODY: f32 = 13.0;
pub const HEADLINE: f32 = 15.0;
pub const VALUE: f32 = 18.0;
pub const DISPLAY: f32 = 30.0;
