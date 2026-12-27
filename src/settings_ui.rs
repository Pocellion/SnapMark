//! The shortcuts window. It uses the same drawing helpers as the overlay: the content is drawn
//! into a BGRA buffer and blitted to the window.
//!
//! Clicking a row puts the window into a "listening" state; the keyboard hook then swallows the
//! next keystroke (PrtSc included) and forwards it here as WM_KEY_CAPTURED.

use crate::capture::{self, Rect};
use crate::lang::tx;
use crate::output::wide;
use crate::overlay::{Fonts, draw_text, fill_rect, load_fonts, measure_text, paint, rounded_rect};
use crate::settings::{self, BINDINGS, Settings};
use std::cell::Cell;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use tiny_skia::{FillRule, PixmapMut, Transform};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// A key from the hook: wparam = virtual-key code, lparam = modifier flags.
pub const WM_KEY_CAPTURED: u32 = WM_APP + 2;

const WIDTH: f32 = 460.0;
const ROW_H: f32 = 30.0;
const PAD: f32 = 18.0;

const BG: [u8; 3] = [32, 33, 38];
const FIELD: [u8; 3] = [52, 54, 62];
const ACCENT: [u8; 3] = [70, 120, 220];
const TEXT: [u8; 3] = [236, 236, 238];
const MUTED: [u8; 3] = [150, 152, 160];
const WARN: [u8; 3] = [255, 170, 60];

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Key(usize),
    Reset,
    Close,
}

struct Ui {
    hwnd: HWND,
    scale: f32,
    w: i32,
    h: i32,
    buf: Vec<u8>,
    fonts: Rc<Fonts>,
    listening: Option<usize>,
    message: String,
}

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(null_mut()) };
    static CLASS_REGISTERED: Cell<bool> = const { Cell::new(false) };
}

