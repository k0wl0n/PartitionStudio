//! The About page: what the program is, the three tools it combines, how it compares with the usual
//! single-purpose programs (by category, never by product name) and its safety promises.

use eframe::egui::{self, Align, Align2, Color32, FontId, Layout, Pos2, RichText, Sense, Stroke, Ui, Vec2};

use super::widgets::{bold, card_frame, icon_tile, pill};
use super::Page;

const BG: Color32 = super::BACKGROUND;
const LINE: Color32 = super::SEPARATOR;
const TEXT: Color32 = super::LABEL;
const MUTED: Color32 = super::DETAIL_TEXT;
const ACCENT: Color32 = super::ACCENT;
const GREEN: Color32 = super::COLOR_SIMPLE;
const ORANGE: Color32 = super::COLOR_SPANNED;
const PURPLE: Color32 = super::COLOR_STRIPED;
const RED: Color32 = super::COLOR_RAID5;
const TEAL: Color32 = super::COLOR_LOGICAL;

pub enum PageAction {
    Stay,
    Back,
    Open(Page),
}

struct Tool {
    glyph: &'static str,
    color: Color32,
    title: &'static str,
    points: &'static [&'static str],
    page: Page,
}

const TOOLS: [Tool; 3] = [
    Tool {
        glyph: "🖴",
        color: ACCENT,
        title: "Partitions",
        points: &[
            "Create, delete, format, resize, move, split, merge, copy and wipe",
            "Every change is queued and previewed first",
            "MBR/GPT, primary/logical and cluster-size rules built in",
        ],
        page: Page::Partitions,
    },
    Tool {
        glyph: "📊",
        color: PURPLE,
        title: "Disk Analyzer",
        points: &[
            "Ring chart and treemap of what fills a drive",
            "Largest files and file types at a glance",
            "Select, show in File Explorer, or move to the Recycle Bin",
        ],
        page: Page::Analyzer,
    },
    Tool {
        glyph: "❤",
        color: RED,
        title: "Disk Health",
        points: &[
            "Health, performance, temperature and S.M.A.R.T.",
            "Surface, seek and the drive's own self-tests",
            "Watches in the background with tray alerts",
        ],
        page: Page::Health,
    },
];

/// Yes, partly, or no for each kind of program.
#[derive(Clone, Copy)]
enum Mark {
    Yes,
    Some,
    No,
}

const COLUMNS: [&str; 4] = ["This app", "Partition\nmanagers", "Space\nanalyzers", "Health\nmonitors"];

const COMPARISON: [(&str, [Mark; 4]); 10] = {
    use Mark::*;
    [
        ("Create, resize, move, split, merge and format partitions", [Yes, Yes, No, No]),
        ("Preview every change before it touches a disk", [Yes, Yes, No, No]),
        ("Ring chart and treemap of what fills a drive", [Yes, Some, Yes, No]),
        ("Clean up straight from the chart, via the Recycle Bin", [Yes, No, Yes, No]),
        ("Health, temperature and S.M.A.R.T. details", [Yes, Some, No, Yes]),
        ("Surface, seek and drive self-tests", [Yes, Some, No, Yes]),
        ("Background monitoring with tray alerts", [Yes, No, No, Yes]),
        ("NVMe health without administrator rights", [Yes, No, No, Some]),
        ("No ads, upgrade prompts or sign-in", [Yes, Some, Some, Some]),
        ("One small file, nothing to install", [Yes, No, Some, Some]),
    ]
};

const REASONS: [(&str, Color32, &str, &str); 6] = [
    ("⚙", ACCENT, "Three programs in one", "Partitions, space and drive health share one window, one look and one tray icon, so you don't need three installs that each run in the background."),
    ("🛡", GREEN, "Safe by default", "Your disks are only read until you turn on Real Disk Mode. System, boot and recovery partitions are always protected, and the riskiest operations stay practice-only."),
    ("🗑", PURPLE, "Clean-up you can undo", "Files are moved to the Recycle Bin, never wiped, and Windows and system folders can't be selected."),
    ("🔔", ORANGE, "Alerts that stay quiet", "You choose which problems pop up and how often the same alert may repeat, so a warm drive doesn't flood the log."),
    ("❤", RED, "Health at a glance", "One health and performance score per drive, explained in plain words, with the raw S.M.A.R.T. values one tap away."),
    ("⏱", TEAL, "Light and private", "One program file that runs with or without installing, with no account and no network use. Settings and history stay in your own app data folder."),
];

