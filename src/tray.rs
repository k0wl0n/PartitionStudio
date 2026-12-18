//! Notification-area (tray) icon: a coloured status icon with a tooltip, pop-up messages, and a
//! menu to open the window or exit. Runs its own Win32 message loop on a background thread.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

/// What the person picked in the tray menu, for the app to act on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Request {
    None,
    Open,
    OpenHealth,
    Exit,
}

static REQUEST: AtomicU8 = AtomicU8::new(0);
static WINDOW: AtomicIsize = AtomicIsize::new(0);

enum Command {
    Status { tooltip: String, level: u8 },
    Notify { title: String, text: String, error: bool },
    Quit,
}

fn queue() -> &'static Mutex<VecDeque<Command>> {
    static QUEUE: OnceLock<Mutex<VecDeque<Command>>> = OnceLock::new();
    QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn wake() -> &'static OnceLock<Box<dyn Fn() + Send + Sync>> {
    static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
    &WAKE
}

/// Takes the latest menu choice (once).
pub fn take_request() -> Request {
    match REQUEST.swap(0, Ordering::Relaxed) {
        1 => Request::Open,
        2 => Request::OpenHealth,
        3 => Request::Exit,
        _ => Request::None,
    }
}

fn send(command: Command) {
    // With the icon switched off, messages are dropped rather than shown later.
    if !RUNNING.load(Ordering::Relaxed) {
        return;
    }
    if let Ok(mut q) = queue().lock() {
        q.push_back(command);
    }
    #[cfg(windows)]
    sys::poke();
}

/// Tooltip text and colour: 0 green, 1 orange, 2 red.
pub fn set_status(tooltip: &str, level: u8) {
    send(Command::Status { tooltip: tooltip.to_string(), level });
}

/// A pop-up next to the tray icon.
pub fn notify(title: &str, text: &str, error: bool) {
    send(Command::Notify { title: title.to_string(), text: text.to_string(), error });
}

/// Removes the icon before the program exits.
pub fn shutdown() {
    send(Command::Quit);
}

static RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Shows the tray icon (again, if it was switched off); `wake_app` is called when a menu item is chosen.
pub fn start(wake_app: impl Fn() + Send + Sync + 'static) {
    let _ = wake().set(Box::new(wake_app));
    if RUNNING.swap(true, Ordering::Relaxed) {
        return;
    }
    #[cfg(windows)]
    std::thread::spawn(|| {
        sys::run();
        RUNNING.store(false, Ordering::Relaxed);
    });
}

pub fn is_running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

#[cfg(windows)]
mod sys {
    use super::*;
    use core::ffi::c_void;

    type Hwnd = *mut c_void;
    type WndProc = unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize;

    #[repr(C)]
    struct WndClassEx {
        size: u32,
        style: u32,
        proc_: WndProc,
        cls_extra: i32,
        wnd_extra: i32,
        instance: *mut c_void,
        icon: *mut c_void,
        cursor: *mut c_void,
        background: *mut c_void,
        menu_name: *const u16,
        class_name: *const u16,
        icon_small: *mut c_void,
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt: Point,
        private: u32,
    }

