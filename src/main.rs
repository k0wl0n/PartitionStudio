#![cfg_attr(not(test), windows_subsystem = "windows")]

mod analyzer;
mod ata;
mod copy_part;
mod events;
mod app;
mod drive_watch;
mod health;
mod icon;
mod model;
mod ops;
mod real;
mod setup;
mod surface;
mod tray;

use std::path::PathBuf;

fn screenshot_target() -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--screenshot" {
            return args.next().map(PathBuf::from);
        }
        if let Some(path) = arg.strip_prefix("--screenshot=") {
            return Some(PathBuf::from(path));
        }
    }
    None
}

/// The title-bar and taskbar icon.
pub fn window_icon() -> std::sync::Arc<eframe::egui::IconData> {
    const SIZE: u32 = 64;
    std::sync::Arc::new(eframe::egui::IconData { rgba: icon::render(SIZE), width: SIZE, height: SIZE })
}

fn main() -> eframe::Result<()> {
    let screenshot = screenshot_target();

    // The same program file is its own installer ("…Setup.exe" or --setup) and uninstaller (--uninstall).
    let has = |flag: &str| std::env::args().any(|a| a == flag);
    let setup_mode = if has("--uninstall") || setup::named_as_uninstaller() {
        Some(app::setup_window::Mode::Uninstall)
    } else if has("--setup") || setup::named_as_installer() {
        Some(app::setup_window::Mode::Install)
    } else {
        None
    };
    if let Some(mode) = setup_mode {
        let all_users = has("--all-users");
        if has("--quiet") {
            std::process::exit(app::setup_window::run_quietly(mode, all_users));
        }
        return app::setup_window::run(mode, all_users, screenshot);
    }

    // Started with Windows: open hidden, with only the tray icon showing.
    let background = screenshot.is_none() && std::env::args().any(|a| a == "--background");

    // Opened by the person: ask for administrator rights first, so Apply can change disks without a
    // restart later. If the person says no, carry on without them. Starting hidden with Windows never
    // asks, so no prompt appears at sign-in.
    let wants_admin = screenshot.is_none() && !background && !has("--no-elevate") && events::settings().start_as_admin;
    if wants_admin && !real::is_admin() && real::restart_as_admin_with(&["--no-elevate"]).is_ok() {
        return Ok(());
    }

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Partition Studio")
        .with_icon(window_icon())
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([960.0, 600.0])
        .with_visible(!background);

    if screenshot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
        }
    }

    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };

    #[cfg(target_os = "macos")]
    if screenshot.is_some() {
        use eframe::winit::platform::macos::EventLoopBuilderExtMacOS;
        options.event_loop_builder = Some(Box::new(|builder| {
            builder.with_activate_ignoring_other_apps(false);
        }));
    }

    eframe::run_native(
        "Partition Studio",
        options,
        Box::new(move |cc| Ok(Box::new(app::PartitionApp::new(cc, screenshot, background)))),
    )
}
