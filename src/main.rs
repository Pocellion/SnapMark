#![windows_subsystem = "windows"]

mod capture;
mod lang;
mod output;
mod overlay;
mod settings;
mod settings_ui;

use lang::tx;
use output::wide;
use settings::{Settings, log};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const WM_TRAY: u32 = WM_APP + 1;
const HK_REGION: i32 = 1;
const HK_FULL: i32 = 2;

const ID_REGION: usize = 100;
const ID_FULL: usize = 101;
const ID_SCOPE_ALL: usize = 110;
const ID_SCOPE_CURSOR: usize = 111;
const ID_SCOPE_MON: usize = 120; // + monitor position (0-based)
const ID_SWAP: usize = 140;
const ID_AUTOSAVE: usize = 141;
const ID_AUTOSTART: usize = 142;
const ID_OPEN_DIR: usize = 150;
const ID_OPEN_SETTINGS: usize = 151;
const ID_HOTKEYS: usize = 153;
const ID_LANG_AUTO: usize = 160;
const ID_LANG_TR: usize = 161;
const ID_LANG_EN: usize = 162;
const ID_RELOAD: usize = 152;
const ID_EXIT: usize = 199;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

struct App {
    hwnd: HWND,
    settings: Settings,
    icon: HICON,
    taskbar_created: u32,
}

/// Shortcuts caught by the keyboard hook: (mods, vk, id). The hook runs on its own thread so
/// that keystrokes system-wide are not delayed while the main thread captures and draws.
static HOOKED: Mutex<Vec<(u32, u32, i32)>> = Mutex::new(Vec::new());
static HOOK_TARGET: AtomicIsize = AtomicIsize::new(0);
static HOOK_DOWN: AtomicBool = AtomicBool::new(false);
/// HWND of the shortcuts window while it waits for a key; the hook forwards the next key to it.
static KEY_CAPTURE: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static APP: RefCell<App> = RefCell::new(App {
        hwnd: null_mut(),
        settings: Settings::default(),
        icon: null_mut(),
        taskbar_created: 0,
    });
}

/// For the shortcuts window: route the next keystroke to this window (null turns it off).
pub fn set_key_capture(hwnd: HWND) {
    KEY_CAPTURE.store(hwnd as isize, Ordering::SeqCst);
}

/// Saves the new settings and re-registers the global shortcuts.
pub fn apply_settings(new: Settings) {
    APP.with(|a| {
        let mut a = a.borrow_mut();
        a.settings = new;
        a.settings.save();
        lang::init(&a.settings.language);
    });
    register_hotkeys();
}

pub fn settings() -> Settings {
    APP.with(|a| a.borrow().settings.clone())
}

fn update_settings(f: impl FnOnce(&mut Settings)) {
    APP.with(|a| {
        let mut a = a.borrow_mut();
        f(&mut a.settings);
        a.settings.save();
    });
}