    #[repr(C)]
    struct NotifyIconData {
        size: u32,
        hwnd: Hwnd,
        id: u32,
        flags: u32,
        callback_message: u32,
        icon: *mut c_void,
        tip: [u16; 128],
        state: u32,
        state_mask: u32,
        info: [u16; 256],
        version: u32,
        info_title: [u16; 64],
        info_flags: u32,
        guid: [u8; 16],
        balloon_icon: *mut c_void,
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassExW(class: *const WndClassEx) -> u16;
        fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Hwnd, menu: *mut c_void, instance: *mut c_void, param: *mut c_void) -> Hwnd;
        fn DefWindowProcW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize;
        fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> isize;
        fn PostMessageW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> i32;
        fn PostQuitMessage(code: i32);
        fn CreatePopupMenu() -> *mut c_void;
        fn AppendMenuW(menu: *mut c_void, flags: u32, id: usize, text: *const u16) -> i32;
        fn TrackPopupMenu(menu: *mut c_void, flags: u32, x: i32, y: i32, reserved: i32, hwnd: Hwnd, rect: *const c_void) -> i32;
        fn DestroyMenu(menu: *mut c_void) -> i32;
        fn GetCursorPos(point: *mut Point) -> i32;
        fn SetForegroundWindow(hwnd: Hwnd) -> i32;
        fn CreateIcon(instance: *mut c_void, w: i32, h: i32, planes: u8, bits: u8, and_bits: *const u8, xor_bits: *const u8) -> *mut c_void;
        fn DestroyWindow(hwnd: Hwnd) -> i32;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn Shell_NotifyIconW(message: u32, data: *mut NotifyIconData) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    const WM_APP: u32 = 0x8000;
    const TRAY_CALLBACK: u32 = WM_APP + 1;
    const WAKE_UP: u32 = WM_APP + 2;
    const WM_LBUTTONUP: isize = 0x0202;
    const WM_LBUTTONDBLCLK: isize = 0x0203;
    const WM_RBUTTONUP: isize = 0x0205;
    const NIM_ADD: u32 = 0;
    const NIM_MODIFY: u32 = 1;
    const NIM_DELETE: u32 = 2;
    const NIF_MESSAGE: u32 = 0x1;
    const NIF_ICON: u32 = 0x2;
    const NIF_TIP: u32 = 0x4;
    const NIF_INFO: u32 = 0x10;
    const NIIF_INFO: u32 = 0x1;
    const NIIF_WARNING: u32 = 0x2;
    const NIIF_ERROR: u32 = 0x3;
    const HWND_MESSAGE: isize = -3;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn copy_into(target: &mut [u16], text: &str) {
        let units: Vec<u16> = text.encode_utf16().take(target.len() - 1).collect();
        target[..units.len()].copy_from_slice(&units);
        target[units.len()] = 0;
    }

