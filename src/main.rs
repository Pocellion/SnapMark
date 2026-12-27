#![windows_subsystem = "windows"]

mod capture;
mod output;
mod overlay;
mod settings;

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

const WM_TRAY: u32 = WM_APP + 1;
const HK_REGION: i32 = 1;
const HK_FULL: i32 = 2;

const ID_REGION: usize = 100;
const ID_FULL: usize = 101;
const ID_SCOPE_ALL: usize = 110;
const ID_SCOPE_CURSOR: usize = 111;
const ID_SCOPE_MON: usize = 120; // + monitör sırası (0 tabanlı)
const ID_SWAP: usize = 140;
const ID_AUTOSAVE: usize = 141;
const ID_AUTOSTART: usize = 142;
const ID_OPEN_DIR: usize = 150;
const ID_OPEN_SETTINGS: usize = 151;
const ID_RELOAD: usize = 152;
const ID_EXIT: usize = 199;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

struct App {
    hwnd: HWND,
    settings: Settings,
    icon: HICON,
    taskbar_created: u32,
}

/// Klavye kancasıyla yakalanan kısayollar: (mods, vk, id). Kanca kendi iş parçacığında çalışır;
/// ana iş parçacığı yakalama ve çizimle meşgulken sistemdeki tuş basışları gecikmesin diye.
static HOOKED: Mutex<Vec<(u32, u32, i32)>> = Mutex::new(Vec::new());
static HOOK_TARGET: AtomicIsize = AtomicIsize::new(0);
static HOOK_DOWN: AtomicBool = AtomicBool::new(false);

thread_local! {
    static APP: RefCell<App> = RefCell::new(App {
        hwnd: null_mut(),
        settings: Settings::default(),
        icon: null_mut(),
        taskbar_created: 0,
    });
}

fn settings() -> Settings {
    APP.with(|a| a.borrow().settings.clone())
}

fn update_settings(f: impl FnOnce(&mut Settings)) {
    APP.with(|a| {
        let mut a = a.borrow_mut();
        f(&mut a.settings);
        a.settings.save();
    });
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--capture-test" {
        // Geliştirme testi: sanal masaüstünü PNG'ye yazar, monitörleri loglar.
        let vs = capture::virtual_screen();
        log(&format!("capture-test virtual={vs:?} monitors={:?}", capture::monitors()));
        match capture::capture(vs) {
            Some(img) => {
                let r = output::save_png(&img, std::path::Path::new(&args[2]));
                log(&format!("capture-test {}x{} -> {:?}", img.w, img.h, r));
            }
            None => log("capture-test: yakalama basarisiz"),
        }
        return;
    }

    if args.len() >= 4 && args[1] == "--render-test" {
        overlay::render_test(&args[2], &args[3], &Settings::default());
        return;
    }

    unsafe {
        CreateMutexW(null(), 0, wide("SnapMark_SingleInstance_Mutex").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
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
            log("ana pencere olusturulamadi");
            return;
        }

        // Exe'ye gömülü simge (build.ps1 ekler, kaynak kimliği 1); yoksa çizilen yedek simge.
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

/// Yedek tray simgesi (exe'ye simge gömülmemişse): mavi kare içinde beyaz seçim köşeleri.
fn make_icon() -> HICON {
    const N: u32 = 32;
    let mut pm = tiny_skia::Pixmap::new(N, N).unwrap();
    let mut paint = tiny_skia::Paint::default();
    paint.anti_alias = true;
    // Tamponu BGRA olarak kullanıyoruz: kırmızı ile mavi yer değiştirir.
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
    let tip = wide("SnapMark");
    nid.szTip[..tip.len()].copy_from_slice(&tip);
    nid
}

fn add_tray_icon() {
    let nid = tray_data();
    unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
}

/// Tray simgesinden balon bildirimi gösterir.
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
                    // Windows 11'de PrtSc basılınca sistemin kendi Ekran Alıntısı Aracı da açılıyor
                    // (testte gözlendi). PrtSc içeren kısayolları bu yüzden klavye kancasıyla yakalayıp
                    // tuşu yutuyoruz; diğer tuşlarda RegisterHotKey yeterli.
                    if vk == 0x2C {
                        log(&format!("klavye kancasi kullaniliyor: {text}"));
                        hooked.push((mods, vk, id));
                    } else if RegisterHotKey(hwnd, id, mods | 0x4000, vk) == 0 {
                        // 0x4000 = MOD_NOREPEAT
                        log(&format!("RegisterHotKey basarisiz ({text}), klavye kancasina geciliyor. hata={}", GetLastError()));
                        hooked.push((mods, vk, id));
                    } else {
                        log(&format!("RegisterHotKey tamam: {text}"));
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
        notify("SnapMark", &format!("Kısayol anlaşılamadı: {}", bad.join(", ")));
    }
}