/// Captures from the command line without opening a window (for tools such as Claude Code).
///
///   SnapMark.exe --monitors
///   SnapMark.exe --capture [file.png] [--monitor N | --cursor]
///
/// Monitor numbers match the tray menu: 1 is the leftmost. Without a file the image goes to the
/// save folder under a timestamped name. The result is printed to stdout; exit code 0 is success.
/// Output is always English so that scripts can parse it.
fn cli(args: &[String]) -> i32 {
    let mons = capture::monitors();
    if args[0] == "--monitors" {
        for (i, m) in mons.iter().enumerate() {
            println!("{} {}x{} x={} y={} scale={}%{}", i + 1, m.rect.w, m.rect.h, m.rect.x, m.rect.y, m.dpi * 100 / 96, if m.primary { " primary" } else { "" });
        }
        return 0;
    }
    let mut area = capture::virtual_screen();
    let mut path: Option<std::path::PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--monitor" => {
                let n = args.get(i + 1).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                match mons.get(n.wrapping_sub(1)) {
                    Some(m) => area = m.rect,
                    None => {
                        eprintln!("error: no monitor {n} (valid: 1-{})", mons.len());
                        return 2;
                    }
                }
                i += 1;
            }
            "--cursor" => {
                let (cx, cy) = capture::cursor_pos();
                if let Some(m) = mons.iter().find(|m| m.rect.contains(cx, cy)) {
                    area = m.rect;
                }
            }
            "--all" => {}
            other if !other.starts_with("--") => path = Some(std::path::PathBuf::from(other)),
            other => {
                eprintln!("error: unknown option {other}");
                return 2;
            }
        }
        i += 1;
    }
    let path = path.unwrap_or_else(|| output::timestamped_path(&Settings::load().save_dir()));
    let Some(img) = capture::capture(area) else {
        eprintln!("error: could not capture the screen");
        return 1;
    };
    match output::save_png(&img, &path) {
        Ok(()) => {
            println!("{}", path.display());
            println!("{}x{}", img.w, img.h);
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 2 && (args[1] == "--capture" || args[1] == "--monitors") {
        std::process::exit(cli(&args[1..]));
    }
    if args.len() >= 4 && args[1] == "--demo" {
        // Development: regenerate the README screenshots from a sample background.
        lang::init("auto");
        if let Err(e) = overlay::demo(&args[2], &args[3], &Settings::default()) {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }
    if args.len() >= 3 && args[1] == "--settings-test" {
        lang::init("auto");
        settings_ui::render_test(&args[2]);
        return;
    }
    if args.len() >= 4 && args[1] == "--render-test" {
        lang::init("auto");
        overlay::render_test(&args[2], &args[3], &Settings::default());
        return;
    }

    unsafe {
        // --dev: for development tests, allows a second instance while one is already running.
        let dev = args.iter().any(|a| a == "--dev");
        CreateMutexW(null(), 0, wide("SnapMark_SingleInstance_Mutex").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS && !dev {
            return;
        }

        let hinst = GetModuleHandleW(null());
        let class = wide("SnapMarkMain");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = hinst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide("SnapMark").as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), hinst, null());
        if hwnd.is_null() {
            log("could not create the main window");
            return;
        }

        // Icon embedded in the exe (added by build.ps1, resource id 1); otherwise the drawn fallback.
        let small = GetSystemMetrics(SM_CXSMICON);
        let mut icon = LoadImageW(hinst, 1 as *const u16, IMAGE_ICON, small, small, LR_DEFAULTCOLOR) as HICON;
        if icon.is_null() {
            icon = make_icon();
        }
        let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        APP.with(|a| {
            let mut a = a.borrow_mut();
            a.hwnd = hwnd;
            a.icon = icon;
            a.taskbar_created = taskbar_created;
            a.settings = Settings::load();
            lang::init(&a.settings.language);
        });
        add_tray_icon();
        register_hotkeys();
        start_hook_thread();
        overlay::preload();

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Fallback tray icon (when the exe has no embedded icon): white selection corners on a blue square.
fn make_icon() -> HICON {
    const N: u32 = 32;
    let mut pm = tiny_skia::Pixmap::new(N, N).unwrap();
    let mut paint = tiny_skia::Paint::default();
    paint.anti_alias = true;
    // The buffer is used as BGRA, so red and blue are swapped.
    paint.set_color_rgba8(235, 120, 30, 255);
    let mut pb = tiny_skia::PathBuilder::new();
    let (a, b, r) = (1.0f32, 31.0f32, 7.0f32);
    pb.move_to(a + r, a);
    pb.line_to(b - r, a);
    pb.quad_to(b, a, b, a + r);
    pb.line_to(b, b - r);
    pb.quad_to(b, b, b - r, b);
    pb.line_to(a + r, b);
    pb.quad_to(a, b, a, b - r);
    pb.line_to(a, a + r);
    pb.quad_to(a, a, a + r, a);
    pb.close();
    if let Some(p) = pb.finish() {
        pm.fill_path(&p, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
    }
    paint.set_color_rgba8(255, 255, 255, 255);
    let mut pb = tiny_skia::PathBuilder::new();
    for (cx, cy, dx, dy) in [(8.0, 8.0, 1.0, 1.0), (24.0, 8.0, -1.0, 1.0), (8.0, 24.0, 1.0, -1.0), (24.0, 24.0, -1.0, -1.0f32)] {
        pb.move_to(cx + 6.0 * dx, cy);
        pb.line_to(cx, cy);
        pb.line_to(cx, cy + 6.0 * dy);
    }
    if let Some(p) = pb.finish() {
        let stroke = tiny_skia::Stroke { width: 3.0, ..Default::default() };
        pm.stroke_path(&p, &paint, &stroke, tiny_skia::Transform::identity(), None);
    }
    unsafe {
        let color = CreateBitmap(N as i32, N as i32, 1, 32, pm.data().as_ptr() as _);
        let mask_bits = vec![0u8; (N * N / 8) as usize];
        let mask = CreateBitmap(N as i32, N as i32, 1, 1, mask_bits.as_ptr() as _);
        let mut ii: ICONINFO = std::mem::zeroed();
        ii.fIcon = 1;
        ii.hbmColor = color;
        ii.hbmMask = mask;
        let icon = CreateIconIndirect(&ii);
        DeleteObject(color as _);
        DeleteObject(mask as _);
        icon
    }
}

fn tray_data() -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    APP.with(|a| {
        let a = a.borrow();
        nid.hWnd = a.hwnd;
        nid.hIcon = a.icon;
    });
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    let tip = wide(&format!("SnapMark {VERSION}"));
    nid.szTip[..tip.len()].copy_from_slice(&tip);
    nid
}

fn add_tray_icon() {
    let nid = tray_data();
    unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
}

/// Shows a balloon notification from the tray icon.
pub fn notify(title: &str, text: &str) {
    let mut nid = tray_data();
    nid.uFlags |= NIF_INFO;
    let t = wide(title);
    let n = t.len().min(nid.szInfoTitle.len() - 1);
    nid.szInfoTitle[..n].copy_from_slice(&t[..n]);
    let m = wide(text);
    let n = m.len().min(nid.szInfo.len() - 1);
    nid.szInfo[..n].copy_from_slice(&m[..n]);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
}

fn register_hotkeys() {
    let s = settings();
    let hwnd = APP.with(|a| a.borrow().hwnd);
    let mut hooked = Vec::new();
    let mut bad = Vec::new();
    unsafe {
        UnregisterHotKey(hwnd, HK_REGION);
        UnregisterHotKey(hwnd, HK_FULL);
        for (id, text) in [(HK_REGION, &s.hotkey_region), (HK_FULL, &s.hotkey_full)] {
            if text.trim().is_empty() {
                continue;
            }
            match settings::parse_hotkey(text) {
                Some((mods, vk)) => {
                    // On Windows 11 pressing PrtSc also opens the system Snipping Tool (seen in
                    // testing). Shortcuts that include PrtSc are therefore caught with the keyboard hook,
                    // which swallows the key; RegisterHotKey is enough for other keys.
                    if vk == 0x2C {
                        log(&format!("using keyboard hook: {text}"));
                        hooked.push((mods, vk, id));
                    } else if RegisterHotKey(hwnd, id, mods | 0x4000, vk) == 0 {
                        // 0x4000 = MOD_NOREPEAT
                        log(&format!("RegisterHotKey failed ({text}), falling back to the keyboard hook. error={}", GetLastError()));
                        hooked.push((mods, vk, id));
                    } else {
                        log(&format!("RegisterHotKey ok: {text}"));
                    }
                }
                None => bad.push(text.clone()),
            }
        }
    }
    HOOK_TARGET.store(hwnd as isize, Ordering::SeqCst);
    if let Ok(mut h) = HOOKED.lock() {
        *h = hooked;
    }
    if !bad.is_empty() {
        notify("SnapMark", &format!("{}: {}", tx("Shortcut not understood", "Kısayol anlaşılamadı"), bad.join(", ")));
    }
}

/// Installs the hook on a separate thread with its own message loop. The callback only checks
/// for a match and posts a message to the main window, so it always returns immediately.
fn start_hook_thread() {
    std::thread::spawn(|| unsafe {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), GetModuleHandleW(null()), 0);
        if hook.is_null() {
            log(&format!("could not install the keyboard hook. error={}", GetLastError()));
            return;
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {}
    });
}

fn key_down(vk: i32) -> bool {
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
            let msg = wparam as u32;
            let capture = KEY_CAPTURE.load(Ordering::SeqCst);
            if capture != 0 && (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN) {
                // Ctrl/Shift/Alt/Win alone are not shortcuts; let them through and forward the rest.
                let is_modifier = matches!(kb.vkCode, 0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C);
                if !is_modifier {
                    let mods = (if key_down(0x12) { settings::MOD_ALT } else { 0 })
                        | (if key_down(0x11) { settings::MOD_CONTROL } else { 0 })
                        | (if key_down(0x10) { settings::MOD_SHIFT } else { 0 })
                        | (if key_down(0x5B) || key_down(0x5C) { settings::MOD_WIN } else { 0 });
                    PostMessageW(capture as HWND, settings_ui::WM_KEY_CAPTURED, kb.vkCode as WPARAM, mods as LPARAM);
                    return 1;
                }
            }
            let hit = (|| {
                let hooked = HOOKED.try_lock().ok()?;
                if !hooked.iter().any(|h| h.1 == kb.vkCode) {
                    return None;
                }
                if msg == WM_KEYUP || msg == WM_SYSKEYUP {
                    HOOK_DOWN.store(false, Ordering::SeqCst);
                    return None;
                }
                let mods = (if key_down(0x12) { settings::MOD_ALT } else { 0 })
                    | (if key_down(0x11) { settings::MOD_CONTROL } else { 0 })
                    | (if key_down(0x10) { settings::MOD_SHIFT } else { 0 })
                    | (if key_down(0x5B) || key_down(0x5C) { settings::MOD_WIN } else { 0 });
                if std::env::var_os("SNAPMARK_DEBUG").is_some() {
                    log(&format!("hook: vk={:#x} mods={mods} flags={:#x}", kb.vkCode, kb.flags));
                }
                let id = hooked.iter().find(|h| h.1 == kb.vkCode && h.0 == mods).map(|h| h.2)?;
                Some((id, !HOOK_DOWN.swap(true, Ordering::SeqCst)))
            })();
            if let Some((id, first)) = hit {
                if first {
                    PostMessageW(HOOK_TARGET.load(Ordering::SeqCst) as HWND, WM_HOTKEY, id as WPARAM, 0);
                }
                return 1; // swallow the key so the Windows Snipping Tool does not open
            }
        }
        CallNextHookEx(null_mut(), code, wparam, lparam)
    }
}

