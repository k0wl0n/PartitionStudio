//! The Settings page: notifications, startup and background running, monitoring levels, and data.
//! Every change is saved at once.

use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, Ui, Vec2};

use super::theme;
use super::widgets::{bold, capsule, card_frame, Capsule, CAPSULE_SMALL};
use crate::events::{self, Level, Settings, StartPage};

const BG: Color32 = super::BACKGROUND;
const TEXT: Color32 = super::LABEL;
const MUTED: Color32 = super::DETAIL_TEXT;
const ACCENT: Color32 = super::ACCENT;
const GREEN: Color32 = super::COLOR_SIMPLE;
const ORANGE: Color32 = super::COLOR_SPANNED;

const INTERVALS: [(u32, &str); 5] = [(5, "5 seconds"), (10, "10 seconds"), (30, "30 seconds"), (60, "1 minute"), (300, "5 minutes")];
const REPEATS: [(u32, &str); 6] =
    [(0, "Every change"), (1, "1 minute"), (5, "5 minutes"), (15, "15 minutes"), (30, "30 minutes"), (60, "1 hour")];

pub struct SettingsPage {
    /// Whether the Windows start-up entry exists (asked once, then kept up to date here).
    start_with_windows: Option<bool>,
    message: Option<(String, bool)>,
    /// The installed copy, if any (asked once).
    installed: Option<Option<crate::setup::Installed>>,
}

/// The settings a typical person should use: watch quietly in the background, warn about real problems.
fn recommended() -> Settings {
    Settings {
        tray_on_close: true,
        tray_icon: true,
        notify: true,
        notify_level: Level::Warning,
        notify_health: true,
        notify_temperature: true,
        notify_drive_changes: false,
        check_seconds: 5,
        repeat_minutes: 5,
        auto_reload: true,
        start_as_admin: true,
        warm_celsius: 0,
        hot_celsius: 0,
        health_alert: 70,
        start_page: StartPage::Partitions,
    }
}

/// A 30 by 18 switch: a white knob on the track, the accent track when on. Returns true when flipped.
pub(super) fn switch(ui: &mut Ui, on: &mut bool, enabled: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(30.0, 18.0), if enabled { Sense::click() } else { Sense::hover() });
    let mut changed = false;
    if response.clicked() {
        *on = !*on;
        changed = true;
    }
    let t = ui.ctx().animate_bool_responsive(response.id, *on);
    let off = Color32::from_gray(0x29);
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
    let mut track = Color32::from_rgb(mix(off.r(), ACCENT.r()), mix(off.g(), ACCENT.g()), mix(off.b(), ACCENT.b()));
    let mut knob_color = theme::ON_ACCENT;
    if !enabled {
        track = track.gamma_multiply(0.5);
        knob_color = knob_color.gamma_multiply(0.5);
    }
    let painter = ui.painter();
    painter.rect_filled(rect, 9.0, track);
    let x = rect.left() + 9.0 + (rect.width() - 18.0) * t;
    painter.circle_filled(egui::pos2(x, rect.center().y), 7.0, knob_color);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    changed
}

