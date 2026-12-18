//! Monitoring settings, the drive event log, and the "start with Windows" switch.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warning,
    Critical,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Info => "Info",
            Level::Warning => "Warning",
            Level::Critical => "Critical",
        }
    }
    fn parse(text: &str) -> Level {
        match text {
            "Warning" => Level::Warning,
            "Critical" => Level::Critical,
            _ => Level::Info,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Event {
    /// Local time, "YYYY-MM-DD HH:MM:SS".
    pub stamp: String,
    pub level: Level,
    pub drive: String,
    pub text: String,
}

/// What an event is about, so each kind of pop-up can be switched off on its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    General,
    Health,
    Temperature,
    DriveChange,
}

/// The page shown when the program opens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StartPage {
    Partitions,
    Analyzer,
    Health,
}

impl StartPage {
    pub fn name(self) -> &'static str {
        match self {
            StartPage::Partitions => "Partitions",
            StartPage::Analyzer => "Disk Analyzer",
            StartPage::Health => "Disk Health",
        }
    }
    fn key(self) -> &'static str {
        match self {
            StartPage::Partitions => "partitions",
            StartPage::Analyzer => "analyzer",
            StartPage::Health => "health",
        }
    }
    fn parse(text: &str) -> StartPage {
        match text {
            "analyzer" => StartPage::Analyzer,
            "health" => StartPage::Health,
            _ => StartPage::Partitions,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Keep running in the notification area when the window is closed.
    pub tray_on_close: bool,
    /// Show the tray icon at all.
    pub tray_icon: bool,
    /// Master switch for pop-up notifications.
    pub notify: bool,
    /// Lowest level that gets a pop-up (Warning or Critical).
    pub notify_level: Level,
    pub notify_health: bool,
    pub notify_temperature: bool,
    pub notify_drive_changes: bool,
    /// Seconds between health/temperature readings.
    pub check_seconds: u32,
    /// The same temperature alert for a drive is logged at most once in this many minutes (0 = every change).
    pub repeat_minutes: u32,
    /// Read the disks again by itself when a drive is plugged in or removed.
    pub auto_reload: bool,
    /// Ask Windows for administrator rights when the window opens, so Apply can change disks straight away.
    pub start_as_admin: bool,
    /// Custom temperature levels in °C; 0 = automatic (50 °C warm, the drive's own warning level hot).
    pub warm_celsius: i32,
    pub hot_celsius: i32,
    /// Log (and pop up) when health falls below this percentage.
    pub health_alert: u8,
    pub start_page: StartPage,
}

impl Default for Settings {
    fn default() -> Self {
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
}

const KEEP_EVENTS: usize = 1000;

static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Picture-taking runs neither log events nor save monitoring files.
pub fn set_quiet(quiet: bool) {
    QUIET.store(quiet, std::sync::atomic::Ordering::Relaxed);
}

pub fn is_quiet() -> bool {
    QUIET.load(std::sync::atomic::Ordering::Relaxed)
}

fn folder() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|base| PathBuf::from(base).join("Partition Studio"))
}

fn settings_cell() -> &'static Mutex<Settings> {
    static CELL: OnceLock<Mutex<Settings>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(load_settings()))
}

fn log_cell() -> &'static Mutex<Vec<Event>> {
    static CELL: OnceLock<Mutex<Vec<Event>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(load_events()))
}

pub fn settings() -> Settings {
    settings_cell().lock().map(|s| *s).unwrap_or_default()
}

pub fn set_settings(new: Settings) {
    if let Ok(mut s) = settings_cell().lock() {
        *s = new;
    }
    if is_quiet() {
        return;
    }
    let Some(dir) = folder() else { return };
    let _ = std::fs::create_dir_all(&dir);
    let json = serde_json::json!({
        "tray_on_close": new.tray_on_close,
        "tray_icon": new.tray_icon,
        "notify": new.notify,
        "notify_level": new.notify_level.name(),
        "notify_health": new.notify_health,
        "notify_temperature": new.notify_temperature,
        "notify_drive_changes": new.notify_drive_changes,
        "check_seconds": new.check_seconds,
        "repeat_minutes": new.repeat_minutes,
        "auto_reload": new.auto_reload,
        "start_as_admin": new.start_as_admin,
        "warm_celsius": new.warm_celsius,
        "hot_celsius": new.hot_celsius,
        "health_alert": new.health_alert,
        "start_page": new.start_page.key(),
    });
    let _ = std::fs::write(dir.join("settings.json"), json.to_string());
}