    /// A 16×16 round status icon in green, orange or red.
    fn make_icon(level: u8) -> *mut c_void {
        let (r, g, b) = match level {
            0 => (0x34u8, 0xC7u8, 0x59u8),
            1 => (0xFF, 0x95, 0x00),
            _ => (0xFF, 0x3B, 0x30),
        };
        let size = 16usize;
        let mut xor = vec![0u8; size * size * 4];
        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 - 7.5;
                let dy = y as f32 - 7.5;
                let d = (dx * dx + dy * dy).sqrt();
                let i = (y * size + x) * 4;
                if d <= 7.5 {
                    // A white ring in the middle reads as a disk platter.
                    let ring = (2.0..3.4).contains(&d);
                    let (pr, pg, pb) = if ring { (255, 255, 255) } else { (r, g, b) };
                    xor[i] = pb;
                    xor[i + 1] = pg;
                    xor[i + 2] = pr;
                    xor[i + 3] = 255;
                }
            }
        }
        let and = vec![0u8; size * size / 8];
        // SAFETY: both buffers have the sizes CreateIcon expects for a 16×16, 32-bit icon.
        unsafe { CreateIcon(GetModuleHandleW(std::ptr::null()), 16, 16, 1, 32, and.as_ptr(), xor.as_ptr()) }
    }

    fn new_data(hwnd: Hwnd) -> NotifyIconData {
        NotifyIconData {
            size: std::mem::size_of::<NotifyIconData>() as u32,
            hwnd,
            id: 1,
            flags: 0,
            callback_message: TRAY_CALLBACK,
            icon: std::ptr::null_mut(),
            tip: [0; 128],
            state: 0,
            state_mask: 0,
            info: [0; 256],
            version: 0,
            info_title: [0; 64],
            info_flags: 0,
            guid: [0; 16],
            balloon_icon: std::ptr::null_mut(),
        }
    }

    pub fn poke() {
        let hwnd = WINDOW.load(Ordering::Relaxed);
        if hwnd != 0 {
            // SAFETY: posting a message to our own window; harmless if it has closed.
            unsafe { PostMessageW(hwnd as Hwnd, WAKE_UP, 0, 0) };
        }
    }

    fn choose(code: u8) {
        REQUEST.store(code, Ordering::Relaxed);
        if let Some(wake) = wake().get() {
            wake();
        }
    }

    unsafe extern "system" fn window_proc(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize {
        match msg {
            TRAY_CALLBACK => {
                match l {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => choose(1),
                    WM_RBUTTONUP => show_menu(hwnd),
                    _ => {}
                }
                0
            }
            WAKE_UP => {
                drain(hwnd);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }

    unsafe fn show_menu(hwnd: Hwnd) {
        let menu = CreatePopupMenu();
        let open = wide("Open Partition Studio");
        let health = wide("Disk Health");
        let exit = wide("Exit");
        AppendMenuW(menu, 0, 1, open.as_ptr());
        AppendMenuW(menu, 0, 2, health.as_ptr());
        AppendMenuW(menu, 0x800, 0, std::ptr::null()); // separator
        AppendMenuW(menu, 0, 3, exit.as_ptr());
        let mut point = Point { x: 0, y: 0 };
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        // TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON
        let chosen = TrackPopupMenu(menu, 0x0100 | 0x0080 | 0x0002, point.x, point.y, 0, hwnd, std::ptr::null());
        DestroyMenu(menu);
        if (1..=3).contains(&chosen) {
            choose(chosen as u8);
        }
    }

    unsafe fn drain(hwnd: Hwnd) {
        let commands: Vec<Command> = queue().lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
        for command in commands {
            let mut data = new_data(hwnd);
            match command {
                Command::Status { tooltip, level } => {
                    data.flags = NIF_ICON | NIF_TIP;
                    data.icon = icon_for(level);
                    copy_into(&mut data.tip, &tooltip);
                    Shell_NotifyIconW(NIM_MODIFY, &mut data);
                }
                Command::Notify { title, text, error } => {
                    data.flags = NIF_INFO;
                    copy_into(&mut data.info_title, &title);
                    copy_into(&mut data.info, &text);
                    data.info_flags = if error { NIIF_ERROR } else { NIIF_WARNING };
                    Shell_NotifyIconW(NIM_MODIFY, &mut data);
                }
                Command::Quit => {
                    Shell_NotifyIconW(NIM_DELETE, &mut data);
                    WINDOW.store(0, Ordering::Relaxed);
                    DestroyWindow(hwnd);
                    PostQuitMessage(0);
                }
            }
        }
    }

    fn icon_for(level: u8) -> *mut c_void {
        static ICONS: OnceLock<[isize; 3]> = OnceLock::new();
        let icons = ICONS.get_or_init(|| [make_icon(0) as isize, make_icon(1) as isize, make_icon(2) as isize]);
        icons[level.min(2) as usize] as *mut c_void
    }

    #[cfg(all(test, target_pointer_width = "64"))]
    #[test]
    fn structures_match_windows_sizes() {
        // sizeof(NOTIFYICONDATAW), sizeof(WNDCLASSEXW) and sizeof(MSG) on 64-bit Windows.
        assert_eq!(std::mem::size_of::<NotifyIconData>(), 976);
        assert_eq!(std::mem::size_of::<WndClassEx>(), 80);
        assert_eq!(std::mem::size_of::<Msg>(), 48);
    }

    pub fn run() {
        // SAFETY: plain Win32 window creation and message loop on this thread.
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class_name = wide("PartitionStudioTray");
            let class = WndClassEx {
                size: std::mem::size_of::<WndClassEx>() as u32,
                style: 0,
                proc_: window_proc,
                cls_extra: 0,
                wnd_extra: 0,
                instance,
                icon: std::ptr::null_mut(),
                cursor: std::ptr::null_mut(),
                background: std::ptr::null_mut(),
                menu_name: std::ptr::null(),
                class_name: class_name.as_ptr(),
                icon_small: std::ptr::null_mut(),
            };
            RegisterClassExW(&class);
            let title = wide("Partition Studio");
            let hwnd = CreateWindowExW(0, class_name.as_ptr(), title.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE as Hwnd, std::ptr::null_mut(), instance, std::ptr::null_mut());
            if hwnd.is_null() {
                return;
            }
            let mut data = new_data(hwnd);
            data.flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            data.icon = icon_for(0);
            copy_into(&mut data.tip, "Partition Studio — watching your drives");
            Shell_NotifyIconW(NIM_ADD, &mut data);
            WINDOW.store(hwnd as isize, Ordering::Relaxed);
            drain(hwnd);
            let _ = NIIF_INFO;

            let mut msg: Msg = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