/// Logical (unscaled) layout of the content: clickable items and total height.
struct Layout {
    items: Vec<(Rect, Item)>,
    headers: Vec<(f32, &'static str)>,
    labels: Vec<(f32, usize)>,
    note_y: f32,
    message_y: f32,
    height: f32,
}

fn layout(scale: f32) -> Layout {
    let px = |v: f32| (v * scale).round() as i32;
    let mut items = Vec::new();
    let mut headers = Vec::new();
    let mut labels = Vec::new();
    let mut y = 58.0;
    let mut last_global: Option<bool> = None;
    for (i, b) in BINDINGS.iter().enumerate() {
        if last_global != Some(b.2) {
            if last_global.is_some() {
                y += 10.0;
            }
            headers.push((y, if b.2 { tx("GLOBAL (works everywhere)", "GENEL (her yerde çalışır)") } else { tx("ON THE CAPTURE SCREEN", "YAKALAMA EKRANINDA") }));
            y += 24.0;
            last_global = Some(b.2);
        }
        labels.push((y, i));
        items.push((Rect { x: px(WIDTH - PAD - 180.0), y: px(y + 3.0), w: px(180.0), h: px(ROW_H - 6.0) }, Item::Key(i)));
        y += ROW_H;
    }
    y += 12.0;
    let note_y = y;
    y += 40.0;
    let message_y = y;
    y += 26.0;
    items.push((Rect { x: px(PAD), y: px(y), w: px(160.0), h: px(30.0) }, Item::Reset));
    items.push((Rect { x: px(WIDTH - PAD - 96.0), y: px(y), w: px(96.0), h: px(30.0) }, Item::Close));
    y += 30.0 + PAD;
    Layout { items, headers, labels, note_y, message_y, height: y }
}

pub fn open() {
    let existing = WINDOW.with(|w| w.get());
    if !existing.is_null() {
        unsafe {
            ShowWindow(existing, SW_RESTORE);
            SetForegroundWindow(existing);
        }
        return;
    }
    // The window opens on the monitor under the cursor, at that monitor's scale.
    let (cx, cy) = capture::cursor_pos();
    let mons = capture::monitors();
    let mon = mons.iter().find(|m| m.rect.contains(cx, cy)).or_else(|| mons.iter().find(|m| m.primary)).cloned();
    let (mrect, dpi) = mon.map(|m| (m.rect, m.dpi)).unwrap_or((capture::virtual_screen(), 96));
    let scale = dpi as f32 / 96.0;
    let w = (WIDTH * scale).round() as i32;
    let h = (layout(scale).height * scale).round() as i32;

    unsafe {
        let hinst = GetModuleHandleW(null());
        let class = wide("SnapMarkSettings");
        if !CLASS_REGISTERED.with(|c| c.replace(true)) {
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = hinst;
            wc.lpszClassName = class.as_ptr();
            wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            wc.hIcon = LoadIconW(hinst, 1 as *const u16);
            RegisterClassW(&wc);
        }
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut r = RECT { left: 0, top: 0, right: w, bottom: h };
        AdjustWindowRectExForDpi(&mut r, style, 0, 0, dpi);
        let (ww, wh) = (r.right - r.left, r.bottom - r.top);
        let x = mrect.x + (mrect.w - ww) / 2;
        let y = mrect.y + ((mrect.h - wh) / 2).max(0);
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide(tx("SnapMark - Shortcuts", "SnapMark - Kısayollar")).as_ptr(), style, x, y, ww, wh, null_mut(), null_mut(), hinst, null());
        if hwnd.is_null() {
            return;
        }
        let ui = Box::new(Ui {
            hwnd,
            scale,
            w,
            h,
            buf: vec![0u8; (w * h * 4) as usize],
            fonts: load_fonts(),
            listening: None,
            message: String::new(),
        });
        let ptr = Box::into_raw(ui);
        (*ptr).render();
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
        WINDOW.with(|c| c.set(hwnd));
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

/// Redraws the window if it is open (after a language change or a settings reload).
pub fn refresh() {
    let hwnd = WINDOW.with(|w| w.get());
    if hwnd.is_null() {
        return;
    }
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Ui;
        if !ptr.is_null() {
            (*ptr).render();
            SetWindowTextW(hwnd, wide(tx("SnapMark - Shortcuts", "SnapMark - Kısayollar")).as_ptr());
        }
    }
}

impl Ui {
    fn render(&mut self) {
        let s = crate::settings();
        let lay = layout(self.scale);
        let (bw, bh) = (self.w, self.h);
        let mut buf = std::mem::take(&mut self.buf);
        fill_rect(&mut buf, bw, bh, Rect { x: 0, y: 0, w: bw, h: bh }, BG, 255);

        // Boxes and buttons
        if let Some(mut pm) = PixmapMut::from_bytes(&mut buf, bw as u32, bh as u32) {
            for (r, item) in &lay.items {
                let color = match item {
                    Item::Key(i) if self.listening == Some(*i) => ACCENT,
                    Item::Close => ACCENT,
                    _ => FIELD,
                };
                if let Some(p) = rounded_rect(r.x as f32, r.y as f32, r.w as f32, r.h as f32, 5.0 * self.scale) {
                    pm.fill_path(&p, &paint(color, 255), FillRule::Winding, Transform::identity(), None);
                }
            }
        }

        let Some(font) = self.fonts.ui.as_ref() else {
            self.buf = buf;
            return;
        };
        let sc = self.scale;
        let text = |buf: &mut [u8], t: &str, x: f32, y: f32, size: f32, color: [u8; 3]| {
            draw_text(buf, bw, bh, font, t, x * sc, y * sc, size * sc, color);
        };
        text(&mut buf, tx("Shortcuts", "Kısayollar"), PAD, 14.0, 19.0, TEXT);
        text(&mut buf, &format!("SnapMark {}", crate::VERSION), WIDTH - PAD - 110.0, 20.0, 12.0, MUTED);
        for (y, title) in &lay.headers {
            text(&mut buf, title, PAD, *y, 11.5, MUTED);
        }
        for (y, i) in &lay.labels {
            text(&mut buf, settings::label(BINDINGS[*i].0), PAD, *y + 6.0, 14.0, TEXT);
        }
        text(&mut buf, tx("To change a shortcut, click its box and press the new key.", "Değiştirmek için kutuya tıklayıp yeni tuşa basın."), PAD, lay.note_y, 12.0, MUTED);
        text(&mut buf, tx("Esc: cancel   ·   Delete: remove the shortcut", "Esc: vazgeç   ·   Delete: kısayolu kaldır"), PAD, lay.note_y + 17.0, 12.0, MUTED);
        if !self.message.is_empty() {
            text(&mut buf, &self.message, PAD, lay.message_y, 12.5, WARN);
        }

        // Box and button labels, centred in the box
        for (r, item) in &lay.items {
            let (label, color) = match item {
                Item::Key(i) if self.listening == Some(*i) => (tx("Press a key…", "Bir tuşa basın…").to_string(), TEXT),
                Item::Key(i) => {
                    let k = s.key(BINDINGS[*i].0);
                    if k.is_empty() { (tx("(none)", "(yok)").to_string(), MUTED) } else { (k, TEXT) }
                }
                Item::Reset => (tx("Restore defaults", "Varsayılanlara dön").to_string(), TEXT),
                Item::Close => (tx("Close", "Kapat").to_string(), TEXT),
            };
            let size = 13.5 * sc;
            let (tw, th, _, _) = measure_text(font, &label, size);
            let x = r.x as f32 + (r.w as f32 - tw) / 2.0;
            let y = r.y as f32 + (r.h as f32 - th) / 2.0;
            draw_text(&mut buf, bw, bh, font, &label, x, y, size, color);
        }
        self.buf = buf;
        if !self.hwnd.is_null() {
            unsafe { InvalidateRect(self.hwnd, null(), 0) };
        }
    }

    fn stop_listening(&mut self) {
        if self.listening.take().is_some() {
            crate::set_key_capture(null_mut());
        }
    }