const PROMISES: [&str; 5] = [
    "Nothing is written to a disk until you press Apply in Real Disk Mode and tick that you understand the consequences.",
    "Every queued change can be undone or discarded before it is applied.",
    "Surface tests only read; there is no test that overwrites data.",
    "Deleting from the Disk Analyzer always goes to the Recycle Bin.",
    "Nothing is sent over the internet.",
];

/// Text in a cell of exactly this size, so table columns line up whatever the text is.
fn cell_text(ui: &mut Ui, size: Vec2, align: Align2, text: &str, font: FontId, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let anchor = match align {
        Align2::LEFT_CENTER => rect.left_center(),
        _ => rect.center(),
    };
    ui.painter().text(anchor, align, text, font, color);
}

fn mark(ui: &mut Ui, size: Vec2, mark: Mark, highlight: bool) {
    let (text, color) = match mark {
        Mark::Yes => ("✔", if highlight { GREEN } else { TEXT }),
        Mark::Some => ("Some", MUTED),
        Mark::No => ("–", super::theme::DISABLED),
    };
    let font = if matches!(mark, Mark::Some) { FontId::proportional(12.0) } else { bold(15.0) };
    cell_text(ui, size, Align2::CENTER_CENTER, text, font, color);
}

fn hairline(ui: &mut Ui, width: f32) {
    let (line, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().hline(line.x_range(), line.center().y, Stroke::new(0.5, LINE));
}

fn caption(ui: &mut Ui, text: &str) {
    ui.add_space(18.0);
    ui.label(RichText::new(text.to_uppercase()).size(11.5).color(MUTED));
    ui.add_space(4.0);
}

/// The app's mark: a drive ring with a coloured used-space arc.
pub(super) fn app_mark(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, size * 0.24, ACCENT);
    let center = rect.center();
    let radius = size * 0.28;
    painter.circle_stroke(center, radius, Stroke::new(size * 0.09, Color32::from_white_alpha(90)));
    let arc: Vec<Pos2> = (0..=40)
        .map(|i| {
            let angle = -std::f32::consts::FRAC_PI_2 + i as f32 / 40.0 * std::f32::consts::TAU * 0.68;
            center + Vec2::angled(angle) * radius
        })
        .collect();
    painter.add(egui::Shape::line(arc, Stroke::new(size * 0.09, Color32::WHITE)));
    painter.circle_filled(center, size * 0.07, Color32::WHITE);
}