/// Kancayı kendi mesaj döngüsü olan ayrı bir iş parçacığına kurar. Geri çağrım yalnızca
/// eşleşmeye bakıp ana pencereye mesaj postalar, bu yüzden her zaman anında döner.
fn start_hook_thread() {
    std::thread::spawn(|| unsafe {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), GetModuleHandleW(null()), 0);
        if hook.is_null() {
            log(&format!("klavye kancasi kurulamadi. hata={}", GetLastError()));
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
                    log(&format!("kanca: vk={:#x} mods={mods} flags={:#x}", kb.vkCode, kb.flags));
                }
                let id = hooked.iter().find(|h| h.1 == kb.vkCode && h.0 == mods).map(|h| h.2)?;
                Some((id, !HOOK_DOWN.swap(true, Ordering::SeqCst)))
            })();
            if let Some((id, first)) = hit {
                if first {
                    PostMessageW(HOOK_TARGET.load(Ordering::SeqCst) as HWND, WM_HOTKEY, id as WPARAM, 0);
                }
                return 1; // tuşu yut: Windows'un kendi ekran alıntısı açılmasın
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

        add(menu, 0, ID_REGION, &format!("Bölge yakala\t{}", s.hotkey_region));
        add(menu, 0, ID_FULL, &format!("Tam ekran yakala\t{}", s.hotkey_full));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());

        add(scope, check(s.scope == "all"), ID_SCOPE_ALL, "Tüm monitörler");
        add(scope, check(s.scope == "cursor"), ID_SCOPE_CURSOR, "İmlecin olduğu monitör");
        AppendMenuW(scope, MF_SEPARATOR, 0, null());
        for (i, m) in mons.iter().enumerate() {
            let label = format!(
                "Monitör {} ({}×{}{})",
                i + 1,
                m.rect.w,
                m.rect.h,
                if m.primary { ", ana ekran" } else { "" }
            );
            add(scope, check(s.scope == "monitor" && s.monitor_index == i + 1), ID_SCOPE_MON + i, &label);
        }
        AppendMenuW(menu, MF_POPUP, scope as usize, wide("Yakalama alanı").as_ptr());

        let swapped = s.hotkey_full.eq_ignore_ascii_case("PrintScreen");
        add(menu, check(swapped), ID_SWAP, "PrtSc doğrudan tam ekranı çeksin");
        add(menu, check(s.auto_save), ID_AUTOSAVE, "Kopyalarken klasöre de kaydet");
        add(menu, check(autostart_enabled()), ID_AUTOSTART, "Windows ile başlat");
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(menu, 0, ID_OPEN_DIR, "Kayıt klasörünü aç");
        add(menu, 0, ID_OPEN_SETTINGS, "Ayar dosyasını aç (kısayollar)");
        add(menu, 0, ID_RELOAD, "Ayarları yeniden yükle");
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(menu, 0, ID_EXIT, "Çıkış");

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
        ID_OPEN_SETTINGS => {
            settings().save();
            shell_open(&settings::settings_path());
        }
        ID_RELOAD => {
            let s = Settings::load();
            APP.with(|a| a.borrow_mut().settings = s);
            register_hotkeys();
            notify("SnapMark", "Ayarlar yeniden yüklendi.");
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

/// Overlay kapanırken son renk ve kalınlığı kalıcı yapar.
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