fn load_settings() -> Settings {
    let d = Settings::default();
    let Some(path) = folder().map(|f| f.join("settings.json")) else { return d };
    let Ok(text) = std::fs::read_to_string(path) else { return d };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return d };
    let flag = |key: &str, default: bool| v[key].as_bool().unwrap_or(default);
    let number = |key: &str, default: i64| v[key].as_i64().unwrap_or(default);
    Settings {
        tray_on_close: flag("tray_on_close", d.tray_on_close),
        tray_icon: flag("tray_icon", d.tray_icon),
        notify: flag("notify", d.notify),
        notify_level: v["notify_level"].as_str().map(Level::parse).filter(|l| *l != Level::Info).unwrap_or(d.notify_level),
        notify_health: flag("notify_health", d.notify_health),
        notify_temperature: flag("notify_temperature", d.notify_temperature),
        notify_drive_changes: flag("notify_drive_changes", d.notify_drive_changes),
        check_seconds: number("check_seconds", d.check_seconds as i64).clamp(2, 600) as u32,
        repeat_minutes: number("repeat_minutes", d.repeat_minutes as i64).clamp(0, 24 * 60) as u32,
        auto_reload: flag("auto_reload", d.auto_reload),
        start_as_admin: flag("start_as_admin", d.start_as_admin),
        warm_celsius: number("warm_celsius", 0).clamp(0, 120) as i32,
        hot_celsius: number("hot_celsius", 0).clamp(0, 120) as i32,
        health_alert: number("health_alert", d.health_alert as i64).clamp(0, 100) as u8,
        start_page: v["start_page"].as_str().map(StartPage::parse).unwrap_or(d.start_page),
    }
}

/// Puts every setting back to its default.
pub fn reset_settings() {
    set_settings(Settings::default());
}

/// Opens the folder with settings, the event log and temperature history in File Explorer.
pub fn open_data_folder() {
    if let Some(dir) = folder() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
    }
}

/// The newest events last.
pub fn events() -> Vec<Event> {
    log_cell().lock().map(|l| l.clone()).unwrap_or_default()
}

/// Records a general event (see `record_kind`).
pub fn record(level: Level, drive: &str, text: impl Into<String>) {
    record_kind(level, Kind::General, drive, text);
}

/// Whether an event of this level and kind gets a pop-up with the current settings.
pub fn wants_popup(s: &Settings, level: Level, kind: Kind) -> bool {
    let topic = match kind {
        Kind::General => true,
        Kind::Health => s.notify_health,
        Kind::Temperature => s.notify_temperature,
        Kind::DriveChange => s.notify_drive_changes,
    };
    // Drive connect/disconnect messages are informational, so they bypass the level filter when switched on.
    s.notify && s.tray_icon && topic && (level >= s.notify_level || (kind == Kind::DriveChange && level >= Level::Info))
}

/// Records an event, saves it, and shows a pop-up when the settings ask for one.
pub fn record_kind(level: Level, kind: Kind, drive: &str, text: impl Into<String>) {
    if is_quiet() {
        return;
    }
    let event = Event { stamp: local_time(), level, drive: drive.to_string(), text: text.into() };
    if let Some(dir) = folder() {
        let _ = std::fs::create_dir_all(&dir);
        let line = serde_json::json!({ "t": event.stamp, "l": level.name(), "d": event.drive, "x": event.text }).to_string();
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("events.log")) {
            let _ = writeln!(file, "{line}");
        }
    }
    if wants_popup(&settings(), level, kind) {
        crate::tray::notify(&format!("{} — {}", level.name(), event.drive), &event.text, level == Level::Critical);
    }
    if let Ok(mut log) = log_cell().lock() {
        log.push(event);
        if log.len() > KEEP_EVENTS {
            let extra = log.len() - KEEP_EVENTS;
            log.drain(..extra);
        }
    }
}

/// Empties the on-screen log and the saved file.
pub fn clear() {
    if let Ok(mut log) = log_cell().lock() {
        log.clear();
    }
    if let Some(dir) = folder() {
        let _ = std::fs::write(dir.join("events.log"), "");
    }
}

fn load_events() -> Vec<Event> {
    let Some(path) = folder().map(|d| d.join("events.log")) else { return Vec::new() };
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let mut out: Vec<Event> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .map(|v| Event {
            stamp: v["t"].as_str().unwrap_or("").to_string(),
            level: Level::parse(v["l"].as_str().unwrap_or("")),
            drive: v["d"].as_str().unwrap_or("").to_string(),
            text: v["x"].as_str().unwrap_or("").to_string(),
        })
        .collect();
    if out.len() > KEEP_EVENTS {
        out.drain(..out.len() - KEEP_EVENTS);
    }
    out
}

/// Local date and time as "YYYY-MM-DD HH:MM:SS".
pub fn local_time() -> String {
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            millis: u16,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLocalTime(time: *mut SystemTime);
        }
        let mut t = SystemTime::default();
        // SAFETY: GetLocalTime fills the struct it is given.
        unsafe { GetLocalTime(&mut t) };
        format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second)
    }
    #[cfg(not(windows))]
    {
        crate::health::today()
    }
}

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Partition Studio";

fn reg(args: &[&str]) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("reg.exe")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        let _ = args;
        false
    }
}

/// Whether the program starts (in the background) when this user signs in to Windows.
pub fn starts_with_windows() -> bool {
    reg(&["query", RUN_KEY, "/v", RUN_VALUE])
}

pub fn set_start_with_windows(on: bool) -> Result<(), String> {
    let ok = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let command = format!("\"{}\" --background", exe.display());
        reg(&["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &command, "/f"])
    } else {
        reg(&["delete", RUN_KEY, "/v", RUN_VALUE, "/f"])
    };
    if ok { Ok(()) } else { Err("Windows did not accept the change.".into()) }
}