    fn click(&mut self, x: i32, y: i32) -> bool {
        let lay = layout(self.scale);
        let hit = lay.items.iter().find(|(r, _)| r.contains(x, y)).map(|(_, i)| *i);
        self.stop_listening();
        match hit {
            Some(Item::Key(i)) => {
                self.listening = Some(i);
                self.message.clear();
                crate::set_key_capture(self.hwnd);
            }
            Some(Item::Reset) => {
                let mut s = crate::settings();
                let d = Settings::default();
                for b in BINDINGS.iter() {
                    s.set_key(b.0, &d.key(b.0));
                }
                crate::apply_settings(s);
                self.message = tx("Shortcuts restored to defaults.", "Kısayollar varsayılanlara döndü.").into();
            }
            Some(Item::Close) => return true,
            None => {}
        }
        self.render();
        false
    }

    fn captured(&mut self, vk: u32, mods: u32) {
        let Some(i) = self.listening else { return };
        self.stop_listening();
        let (id, _, global) = BINDINGS[i];
        let name = settings::label(id);
        if vk == 0x1B && mods == 0 {
            self.message.clear();
        } else if (vk == 0x2E || vk == 0x08) && mods == 0 {
            let mut s = crate::settings();
            s.set_key(id, "");
            crate::apply_settings(s);
            self.message = tx("Shortcut for \"{}\" removed.", "\"{}\" kısayolu kaldırıldı.").replace("{}", name);
        } else if let Some(text) = settings::format_hotkey(mods, vk) {
            let plain = matches!(vk, 0x30..=0x39 | 0x41..=0x5A | 0x20 | 0x09 | 0x2E);
            let weak = mods & !settings::MOD_SHIFT == 0;
            if global && plain && weak {
                // A global shortcut swallows the key in every app; a plain letter would break typing.
                self.message = tx("A global shortcut needs Ctrl, Alt or Win.", "Genel kısayolda Ctrl, Alt ya da Win gerekir.").into();
            } else if !global && mods & settings::MOD_WIN != 0 {
                self.message = tx("The Win key cannot be used on the capture screen.", "Yakalama ekranında Win tuşu kullanılamaz.").into();
            } else {
                let mut s = crate::settings();
                // If another action in the same group has this key, remove it there.
                let mut moved = None;
                for b in BINDINGS.iter().filter(|b| b.2 == global && b.0 != id) {
                    if s.key(b.0).eq_ignore_ascii_case(&text) {
                        s.set_key(b.0, "");
                        moved = Some(settings::label(b.0));
                    }
                }
                s.set_key(id, &text);
                crate::apply_settings(s);
                self.message = match moved {
                    Some(other) => tx("{0} is now \"{1}\"; \"{2}\" has no shortcut.", "{0} artık \"{1}\" için; \"{2}\" kısayolsuz kaldı.").replace("{0}", &text).replace("{1}", name).replace("{2}", other),
                    None => String::new(),
                };
            }
        } else {
            self.message = tx("This key is not supported as a shortcut.", "Bu tuş kısayol olarak desteklenmiyor.").into();
        }
        self.render();
    }

    fn paint(&self) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(self.hwnd, &mut ps);
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = self.w;
            bi.bmiHeader.biHeight = -self.h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            SetDIBitsToDevice(hdc, 0, 0, self.w as u32, self.h as u32, 0, 0, 0, self.h as u32, self.buf.as_ptr() as _, &bi, DIB_RGB_COLORS);
            EndPaint(self.hwnd, &ps);
        }
    }
}

/// Development test: draws the settings screen to a PNG without opening a window.
pub fn render_test(path: &str) {
    let scale = 1.0;
    let w = WIDTH as i32;
    let h = layout(scale).height.round() as i32;
    let mut ui = Ui { hwnd: null_mut(), scale, w, h, buf: vec![0u8; (w * h * 4) as usize], fonts: load_fonts(), listening: Some(2), message: tx("Shortcut for \"{}\" removed.", "\"{}\" kısayolu kaldırıldı.").replace("{}", settings::label("save")) };
    ui.render();
    let img = capture::Image { w, h, data: ui.buf.clone() };
    let _ = crate::output::save_png(&img, std::path::Path::new(path));
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Ui;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ui = &mut *ptr;
        let mut close = false;
        match msg {
            WM_PAINT => ui.paint(),
            WM_ERASEBKGND => return 1,
            WM_LBUTTONDOWN => {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                close = ui.click(x, y);
            }
            WM_KEY_CAPTURED => ui.captured(wparam as u32, lparam as u32),
            WM_KEYDOWN if wparam == 0x1B && ui.listening.is_none() => close = true,
            WM_ACTIVATE if wparam & 0xFFFF == 0 => {
                // The window went to the background: stop listening so the hook does not swallow keys.
                if ui.listening.is_some() {
                    ui.stop_listening();
                    ui.render();
                }
            }
            WM_CLOSE => close = true,
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        if close {
            ui.stop_listening();
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            WINDOW.with(|c| c.set(null_mut()));
            DestroyWindow(hwnd);
        }
        0
    }
}