/// One settings row: a label and one dim line on the left, the control on the right. Hovering fills
/// the row, bleeding 8 past each side; rows are split by space, never by lines.
fn row(ui: &mut Ui, title: &str, about: &str, _last: bool, control: impl FnOnce(&mut Ui)) {
    let width = ui.available_width();
    let top = ui.cursor().min;
    let hover_slot = ui.painter().add(egui::Shape::Noop);
    let inner = ui.horizontal(|ui| {
        ui.set_width(width);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.set_width((width - 240.0).max(200.0));
            ui.label(RichText::new(title).size(theme::BODY).color(TEXT));
            if !about.is_empty() {
                ui.label(RichText::new(about).size(theme::FOOTNOTE).color(MUTED));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
    let area = egui::Rect::from_min_max(top, egui::pos2(top.x + width, inner.response.rect.bottom())).expand2(Vec2::new(8.0, 5.0));
    if ui.rect_contains_pointer(area) {
        ui.painter().set(hover_slot, egui::Shape::rect_filled(area, theme::RADIUS_ROW, theme::ROW_HOVER));
    }
    ui.add_space(10.0);
}

fn caption(ui: &mut Ui, text: &str) {
    ui.add_space(16.0);
    ui.label(RichText::new(text.to_uppercase()).size(theme::CAPTION).color(theme::TEXT_FAINT));
    ui.add_space(4.0);
}

fn pill(ui: &mut Ui, text: &str, filled: bool) -> bool {
    let kind = if filled { Capsule::Primary } else { Capsule::Utility };
    capsule(ui, text, kind, true, CAPSULE_SMALL).clicked()
}

/// A temperature level: Automatic, or a value in °C.
fn temperature_control(ui: &mut Ui, value: &mut i32, automatic_text: &str, default_custom: i32) -> bool {
    let mut changed = false;
    let mut automatic = *value == 0;
    if !automatic {
        changed |= ui.add(egui::DragValue::new(value).range(30..=100).suffix(" °C").speed(0.3)).changed();
    }
    egui::ComboBox::from_id_salt(("temp", automatic_text)).selected_text(if automatic { automatic_text } else { "Custom" }).width(150.0).show_ui(ui, |ui| {
        if ui.selectable_value(&mut automatic, true, automatic_text).changed() {
            *value = 0;
            changed = true;
        }
        if ui.selectable_value(&mut automatic, false, "Custom").changed() {
            *value = default_custom;
            changed = true;
        }
    });
    changed
}

impl SettingsPage {
    pub fn new() -> Self {
        SettingsPage { start_with_windows: None, message: None, installed: None }
    }

    /// Draws the page; returns true when the person goes back.
    pub fn show(&mut self, ui: &mut Ui) -> bool {
        let ctx = ui.ctx().clone();
        ui.painter().rect_filled(ui.max_rect(), 0.0, BG);
        let mut back = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut s = events::settings();
        let before = s;
        let starts = *self.start_with_windows.get_or_insert_with(events::starts_with_windows);

        let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
        // Picture previews only: PARTITION_STUDIO_HEALTH_SCROLL scrolls down by that many points.
        if let Some(offset) = std::env::var("PARTITION_STUDIO_HEALTH_SCROLL").ok().and_then(|v| v.parse::<f32>().ok()) {
            scroll = scroll.vertical_scroll_offset(offset);
        }
        scroll.show(ui, |ui| {
            let width = ui.available_width().min(760.0);
            let side = ((ui.available_width() - width) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Settings").font(bold(theme::DISPLAY)).color(TEXT));
                            ui.label(RichText::new("Notifications, start-up and how drives are watched. Changes are saved straight away.").size(13.0).color(MUTED));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if pill(ui, "‹ Back", false) {
                                back = true;
                            }
                        });
                    });

                    if let Some((text, ok)) = self.message.clone() {
                        ui.add_space(10.0);
                        let tint = theme::tint(if ok { GREEN } else { theme::RED }, 18);
                        card_frame().fill(tint).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(text).size(13.0).color(TEXT));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if pill(ui, "OK", false) {
                                        self.message = None;
                                    }
                                });
                            });
                        });
                    }

                    // ---- Recommended ----
                    let rec = recommended();
                    let matches = s == rec && starts;
                    caption(ui, "Recommended setup");
                    card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width((ui.available_width() - 230.0).max(200.0));
                                let title = if matches { "✔ You're using the recommended setup" } else { "Use the recommended setup" };
                                ui.label(RichText::new(title).font(bold(15.0)).color(if matches { GREEN } else { TEXT }));
                                ui.label(
                                    RichText::new("Start with Windows in the notification area, keep watching when the window is closed, check drives every 5 seconds, and pop up only for warnings about health and temperature.")
                                        .size(12.5)
                                        .color(MUTED),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if !matches && pill(ui, "Apply recommended", true) {
                                    s = rec;
                                    if !starts {
                                        match events::set_start_with_windows(true) {
                                            Ok(()) => self.start_with_windows = Some(true),
                                            Err(e) => self.message = Some((format!("Start with Windows couldn't be switched on: {e}"), false)),
                                        }
                                    }
                                    if self.message.is_none() {
                                        self.message = Some(("Recommended settings applied.".into(), true));
                                    }
                                }
                            });
                        });
                    });

                    // ---- Notifications ----
                    caption(ui, "Notifications");
                    card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let available = s.tray_icon;
                        row(
                            ui,
                            "Show pop-up notifications",
                            if available { "Windows notifications from the tray icon when a drive needs attention." } else { "Needs the notification-area icon (see Start-up below)." },
                            false,
                            |ui| {
                                switch(ui, &mut s.notify, available);
                            },
                        );
                        let enabled = available && s.notify;
                        row(ui, "Notify me about", "Critical means failing health, new bad sectors or a drive at its hot level.", false, |ui| {
                            ui.add_enabled_ui(enabled, |ui| {
                                egui::ComboBox::from_id_salt("notify_level")
                                    .selected_text(if s.notify_level == Level::Critical { "Only critical problems" } else { "Warnings and critical problems" })
                                    .width(220.0)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut s.notify_level, Level::Warning, "Warnings and critical problems");
                                        ui.selectable_value(&mut s.notify_level, Level::Critical, "Only critical problems");
                                    });
                            });
                        });
                        row(ui, "Drive health", "Health drops, new bad sectors or media errors, critical warnings.", false, |ui| {
                            switch(ui, &mut s.notify_health, enabled);
                        });
                        row(ui, "Temperature", "When a drive reaches its hot level. Warm is only logged.", false, |ui| {
                            switch(ui, &mut s.notify_temperature, enabled);
                        });
                        row(ui, "Drives connected or removed", "Also for USB drives coming and going.", false, |ui| {
                            switch(ui, &mut s.notify_drive_changes, enabled);
                        });
                        row(ui, "Try it", "Shows a sample notification now.", true, |ui| {
                            ui.add_enabled_ui(enabled, |ui| {
                                if pill(ui, "Send test notification", false) {
                                    crate::tray::notify("Partition Studio", "Notifications are working.", false);
                                }
                            });
                        });
                    });

                    // ---- Start-up and background ----
                    caption(ui, "Start-up and background");
                    card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let mut on = starts;
                        row(ui, "Start with Windows", "Opens hidden in the notification area when you sign in, so drives are watched from the start.", false, |ui| {
                            if switch(ui, &mut on, true) {
                                match events::set_start_with_windows(on) {
                                    Ok(()) => self.start_with_windows = Some(on),
                                    Err(e) => self.message = Some((format!("Windows didn't accept the change: {e}"), false)),
                                }
                            }
                        });
                        row(ui, "Start as administrator", "Windows asks for permission when the window opens, so Apply can change your disks straight away. Starting hidden with Windows skips it.", false, |ui| {
                            switch(ui, &mut s.start_as_admin, true);
                        });
                        row(ui, "Show icon in the notification area", "The tray icon shows drive status and gives quick access to the program.", false, |ui| {
                            switch(ui, &mut s.tray_icon, true);
                        });
                        row(
                            ui,
                            "Keep running when the window is closed",
                            if s.tray_icon { "Closing the window hides it in the notification area. Quit with Exit in the More › General menu." } else { "Needs the notification-area icon." },
                            false,
                            |ui| {
                                switch(ui, &mut s.tray_on_close, s.tray_icon);
                            },
                        );
                        row(ui, "Open on", "The page shown when the program opens.", true, |ui| {
                            egui::ComboBox::from_id_salt("start_page").selected_text(s.start_page.name()).width(160.0).show_ui(ui, |ui| {
                                for page in [StartPage::Partitions, StartPage::Analyzer, StartPage::Health] {
                                    ui.selectable_value(&mut s.start_page, page, page.name());
                                }
                            });
                        });
                    });

                    // ---- Monitoring ----
                    caption(ui, "Monitoring");
                    card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        row(ui, "Check drives every", "Shorter catches problems sooner; longer uses a little less power.", false, |ui| {
                            let label = INTERVALS.iter().find(|(v, _)| *v == s.check_seconds).map(|(_, l)| *l).unwrap_or("5 seconds");
                            egui::ComboBox::from_id_salt("interval").selected_text(label).width(130.0).show_ui(ui, |ui| {
                                for (value, text) in INTERVALS {
                                    ui.selectable_value(&mut s.check_seconds, value, text);
                                }
                            });
                        });
                        row(ui, "Reload when drives change", "Plugging in or removing a drive reads the disks again by itself. Queued changes are never thrown away.", false, |ui| {
                            switch(ui, &mut s.auto_reload, true);
                        });
                        row(ui, "Repeat alerts", "At most one pop-up per drive and topic in this time. Critical problems always show.", false, |ui| {
                            let label = REPEATS.iter().find(|(v, _)| *v == s.repeat_minutes).map(|(_, l)| *l).unwrap_or("5 minutes");
                            egui::ComboBox::from_id_salt("repeat").selected_text(label).width(130.0).show_ui(ui, |ui| {
                                for (value, text) in REPEATS {
                                    ui.selectable_value(&mut s.repeat_minutes, value, text);
                                }
                            });
                        });
                        row(ui, "Warm temperature", "Above this a drive turns orange and it's noted in the log, without a pop-up.", false, |ui| {
                            temperature_control(ui, &mut s.warm_celsius, "Automatic (50 °C)", 50);
                        });
                        row(ui, "Hot temperature", "Above this a drive turns red and a critical alert is logged.", false, |ui| {
                            temperature_control(ui, &mut s.hot_celsius, "Automatic (drive's limit)", 70);
                        });
                        row(ui, "Health alert level", "Warn when a drive's health falls below this.", true, |ui| {
                            ui.label(RichText::new(format!("{} %", s.health_alert)).font(bold(13.0)).color(TEXT));
                            ui.add(egui::Slider::new(&mut s.health_alert, 10..=100).show_value(false));
                        });
                        if s.warm_celsius > 0 && s.hot_celsius > 0 && s.warm_celsius >= s.hot_celsius {
                            ui.add_space(4.0);
                            ui.label(RichText::new("The warm level should be lower than the hot level.").size(12.0).color(ORANGE));
                        }
                    });

                    // ---- Data ----
                    caption(ui, "Data");
                    card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let count = events::events().len();
                        row(ui, "Event log", &format!("{count} entries."), false, |ui| {
                            if pill(ui, "Clear log", false) {
                                events::clear();
                                self.message = Some(("The event log was cleared.".into(), true));
                            }
                        });
                        row(ui, "Data folder", "Settings, event log and temperature history are kept here.", false, |ui| {
                            if pill(ui, "Open folder", false) {
                                events::open_data_folder();
                            }
                        });
                        let installed = self.installed.get_or_insert_with(crate::setup::installed).clone();
                        if let Some(found) = installed {
                            row(ui, "Uninstall Partition Studio", &format!("Installed in {}.", found.folder.display()), false, |ui| {
                                if pill(ui, "Uninstall…", false) {
                                    let _ = std::process::Command::new(found.exe()).arg("--uninstall").spawn();
                                }
                            });
                        }
                        row(ui, "Reset all settings", "Back to the defaults. Start with Windows is left as it is.", true, |ui| {
                            if pill(ui, "Reset", false) {
                                events::reset_settings();
                                s = events::settings();
                                self.message = Some(("Settings were reset.".into(), true));
                            }
                        });
                    });
                    ui.add_space(24.0);
                });
            });
        });

        if s != before {
            events::set_settings(s);
            // The tray icon follows its switch straight away.
            if s.tray_icon && !crate::tray::is_running() && !events::is_quiet() {
                let wake = ctx.clone();
                crate::tray::start(move || wake.request_repaint());
            } else if !s.tray_icon && crate::tray::is_running() {
                crate::tray::shutdown();
            }
        }
        back
    }
}