fn autostart_enabled() -> bool {
    unsafe {
        let mut size = 0u32;
        RegGetValueW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), wide("SnapMark").as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), &mut size) == ERROR_SUCCESS
    }
}

fn set_autostart(on: bool) {
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let value = wide(&format!("\"{}\"", exe.display()));
            RegSetKeyValueW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), wide("SnapMark").as_ptr(), REG_SZ, value.as_ptr() as _, (value.len() * 2) as u32);
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), wide("SnapMark").as_ptr());
        }
    }
}

fn shell_open(path: &std::path::Path) {
    let p = wide(&path.display().to_string());
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), p.as_ptr(), null(), null(), SW_SHOWNORMAL as i32) };
}

fn show_menu(hwnd: HWND) {
    let s = settings();
    let mons = capture::monitors();
    unsafe {
        let menu = CreatePopupMenu();
        let scope = CreatePopupMenu();
        let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
        let add = |m: HMENU, flags: u32, id: usize, text: &str| {
            AppendMenuW(m, MF_STRING | flags, id, wide(text).as_ptr());
        };

        add(menu, MF_GRAYED, 0, &format!("SnapMark {VERSION}"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(menu, 0, ID_REGION, &format!("{}\t{}", tx("Capture region", "Bölge yakala"), s.hotkey_region));
        add(menu, 0, ID_FULL, &format!("{}\t{}", tx("Capture full screen", "Tam ekran yakala"), s.hotkey_full));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());

        add(scope, check(s.scope == "all"), ID_SCOPE_ALL, tx("All monitors", "Tüm monitörler"));
        add(scope, check(s.scope == "cursor"), ID_SCOPE_CURSOR, tx("Monitor under the cursor", "İmlecin olduğu monitör"));
        AppendMenuW(scope, MF_SEPARATOR, 0, null());
        for (i, m) in mons.iter().enumerate() {
            let label = format!(
                "{} {} ({}×{}{})",
                tx("Monitor", "Monitör"),
                i + 1,
                m.rect.w,
                m.rect.h,
                if m.primary { tx(", main display", ", ana ekran") } else { "" }
            );
            add(scope, check(s.scope == "monitor" && s.monitor_index == i + 1), ID_SCOPE_MON + i, &label);
        }
        AppendMenuW(menu, MF_POPUP, scope as usize, wide(tx("Capture area", "Yakalama alanı")).as_ptr());

        let swapped = s.hotkey_full.eq_ignore_ascii_case("PrintScreen");
        add(menu, check(swapped), ID_SWAP, tx("PrtSc captures the full screen directly", "PrtSc doğrudan tam ekranı çeksin"));
        add(menu, check(s.auto_save), ID_AUTOSAVE, tx("Also save to folder when copying", "Kopyalarken klasöre de kaydet"));
        add(menu, check(autostart_enabled()), ID_AUTOSTART, tx("Start with Windows", "Windows ile başlat"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(menu, 0, ID_OPEN_DIR, tx("Open save folder", "Kayıt klasörünü aç"));
        add(menu, 0, ID_HOTKEYS, tx("Shortcuts...", "Kısayollar..."));
        let language = CreatePopupMenu();
        let auto = !matches!(s.language.as_str(), "tr" | "en");
        add(language, check(auto), ID_LANG_AUTO, tx("Automatic (Windows language)", "Otomatik (Windows dili)"));
        add(language, check(s.language == "en"), ID_LANG_EN, "English");
        add(language, check(s.language == "tr"), ID_LANG_TR, "Türkçe");
        // Always shown in both languages so it can be found from either one.
        AppendMenuW(menu, MF_POPUP, language as usize, wide("Language / Dil").as_ptr());
        add(menu, 0, ID_OPEN_SETTINGS, tx("Open settings file", "Ayar dosyasını aç"));
        add(menu, 0, ID_RELOAD, tx("Reload settings", "Ayarları yeniden yükle"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(menu, 0, ID_EXIT, tx("Exit", "Çıkış"));

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
    }
}

fn on_command(hwnd: HWND, id: usize) {
    match id {
        ID_REGION => overlay::open(false, &settings()),
        ID_FULL => overlay::open(true, &settings()),
        ID_SCOPE_ALL => update_settings(|s| s.scope = "all".into()),
        ID_SCOPE_CURSOR => update_settings(|s| s.scope = "cursor".into()),
        ID_SWAP => {
            update_settings(|s| std::mem::swap(&mut s.hotkey_region, &mut s.hotkey_full));
            register_hotkeys();
        }
        ID_AUTOSAVE => update_settings(|s| s.auto_save = !s.auto_save),
        ID_AUTOSTART => set_autostart(!autostart_enabled()),
        ID_OPEN_DIR => {
            let dir = settings().save_dir();
            let _ = std::fs::create_dir_all(&dir);
            shell_open(&dir);
        }
        ID_HOTKEYS => settings_ui::open(),
        ID_LANG_AUTO | ID_LANG_TR | ID_LANG_EN => {
            let mut s = settings();
            s.language = match id {
                ID_LANG_TR => "tr",
                ID_LANG_EN => "en",
                _ => "auto",
            }
            .into();
            apply_settings(s);
            settings_ui::refresh();
        }
        ID_OPEN_SETTINGS => {
            settings().save();
            shell_open(&settings::settings_path());
        }
        ID_RELOAD => {
            let s = Settings::load();
            lang::init(&s.language);
            APP.with(|a| a.borrow_mut().settings = s);
            register_hotkeys();
            settings_ui::refresh();
            notify("SnapMark", tx("Settings reloaded.", "Ayarlar yeniden yüklendi."));
        }
        ID_EXIT => unsafe {
            DestroyWindow(hwnd);
        },
        n if (ID_SCOPE_MON..ID_SCOPE_MON + 16).contains(&n) => update_settings(|s| {
            s.scope = "monitor".into();
            s.monitor_index = n - ID_SCOPE_MON + 1;
        }),
        _ => {}
    }
}

/// Persists the last colour and thickness when the overlay closes.
pub fn remember_style(color: [u8; 3], thickness: f32) {
    update_settings(|s| {
        s.color = color;
        s.thickness = thickness;
    });
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_HOTKEY => {
                overlay::open(wparam as i32 == HK_FULL, &settings());
                0
            }
            WM_TRAY => {
                match lparam as u32 {
                    WM_LBUTTONUP => overlay::open(false, &settings()),
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                    _ => {}
                }
                0
            }
            WM_COMMAND => {
                on_command(hwnd, wparam & 0xFFFF);
                0
            }
            WM_DESTROY => {
                let nid = tray_data();
                Shell_NotifyIconW(NIM_DELETE, &nid);
                PostQuitMessage(0);
                0
            }
            _ => {
                let tc = APP.with(|a| a.try_borrow().map(|a| a.taskbar_created).unwrap_or(0));
                if tc != 0 && msg == tc {
                    add_tray_icon();
                    return 0;
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
    }
}