pub fn show(ui: &mut Ui) -> PageAction {
    let ctx = ui.ctx().clone();
    ui.painter().rect_filled(ui.max_rect(), 0.0, BG);
    let mut action = if ctx.input(|i| i.key_pressed(egui::Key::Escape)) { PageAction::Back } else { PageAction::Stay };

    let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
    // Picture previews only: PARTITION_STUDIO_HEALTH_SCROLL scrolls down by that many points.
    if let Some(offset) = std::env::var("PARTITION_STUDIO_HEALTH_SCROLL").ok().and_then(|v| v.parse::<f32>().ok()) {
        scroll = scroll.vertical_scroll_offset(offset);
    }
    scroll.show(ui, |ui| {
        let width = ui.available_width().min(900.0);
        let side = ((ui.available_width() - width) / 2.0).max(0.0);
        ui.horizontal(|ui| {
            ui.add_space(side);
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.add_space(20.0);

                // ---- Hero ----
                ui.horizontal(|ui| {
                    app_mark(ui, 76.0);
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.add_space(6.0);
                        ui.label(RichText::new("Partition Studio").font(bold(30.0)).color(TEXT));
                        ui.label(RichText::new(format!("Version {}  ·  Windows 10 and 11", env!("CARGO_PKG_VERSION"))).size(13.0).color(MUTED));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if pill(ui, "‹ Back", false, true).clicked() {
                            action = PageAction::Back;
                        }
                    });
                });
                ui.add_space(12.0);
                ui.label(
                    RichText::new("Manage partitions, see what fills your drives and keep an eye on their health — in one calm, safe app instead of three separate programs.")
                        .size(15.0)
                        .color(TEXT),
                );

                // ---- Three tools ----
                caption(ui, "Three tools in one");
                ui.columns(3, |columns| {
                    for (ui, tool) in columns.iter_mut().zip(TOOLS.iter()) {
                        card_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                                icon_tile(ui.painter(), rect.center(), 34.0, tool.color, tool.glyph);
                                ui.add_space(4.0);
                                ui.label(RichText::new(tool.title).font(bold(16.0)).color(TEXT));
                            });
                            ui.add_space(6.0);
                            // Same height in every card, so the buttons line up.
                            ui.vertical(|ui| {
                                ui.set_min_height(100.0);
                                ui.spacing_mut().item_spacing.y = 6.0;
                                for point in tool.points {
                                    ui.label(RichText::new(format!("•  {point}")).size(12.5).color(MUTED));
                                }
                            });
                            if pill(ui, &format!("Open {}", tool.title), false, true).clicked() {
                                action = PageAction::Open(tool.page);
                            }
                        });
                    }
                });

                // ---- Comparison ----
                caption(ui, "How it compares");
                card_frame().show(ui, |ui| {
                    let inner = ui.available_width();
                    ui.set_width(inner);
                    let cell = Vec2::new(((inner - 300.0) / 4.0).max(70.0), 34.0);
                    let label_width = inner - cell.x * 4.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.allocate_exact_size(Vec2::new(label_width, 40.0), Sense::hover());
                        for (i, title) in COLUMNS.iter().enumerate() {
                            let color = if i == 0 { ACCENT } else { MUTED };
                            cell_text(ui, Vec2::new(cell.x, 40.0), Align2::CENTER_CENTER, title, bold(12.5), color);
                        }
                    });
                    hairline(ui, inner);
                    for (row, (feature, marks)) in COMPARISON.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            cell_text(ui, Vec2::new(label_width, cell.y), Align2::LEFT_CENTER, feature, FontId::proportional(13.0), TEXT);
                            for (i, m) in marks.iter().enumerate() {
                                mark(ui, cell, *m, i == 0);
                            }
                        });
                        if row + 1 < COMPARISON.len() {
                            hairline(ui, inner);
                        }
                    }
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Compared with what most single-purpose programs in each category offer; individual programs vary. \"Some\" means only some of them, or only in paid editions.")
                            .size(11.5)
                            .color(MUTED),
                    );
                });

                // ---- Why ----
                caption(ui, "Why it's better");
                for pair in REASONS.chunks(2) {
                    ui.columns(2, |columns| {
                        for (ui, (glyph, color, title, text)) in columns.iter_mut().zip(pair.iter()) {
                            card_frame().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.set_min_height(92.0);
                                ui.horizontal(|ui| {
                                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                                    icon_tile(ui.painter(), rect.center(), 30.0, *color, glyph);
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(*title).font(bold(14.5)).color(TEXT));
                                });
                                ui.add_space(4.0);
                                ui.label(RichText::new(*text).size(12.5).color(MUTED));
                            });
                        }
                    });
                    ui.add_space(8.0);
                }

                // ---- Promises ----
                caption(ui, "Our safety promises");
                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for promise in PROMISES {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("✔").font(bold(13.0)).color(GREEN));
                            ui.label(RichText::new(promise).size(13.0).color(TEXT));
                        });
                        ui.add_space(2.0);
                    }
                });

                // ---- Footer ----
                ui.add_space(16.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Made with Rust and egui. Settings, the event log and temperature history are kept in your app data folder.").size(12.0).color(MUTED));
                    if pill(ui, "Open data folder", false, true).clicked() {
                        crate::events::open_data_folder();
                    }
                });
                ui.add_space(24.0);
            });
        });
    });
    action
}
