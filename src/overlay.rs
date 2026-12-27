//! The capture overlay: region selection, annotation tools and output (clipboard / PNG /
//! file path) on top of a frozen screenshot.
//!
//! Coordinate rule: everything in this file is in "window coordinates", where the top-left
//! corner of the captured area is (0,0). The only conversion from virtual-desktop coordinates
//! happens in `build`, where monitor rectangles are shifted by the area origin.

use crate::capture::{self, Image, Monitor, Rect};
use crate::lang::tx;
use crate::output::{self, wide};
use crate::settings::{self, Settings, log};
use fontdue::Font;
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, PixmapMut, Stroke, Transform};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const PALETTE: [[u8; 3]; 6] = [[230, 30, 40], [255, 190, 0], [40, 170, 70], [30, 120, 235], [20, 20, 20], [255, 255, 255]];
const THICKNESSES: [f32; 4] = [2.0, 3.0, 5.0, 8.0];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tool {
    None,
    Pen,
    Line,
    Arrow,
    Rect,
    Marker,
    Text,
    Number,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Btn {
    Tool(Tool),
    Color(usize),
    Thickness,
    Undo,
    Redo,
    CopyPath,
    Save,
    Copy,
    Close,
}

#[derive(Clone)]
enum Shape {
    Pen { pts: Vec<(f32, f32)>, color: [u8; 3], width: f32 },
    Marker { pts: Vec<(f32, f32)>, color: [u8; 3], width: f32 },
    Line { a: (f32, f32), b: (f32, f32), color: [u8; 3], width: f32 },
    Arrow { a: (f32, f32), b: (f32, f32), color: [u8; 3], width: f32 },
    Rect { a: (f32, f32), b: (f32, f32), color: [u8; 3], width: f32 },
    Text { x: f32, y: f32, text: String, color: [u8; 3], size: f32 },
    /// Number stamp: n inside a circle of radius r centred on (x, y).
    Number { x: f32, y: f32, n: u32, color: [u8; 3], r: f32 },
}

enum Drag {
    None,
    NewSel { ax: i32, ay: i32 },
    MoveSel { dx: i32, dy: i32 },
    Resize { handle: u8, orig: Rect },
    Draw,
    MoveBar { dx: i32, dy: i32 },
}

struct TextEdit {
    x: f32,
    y: f32,
    text: String,
    size: f32,
}

pub(crate) struct Fonts {
    pub(crate) ui: Option<Font>,
    pub(crate) icons: Option<Font>,
}

struct Overlay {
    hwnd: HWND,
    w: i32,
    h: i32,
    base: Image,
    dimmed: Vec<u8>,
    frame: Vec<u8>,
    monitors: Vec<Monitor>,
    fonts: Rc<Fonts>,
    sel: Option<Rect>,
    drag: Drag,
    tool: Tool,
    color: [u8; 3],
    thickness: f32,
    shapes: Vec<Shape>,
    redo: Vec<Shape>,
    current: Option<Shape>,
    text_edit: Option<TextEdit>,
    pending_surrogate: Option<u16>,
    mouse: (i32, i32),
    hover: Option<Btn>,
    /// After a thickness change, the px label at the cursor is shown until this instant.
    hint_until: Option<std::time::Instant>,
    /// Top-left corner of the toolbar if the user dragged it; otherwise it is placed automatically.
    bar_pos: Option<(i32, i32)>,
    /// The point that decides which monitor the toolbar uses when it has to sit inside the selection.
    bar_anchor: (i32, i32),
    /// Shortcuts from the settings: (modifier flags, key code, action id).
    binds: Vec<(u32, u32, &'static str)>,
    keys: Settings,
    auto_save: bool,
    save_dir: std::path::PathBuf,
    closing: bool,
}

thread_local! {
    static OPEN: Cell<bool> = const { Cell::new(false) };
    static FONTS: RefCell<Option<Rc<Fonts>>> = const { RefCell::new(None) };
    static CLASS_REGISTERED: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn load_fonts() -> Rc<Fonts> {
    FONTS.with(|f| {
        if let Some(fonts) = f.borrow().as_ref() {
            return fonts.clone();
        }
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let load = |names: &[&str]| -> Option<Font> {
            for n in names {
                if let Ok(bytes) = std::fs::read(format!("{windir}\\Fonts\\{n}")) {
                    if let Ok(font) = Font::from_bytes(bytes, fontdue::FontSettings::default()) {
                        return Some(font);
                    }
                }
            }
            None
        };
        let fonts = Rc::new(Fonts {
            ui: load(&["segoeui.ttf", "arial.ttf", "tahoma.ttf"]),
            icons: load(&["segmdl2.ttf", "SegoeIcons.ttf"]),
        });
        *f.borrow_mut() = Some(fonts.clone());
        fonts
    })
}

/// Loads the fonts up front so the first capture is not delayed.
pub fn preload() {
    load_fonts();
}

fn build(full: bool, s: &Settings) -> Option<(Box<Overlay>, Rect)> {
    let all = capture::monitors();
    let vs = capture::virtual_screen();
    let area = match s.scope.as_str() {
        "cursor" => {
            let (cx, cy) = capture::cursor_pos();
            all.iter().find(|m| m.rect.contains(cx, cy)).map(|m| m.rect).unwrap_or(vs)
        }
        "monitor" => all.get(s.monitor_index.saturating_sub(1)).map(|m| m.rect).unwrap_or(vs),
        _ => vs,
    };
    let Some(base) = capture::capture(area) else {
        log("capture failed");
        return None;
    };
    let (cx, cy) = capture::cursor_pos();
    let monitors: Vec<Monitor> = all
        .into_iter()
        .map(|mut m| {
            m.rect.x -= area.x;
            m.rect.y -= area.y;
            m
        })
        .collect();
    Some((assemble(base, monitors, (cx - area.x, cy - area.y), full, s), area))
}

/// Builds the overlay state for a base image. `monitors` are in window coordinates.
fn assemble(base: Image, monitors: Vec<Monitor>, anchor: (i32, i32), full: bool, s: &Settings) -> Box<Overlay> {
    let area = Rect { x: 0, y: 0, w: base.w, h: base.h };
    let dimmed: Vec<u8> = base.data.iter().map(|&c| (c as u16 * 115 / 255) as u8).collect();
    let frame = dimmed.clone();
    Box::new(Overlay {
        hwnd: null_mut(),
        w: area.w,
        h: area.h,
        base,
        dimmed,
        frame,
        monitors,
        fonts: load_fonts(),
        sel: if full { Some(Rect { x: 0, y: 0, w: area.w, h: area.h }) } else { None },
        drag: Drag::None,
        tool: Tool::None,
        color: s.color,
        thickness: s.thickness.clamp(1.0, 12.0),
        shapes: Vec::new(),
        redo: Vec::new(),
        current: None,
        text_edit: None,
        pending_surrogate: None,
        mouse: (-1, -1),
        hover: None,
        hint_until: None,
        bar_pos: None,
        bar_anchor: anchor,
        binds: settings::BINDINGS
            .iter()
            .filter(|b| !b.2)
            .filter_map(|b| settings::parse_hotkey(&s.key(b.0)).map(|(m, v)| (m, v, b.0)))
            .collect(),
        keys: s.clone(),
        auto_save: s.auto_save,
        save_dir: s.save_dir(),
        closing: false,
    })
}

/// Produces the README screenshots: loads a sample background PNG instead of capturing the
/// screen, annotates it and writes `overlay.png` (the capture screen) and `result.png` (the
/// output image) into `out_dir`. The annotation coordinates match docs/demo-base.png.
pub fn demo(base_path: &str, out_dir: &str, s: &Settings) -> Result<(), String> {
    let file = std::fs::File::open(base_path).map_err(|e| e.to_string())?;
    let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().map_err(|e| e.to_string())?;
    let size = reader.output_buffer_size().ok_or("image too large")?;
    let mut buf = vec![0u8; size];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err("the background must be an 8-bit RGBA PNG".into());
    }
    buf.truncate(info.buffer_size());
    for px in buf.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
    let base = Image { w: info.width as i32, h: info.height as i32, data: buf };
    let monitors = vec![Monitor { rect: Rect { x: 0, y: 0, w: base.w, h: base.h }, dpi: 96, primary: true }];
    let mut o = assemble(base, monitors, (640, 300), false, s);

    let [red, yellow, _, blue, ..] = PALETTE;
    let sel = Rect { x: 216, y: 52, w: 1056, h: 520 };
    o.sel = Some(sel);
    o.shapes = vec![
        Shape::Marker { pts: vec![(852.0, 374.0), (1244.0, 374.0)], color: yellow, width: 32.0 },
        Shape::Rect { a: (928.0, 120.0), b: (1256.0, 220.0), color: red, width: 3.0 },
        Shape::Number { x: 928.0, y: 120.0, n: 1, color: red, r: 13.5 },
        Shape::Number { x: 1040.0, y: 62.0, n: 2, color: red, r: 13.5 },
        Shape::Arrow { a: (660.0, 300.0), b: (548.0, 330.0), color: blue, width: 4.0 },
        Shape::Number { x: 674.0, y: 296.0, n: 3, color: blue, r: 13.5 },
        Shape::Text { x: 696.0, y: 281.0, text: "Peak day".into(), color: blue, size: 22.0 },
    ];
    o.color = red;
    o.tool = Tool::Number;
    o.hover = Some(Btn::Copy);
    o.mouse = (1230, 600);
    o.render();
    let dir = std::path::Path::new(out_dir);
    output::save_png(&Image { w: o.w, h: o.h, data: o.frame.clone() }, &dir.join("overlay.png"))?;
    output::save_png(&o.compose(sel, false), &dir.join("result.png"))
}

/// Development test: without opening a window, draws a frame with a sample selection and one
/// shape per tool, then writes both the screen frame and the output image to PNG files.
pub fn render_test(frame_path: &str, out_path: &str, s: &Settings) {
    let Some((mut o, _)) = build(false, s) else { return };
    let (w, h) = (o.w as f32, o.h as f32);
    let full = std::env::var_os("SNAPMARK_TEST_FULL").is_some();
    let sel = if full { o.bounds() } else { Rect { x: (w * 0.55) as i32, y: (h * 0.2) as i32, w: 760, h: 420 } };
    let (x, y) = if full { (w * 0.55, h * 0.2) } else { (sel.x as f32, sel.y as f32) };
    o.sel = Some(sel);
    o.bar_anchor = ((w * 0.75) as i32, (h * 0.5) as i32);
    let c = PALETTE;
    o.shapes = vec![
        Shape::Pen { pts: (0..60).map(|i| (x + 40.0 + i as f32 * 3.0, y + 60.0 + (i as f32 * 0.3).sin() * 20.0)).collect(), color: c[0], width: 3.0 },
        Shape::Line { a: (x + 40.0, y + 120.0), b: (x + 300.0, y + 150.0), color: c[3], width: 3.0 },
        Shape::Arrow { a: (x + 60.0, y + 330.0), b: (x + 300.0, y + 200.0), color: c[0], width: 5.0 },
        Shape::Rect { a: (x + 360.0, y + 50.0), b: (x + 700.0, y + 180.0), color: c[2], width: 3.0 },
        Shape::Marker { pts: vec![(x + 360.0, y + 240.0), (x + 700.0, y + 240.0)], color: marker_color(c[1]), width: 21.0 },
        Shape::Text { x: x + 360.0, y: y + 280.0, text: "ğüşıöç ĞÜŞİÖÇ\nsecond line".into(), color: c[0], size: 22.0 },
    ];
    o.shapes.push(Shape::Number { x: x + 420.0, y: y + 110.0, n: 1, color: c[0], r: 13.5 });
    o.shapes.push(Shape::Number { x: x + 520.0, y: y + 110.0, n: 2, color: c[1], r: 13.5 });
    o.shapes.push(Shape::Number { x: x + 620.0, y: y + 110.0, n: 12, color: c[3], r: 21.0 });
    o.tool = Tool::Arrow;
    o.hover = Some(Btn::Copy);
    o.mouse = (x as i32 + 560, y as i32 + 330);
    o.thickness = 8.0;
    o.hint_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
    o.render();
    let frame = Image { w: o.w, h: o.h, data: o.frame.clone() };
    log(&format!("render-test frame -> {:?}", output::save_png(&frame, std::path::Path::new(frame_path))));
    o.text_edit = None;
    let out = o.compose(sel, false);
    log(&format!("render-test out -> {:?}", output::save_png(&out, std::path::Path::new(out_path))));
}

pub fn open(full: bool, s: &Settings) {
    if OPEN.with(|o| o.get()) {
        return;
    }
    let Some((overlay, area)) = build(full, s) else { return };

    unsafe {
        let hinst = GetModuleHandleW(null());
        let class = wide("SnapMarkOverlay");
        if !CLASS_REGISTERED.with(|c| c.replace(true)) {
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = hinst;
            wc.lpszClassName = class.as_ptr();
            wc.hCursor = LoadCursorW(null_mut(), IDC_CROSS);
            RegisterClassW(&wc);
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("SnapMark").as_ptr(),
            WS_POPUP,
            area.x,
            area.y,
            area.w,
            area.h,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        if hwnd.is_null() {
            log("could not create the overlay window");
            return;
        }
        let ptr = Box::into_raw(overlay);
        (*ptr).hwnd = hwnd;
        (*ptr).render();
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
        OPEN.with(|o| o.set(true));
        ShowWindow(hwnd, SW_SHOW);
        take_focus(hwnd);
    }
}

/// Brings the overlay to the front and takes keyboard focus. When the shortcut comes from the
/// keyboard hook (especially if a key such as Ctrl went to the foreground app), Windows can
/// refuse a plain SetForegroundWindow call, and Esc/Enter then never reach the overlay. We first
/// attach to the foreground window's input queue, and failing that send an empty keystroke and retry.
unsafe fn take_focus(hwnd: HWND) {
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::keybd_event;
    unsafe {
        SetForegroundWindow(hwnd);
        if GetForegroundWindow() != hwnd {
            let fg = GetForegroundWindow();
            let other = GetWindowThreadProcessId(fg, null_mut());
            let me = GetCurrentThreadId();
            if other != 0 && other != me && AttachThreadInput(me, other, 1) != 0 {
                BringWindowToTop(hwnd);
                SetForegroundWindow(hwnd);
                AttachThreadInput(me, other, 0);
            }
        }
        if GetForegroundWindow() != hwnd {
            // 0xFF is a virtual-key code assigned to no key: it only grants the "we received the last input" right.
            keybd_event(0xFF, 0, 0, 0);
            keybd_event(0xFF, 0, 2, 0);
            SetForegroundWindow(hwnd);
        }
        if GetForegroundWindow() != hwnd {
            log("the overlay could not take keyboard focus");
        }
        SetFocus(hwnd);
    }
}

// ---------------------------------------------------------------------------
// Pixel helpers (BGRA buffer)
// ---------------------------------------------------------------------------

pub(crate) fn fill_rect(buf: &mut [u8], bw: i32, bh: i32, r: Rect, rgb: [u8; 3], alpha: u8) {
    let x0 = r.x.max(0);
    let y0 = r.y.max(0);
    let x1 = r.right().min(bw);
    let y1 = r.bottom().min(bh);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let a = alpha as u32;
    for y in y0..y1 {
        let row = &mut buf[(y * bw + x0) as usize * 4..(y * bw + x1) as usize * 4];
        for px in row.chunks_exact_mut(4) {
            px[0] = ((rgb[2] as u32 * a + px[0] as u32 * (255 - a)) / 255) as u8;
            px[1] = ((rgb[1] as u32 * a + px[1] as u32 * (255 - a)) / 255) as u8;
            px[2] = ((rgb[0] as u32 * a + px[2] as u32 * (255 - a)) / 255) as u8;
            px[3] = 255;
        }
    }
}

fn frame_rect(buf: &mut [u8], bw: i32, bh: i32, r: Rect, t: i32, rgb: [u8; 3]) {
    fill_rect(buf, bw, bh, Rect { x: r.x, y: r.y, w: r.w, h: t }, rgb, 255);
    fill_rect(buf, bw, bh, Rect { x: r.x, y: r.bottom() - t, w: r.w, h: t }, rgb, 255);
    fill_rect(buf, bw, bh, Rect { x: r.x, y: r.y, w: t, h: r.h }, rgb, 255);
    fill_rect(buf, bw, bh, Rect { x: r.right() - t, y: r.y, w: t, h: r.h }, rgb, 255);
}

fn blit_glyph(buf: &mut [u8], bw: i32, bh: i32, gx: i32, gy: i32, gw: usize, gh: usize, cov: &[u8], rgb: [u8; 3]) {
    for row in 0..gh as i32 {
        let y = gy + row;
        if y < 0 || y >= bh {
            continue;
        }
        for col in 0..gw as i32 {
            let x = gx + col;
            if x < 0 || x >= bw {
                continue;
            }
            let a = cov[row as usize * gw + col as usize] as u32;
            if a == 0 {
                continue;
            }
            let i = (y * bw + x) as usize * 4;
            buf[i] = ((rgb[2] as u32 * a + buf[i] as u32 * (255 - a)) / 255) as u8;
            buf[i + 1] = ((rgb[1] as u32 * a + buf[i + 1] as u32 * (255 - a)) / 255) as u8;
            buf[i + 2] = ((rgb[0] as u32 * a + buf[i + 2] as u32 * (255 - a)) / 255) as u8;
            buf[i + 3] = 255;
        }
    }
}

fn line_metrics(font: &Font, size: f32) -> (f32, f32) {
    match font.horizontal_line_metrics(size) {
        Some(m) => (m.ascent, m.new_line_size),
        None => (size * 0.8, size * 1.25),
    }
}

/// (x, y) is the top-left corner of the text. '\n' starts a new line.
pub(crate) fn draw_text(buf: &mut [u8], bw: i32, bh: i32, font: &Font, text: &str, x: f32, y: f32, size: f32, rgb: [u8; 3]) {
    let (ascent, line_h) = line_metrics(font, size);
    let mut pen_x = x;
    let mut baseline = y + ascent;
    for ch in text.chars() {
        if ch == '\n' {
            pen_x = x;
            baseline += line_h;
            continue;
        }
        let (m, cov) = font.rasterize(ch, size);
        let gx = (pen_x + m.xmin as f32).round() as i32;
        let gy = (baseline - m.height as f32 - m.ymin as f32).round() as i32;
        blit_glyph(buf, bw, bh, gx, gy, m.width, m.height, &cov, rgb);
        pen_x += m.advance_width;
    }
}

/// Width and height of the text, plus the end x and top y of its last line (for the caret).
pub(crate) fn measure_text(font: &Font, text: &str, size: f32) -> (f32, f32, f32, f32) {
    let (_, line_h) = line_metrics(font, size);
    let mut max_w = 0f32;
    let mut cur = 0f32;
    let mut lines = 1;
    for ch in text.chars() {
        if ch == '\n' {
            max_w = max_w.max(cur);
            cur = 0.0;
            lines += 1;
        } else {
            cur += font.metrics(ch, size).advance_width;
        }
    }
    max_w = max_w.max(cur);
    (max_w, lines as f32 * line_h, cur, (lines - 1) as f32 * line_h)
}

/// tiny-skia assumes an RGBA buffer; ours is BGRA, so red and blue are swapped.
pub(crate) fn paint(rgb: [u8; 3], alpha: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(rgb[2], rgb[1], rgb[0], alpha);
    p.anti_alias = true;
    p
}

pub(crate) fn round_stroke(width: f32) -> Stroke {
    Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }
}

pub(crate) fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

fn poly_path(pts: &[(f32, f32)]) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    let first = pts.first()?;
    pb.move_to(first.0, first.1);
    if pts.len() == 1 {
        pb.line_to(first.0 + 0.01, first.1 + 0.01);
    }
    for p in &pts[1..] {
        pb.line_to(p.0, p.1);
    }
    pb.finish()
}

fn draw_arrow(pm: &mut PixmapMut, a: (f32, f32), b: (f32, f32), p: &Paint, width: f32, tf: Transform) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let head = (width * 4.5).max(10.0).min(len);
    let half = head * 0.42;
    let base = (b.0 - ux * head, b.1 - uy * head);
    if let Some(path) = poly_path(&[a, (b.0 - ux * head * 0.8, b.1 - uy * head * 0.8)]) {
        pm.stroke_path(&path, p, &round_stroke(width), tf, None);
    }
    let mut pb = PathBuilder::new();
    pb.move_to(b.0, b.1);
    pb.line_to(base.0 - uy * half, base.1 + ux * half);
    pb.line_to(base.0 + uy * half, base.1 - ux * half);
    pb.close();
    if let Some(path) = pb.finish() {
        pm.fill_path(&path, p, FillRule::Winding, tf, None);
    }
}

/// Draws a shape into the given buffer, shifted by (ox, oy).
fn draw_shape(buf: &mut [u8], bw: i32, bh: i32, shape: &Shape, ox: f32, oy: f32, fonts: &Fonts) {
    if let Shape::Text { x, y, text, color, size } = shape {
        if let Some(font) = &fonts.ui {
            draw_text(buf, bw, bh, font, text, x - ox, y - oy, *size, *color);
        }
        return;
    }
    if let Shape::Number { x, y, n, color, r } = shape {
        let (cx, cy) = (x - ox, y - oy);
        if let Some(mut pm) = PixmapMut::from_bytes(buf, bw as u32, bh as u32) {
            if let Some(p) = PathBuilder::from_circle(cx, cy, *r) {
                let id = Transform::identity();
                pm.fill_path(&p, &paint(*color, 255), FillRule::Winding, id, None);
                // White ring, so the stamp stands out on any background.
                pm.stroke_path(&p, &paint([255, 255, 255], 255), &round_stroke((r * 0.14).max(1.0)), id, None);
            }
        }
        if let Some(font) = &fonts.ui {
            let label = n.to_string();
            let size = r * if label.len() > 1 { 1.05 } else { 1.3 };
            let (tw, th, _, _) = measure_text(font, &label, size);
            let lum = color[0] as u32 * 3 + color[1] as u32 * 6 + color[2] as u32;
            let ink = if lum > 1700 { [20, 20, 20] } else { [255, 255, 255] };
            draw_text(buf, bw, bh, font, &label, cx - tw / 2.0, cy - th / 2.0, size, ink);
        }
        return;
    }
    let Some(mut pm) = PixmapMut::from_bytes(buf, bw as u32, bh as u32) else { return };
    let tf = Transform::from_translate(-ox, -oy);
    match shape {
        Shape::Pen { pts, color, width } => {
            if let Some(path) = poly_path(pts) {
                pm.stroke_path(&path, &paint(*color, 255), &round_stroke(*width), tf, None);
            }
        }
        Shape::Marker { pts, color, width } => {
            if let Some(path) = poly_path(pts) {
                // One semi-transparent pass: visible on light and dark backgrounds, text underneath stays readable.
                let p = paint(*color, 105);
                let stroke = Stroke { width: *width, line_cap: LineCap::Butt, line_join: LineJoin::Round, ..Default::default() };
                pm.stroke_path(&path, &p, &stroke, tf, None);
            }
        }
        Shape::Line { a, b, color, width } => {
            if let Some(path) = poly_path(&[*a, *b]) {
                pm.stroke_path(&path, &paint(*color, 255), &round_stroke(*width), tf, None);
            }
        }
        Shape::Arrow { a, b, color, width } => draw_arrow(&mut pm, *a, *b, &paint(*color, 255), *width, tf),
        Shape::Rect { a, b, color, width } => {
            let (x, y) = (a.0.min(b.0), a.1.min(b.1));
            let (w, h) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
            if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w.max(0.5), h.max(0.5)) {
                let path = PathBuilder::from_rect(r);
                let stroke = Stroke { width: *width, line_join: LineJoin::Miter, ..Default::default() };
                pm.stroke_path(&path, &paint(*color, 255), &stroke, tf, None);
            }
        }
        Shape::Text { .. } | Shape::Number { .. } => {}
    }
}

fn marker_color(c: [u8; 3]) -> [u8; 3] {
    c
}

// ---------------------------------------------------------------------------
// Toolbar
// ---------------------------------------------------------------------------

struct Bar {
    rect: Rect,
    /// The drag grip at the left end.
    grip: Rect,
    buttons: Vec<(Rect, Btn)>,
    scale: f32,
}

/// The button's name and the id of its shortcut in the settings.
fn tooltip(btn: Btn) -> (&'static str, &'static str) {
    match btn {
        Btn::Tool(Tool::Pen) => (tx("Pen", "Kalem"), "pen"),
        Btn::Tool(Tool::Line) => (tx("Line", "Çizgi"), "line"),
        Btn::Tool(Tool::Arrow) => (tx("Arrow", "Ok"), "arrow"),
        Btn::Tool(Tool::Rect) => (tx("Rectangle", "Dikdörtgen"), "rect"),
        Btn::Tool(Tool::Marker) => (tx("Highlighter", "Fosforlu kalem"), "marker"),
        Btn::Tool(Tool::Text) => (tx("Text", "Yazı"), "text"),
        Btn::Tool(Tool::Number) => (tx("Number stamp", "Numara damgası"), "number"),
        Btn::Tool(Tool::None) => ("", ""),
        Btn::Color(_) => (tx("Colour", "Renk"), ""),
        Btn::Thickness => (tx("Thickness", "Kalınlık"), ""),
        Btn::Undo => (tx("Undo", "Geri al"), "undo"),
        Btn::Redo => (tx("Redo", "Yinele"), "redo"),
        Btn::CopyPath => (tx("Save and copy file path", "Kaydet ve dosya yolunu kopyala"), "copy_path"),
        Btn::Save => (tx("Save", "Kaydet"), "save"),
        Btn::Copy => (tx("Copy to clipboard", "Panoya kopyala"), "copy"),
        Btn::Close => (tx("Close", "Kapat"), ""),
    }
}

/// (glyph in the icon font, letter to use when the glyph is missing)
fn glyph(btn: Btn) -> Option<(char, &'static str)> {
    Some(match btn {
        Btn::Tool(Tool::Pen) => ('\u{E70F}', "P"),
        Btn::Tool(Tool::Marker) => ('\u{E7E6}', "M"),
        Btn::Tool(Tool::Text) => ('\u{E8D2}', "T"),
        Btn::Undo => ('\u{E7A7}', "<"),
        Btn::Redo => ('\u{E7A6}', ">"),
        Btn::CopyPath => ('\u{E71B}', "@"),
        Btn::Save => ('\u{E74E}', "S"),
        Btn::Copy => ('\u{E8C8}', "C"),
        Btn::Close => ('\u{E711}', "X"),
        _ => return None,
    })
}

impl Overlay {
    fn scale_at(&self, x: i32, y: i32) -> f32 {
        self.monitor_at(x, y).map(|m| m.dpi as f32 / 96.0).unwrap_or(1.0)
    }

    fn monitor_at(&self, x: i32, y: i32) -> Option<&Monitor> {
        self.monitors.iter().find(|m| m.rect.contains(x, y))
    }

    fn bounds(&self) -> Rect {
        Rect { x: 0, y: 0, w: self.w, h: self.h }
    }

    fn number_radius(&self, x: i32, y: i32) -> f32 {
        (9.0 + 1.5 * self.thickness) * self.scale_at(x, y)
    }

    fn hint_active(&self) -> bool {
        self.hint_until.map(|t| std::time::Instant::now() < t).unwrap_or(false)
    }

    /// The real thickness the selected tool will draw at (x, y), in screen pixels.
    /// For the text tool it is the text size.
    fn stroke_px(&self, x: i32, y: i32) -> f32 {
        let scale = self.scale_at(x, y);
        match self.tool {
            Tool::Marker => self.thickness * scale * 5.0 + 6.0,
            Tool::Text => (10.0 + 4.0 * self.thickness) * scale,
            Tool::Number => self.number_radius(x, y) * 2.0,
            _ => self.thickness * scale,
        }
    }

    /// Whether to show the thickness preview at the cursor: inside the selection while a drawing
    /// tool is active, or anywhere if the thickness has just changed.
    fn preview_visible(&self) -> bool {
        let (x, y) = self.mouse;
        if !matches!(self.drag, Drag::None) || self.text_edit.is_some() || self.over_bar(x, y) || !self.bounds().contains(x, y) {
            return false;
        }
        let inside = self.sel.map(|s| s.contains(x, y)).unwrap_or(false);
        self.hint_active() || (inside && !matches!(self.tool, Tool::None | Tool::Text))
    }

    fn draw_preview(&self, frame: &mut [u8]) {
        let (bw, bh) = (self.w, self.h);
        let (x, y) = self.mouse;
        let px = self.stroke_px(x, y);
        let scale = self.scale_at(x, y);
        let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
        let radius = if self.tool == Tool::Text { 0.0 } else { (px / 2.0).max(0.5) };
        if radius > 0.0 {
            if let Some(mut pm) = PixmapMut::from_bytes(frame, bw as u32, bh as u32) {
                let id = Transform::identity();
                if let Some(p) = PathBuilder::from_circle(cx, cy, radius) {
                    pm.fill_path(&p, &paint(self.color, 150), FillRule::Winding, id, None);
                }
                // A dark and a light ring, so it stands out on any background.
                if let Some(p) = PathBuilder::from_circle(cx, cy, radius + 1.5) {
                    pm.stroke_path(&p, &paint([20, 20, 22], 200), &round_stroke(1.0), id, None);
                }
                if let Some(p) = PathBuilder::from_circle(cx, cy, radius + 0.5) {
                    pm.stroke_path(&p, &paint([255, 255, 255], 235), &round_stroke(1.0), id, None);
                }
            }
        }
        if self.hint_active() {
            if let Some(font) = &self.fonts.ui {
                let text = format!("{} px", px.round() as i32);
                let size = 13.0 * scale;
                let (tw, th, _, _) = measure_text(font, &text, size);
                let pad = (5.0 * scale).round() as i32;
                let lw = tw.ceil() as i32 + pad * 2;
                let lh = th.ceil() as i32 + pad;
                let off = radius.ceil() as i32 + (10.0 * scale) as i32;
                let mut lx = x + off;
                let mut ly = y + off;
                // Keep the label inside the monitor under the cursor.
                if let Some(m) = self.monitor_at(x, y) {
                    if lx + lw > m.rect.right() {
                        lx = x - off - lw;
                    }
                    if ly + lh > m.rect.bottom() {
                        ly = y - off - lh;
                    }
                }
                fill_rect(frame, bw, bh, Rect { x: lx, y: ly, w: lw, h: lh }, [20, 20, 22], 230);
                draw_text(frame, bw, bh, font, &text, (lx + pad) as f32, ly as f32 + pad as f32 * 0.5, size, [255, 255, 255]);
            }
        }
    }

    /// The thickness changed: show the px label at the cursor for a while.
    fn show_hint(&mut self) {
        self.hint_until = Some(std::time::Instant::now() + std::time::Duration::from_millis(1400));
        if !self.hwnd.is_null() {
            unsafe { SetTimer(self.hwnd, 1, 1450, None) };
        }
    }

    fn layout_bar(&self) -> Option<Bar> {
        let sel = self.sel?;
        if matches!(self.drag, Drag::NewSel { .. }) {
            return None;
        }
        let mut items: Vec<Option<Btn>> = Vec::new();
        for t in [Tool::Pen, Tool::Line, Tool::Arrow, Tool::Rect, Tool::Marker, Tool::Text, Tool::Number] {
            items.push(Some(Btn::Tool(t)));
        }
        items.push(None);
        for i in 0..PALETTE.len() {
            items.push(Some(Btn::Color(i)));
        }
        items.push(None);
        items.push(Some(Btn::Thickness));
        items.push(None);
        items.extend([Some(Btn::Undo), Some(Btn::Redo), None]);
        items.extend([Some(Btn::CopyPath), Some(Btn::Save), Some(Btn::Copy), Some(Btn::Close)]);

        // Sizes for a scale: (button, colour, separator, padding, grip, width, height)
        let sizes = |scale: f32| {
            let b = (30.0 * scale).round() as i32;
            let sw = (22.0 * scale).round() as i32;
            let sep = (9.0 * scale).round() as i32;
            let pad = (4.0 * scale).round() as i32;
            let grip = (14.0 * scale).round() as i32;
            let width: i32 = pad * 2
                + grip
                + items
                    .iter()
                    .map(|i| match i {
                        None => sep,
                        Some(Btn::Color(_)) => sw,
                        Some(_) => b,
                    })
                    .sum::<i32>();
            (b, sw, sep, pad, grip, width, b + pad * 2)
        };
        let mon_of = |x: i32, y: i32| self.monitor_at(x, y).map(|m| (m.rect, m.dpi as f32 / 96.0));

        // 1) Where the user dragged it, if they did. 2) Below or above the selection when it fits,
        // aligned to the right edge. 3) Otherwise (e.g. full screen) top centre of the cursor's monitor.
        let (mrect, scale, x, y) = if let Some((px, py)) = self.bar_pos {
            let (mrect, scale) = mon_of(px, py).unwrap_or((self.bounds(), 1.0));
            (mrect, scale, px, py)
        } else {
            let (mrect, scale) = mon_of(sel.right() - 1, sel.bottom() - 1)
                .or_else(|| mon_of(sel.x + sel.w / 2, sel.y + sel.h / 2))
                .unwrap_or((self.bounds(), 1.0));
            let (.., width, height) = sizes(scale);
            let gap = (6.0 * scale).round() as i32;
            let x = sel.right() - width;
            if sel.bottom() + gap + height <= mrect.bottom() {
                (mrect, scale, x, sel.bottom() + gap)
            } else if sel.y - gap - height >= mrect.y {
                (mrect, scale, x, sel.y - gap - height)
            } else {
                let (ax, ay) = self.bar_anchor;
                let (mrect, scale) = mon_of(ax, ay).filter(|_| sel.contains(ax, ay)).unwrap_or((mrect, scale));
                let (.., width, _) = sizes(scale);
                (mrect, scale, mrect.x + (mrect.w - width) / 2, mrect.y + (14.0 * scale).round() as i32)
            }
        };
        let (b, sw, sep, pad, grip, width, height) = sizes(scale);
        // Keep the toolbar inside its monitor (or inside the captured area if there is none).
        let x = x.min(mrect.right() - width).max(mrect.x);
        let y = y.min(mrect.bottom() - height).max(mrect.y);

        let mut buttons = Vec::new();
        let mut cx = x + pad + grip;
        for item in items {
            match item {
                None => cx += sep,
                Some(btn) => {
                    let w = if matches!(btn, Btn::Color(_)) { sw } else { b };
                    buttons.push((Rect { x: cx, y: y + pad, w, h: b }, btn));
                    cx += w;
                }
            }
        }
        Some(Bar { rect: Rect { x, y, w: width, h: height }, grip: Rect { x: x + pad, y, w: grip, h: height }, buttons, scale })
    }

    fn hit_button(&self, x: i32, y: i32) -> Option<Btn> {
        let bar = self.layout_bar()?;
        bar.buttons.iter().find(|(r, _)| r.contains(x, y)).map(|(_, b)| *b)
    }

    fn over_bar(&self, x: i32, y: i32) -> bool {
        self.layout_bar().map(|b| b.rect.contains(x, y)).unwrap_or(false)
    }

    /// Handle flags: 1 = left, 2 = right, 4 = top, 8 = bottom.
    fn hit_handle(&self, x: i32, y: i32) -> Option<u8> {
        let sel = self.sel?;
        let t = (6.0 * self.scale_at(x, y)).round() as i32;
        let near = |a: i32, b: i32| (a - b).abs() <= t;
        let in_x = x >= sel.x - t && x <= sel.right() + t;
        let in_y = y >= sel.y - t && y <= sel.bottom() + t;
        if !in_x || !in_y {
            return None;
        }
        let mut h = 0u8;
        if near(x, sel.x) {
            h |= 1;
        } else if near(x, sel.right() - 1) {
            h |= 2;
        }
        if near(y, sel.y) {
            h |= 4;
        } else if near(y, sel.bottom() - 1) {
            h |= 8;
        }
        if h == 0 { None } else { Some(h) }
    }

    /// The content of the selection: base image plus shapes. The output is produced here too.
    fn compose(&self, sel: Rect, live: bool) -> Image {
        let (w, h) = (sel.w as usize, sel.h as usize);
        let mut data = vec![0u8; w * h * 4];
        let stride = self.w as usize * 4;
        for row in 0..h {
            let src = (sel.y as usize + row) * stride + sel.x as usize * 4;
            data[row * w * 4..(row + 1) * w * 4].copy_from_slice(&self.base.data[src..src + w * 4]);
        }
        let (ox, oy) = (sel.x as f32, sel.y as f32);
        for s in &self.shapes {
            draw_shape(&mut data, sel.w, sel.h, s, ox, oy, &self.fonts);
        }
        if live {
            if let Some(s) = &self.current {
                draw_shape(&mut data, sel.w, sel.h, s, ox, oy, &self.fonts);
            }
            if let (Some(te), Some(font)) = (&self.text_edit, &self.fonts.ui) {
                draw_text(&mut data, sel.w, sel.h, font, &te.text, te.x - ox, te.y - oy, te.size, self.color);
                let (_, _, end_x, last_y) = measure_text(font, &te.text, te.size);
                let (_, line_h) = line_metrics(font, te.size);
                let caret = Rect {
                    x: (te.x - ox + end_x).round() as i32 + 1,
                    y: (te.y - oy + last_y).round() as i32,
                    w: (te.size / 14.0).ceil().max(1.0) as i32,
                    h: line_h.round() as i32,
                };
                fill_rect(&mut data, sel.w, sel.h, caret, self.color, 255);
            }
        }
        Image { w: sel.w, h: sel.h, data }
    }

    fn render(&mut self) {
        let (bw, bh) = (self.w, self.h);
        let mut frame = std::mem::take(&mut self.frame);
        frame.copy_from_slice(&self.dimmed);

        if let Some(sel) = self.sel {
            let img = self.compose(sel, true);
            let w = sel.w as usize * 4;
            for row in 0..sel.h as usize {
                let dst = ((sel.y as usize + row) * bw as usize + sel.x as usize) * 4;
                frame[dst..dst + w].copy_from_slice(&img.data[row * w..(row + 1) * w]);
            }
            let scale = self.scale_at(sel.x.max(0), sel.y.max(0));
            let outer = Rect { x: sel.x - 1, y: sel.y - 1, w: sel.w + 2, h: sel.h + 2 };
            frame_rect(&mut frame, bw, bh, outer, 1, [255, 255, 255]);

            // Handles
            let hs = (3.0 * scale).round() as i32;
            let xs = [sel.x - 1, sel.x + sel.w / 2, sel.right()];
            let ys = [sel.y - 1, sel.y + sel.h / 2, sel.bottom()];
            for (i, &hx) in xs.iter().enumerate() {
                for (j, &hy) in ys.iter().enumerate() {
                    if i == 1 && j == 1 {
                        continue;
                    }
                    let r = Rect { x: hx - hs, y: hy - hs, w: hs * 2 + 1, h: hs * 2 + 1 };
                    fill_rect(&mut frame, bw, bh, r, [255, 255, 255], 255);
                    frame_rect(&mut frame, bw, bh, r, 1, [40, 40, 40]);
                }
            }

            // Size label
            if let Some(font) = &self.fonts.ui {
                let label = format!("{} × {}", sel.w, sel.h);
                let size = 13.0 * scale;
                let (tw, th, _, _) = measure_text(font, &label, size);
                let pad = (4.0 * scale).round() as i32;
                let lw = tw.ceil() as i32 + pad * 2;
                let lh = th.ceil() as i32 + pad;
                let mut ly = sel.y - lh - pad;
                if ly < 0 || self.monitor_at(sel.x.max(0), ly).is_none() {
                    ly = sel.y + pad;
                }
                let lx = sel.x.max(0);
                fill_rect(&mut frame, bw, bh, Rect { x: lx, y: ly, w: lw, h: lh }, [20, 20, 22], 215);
                draw_text(&mut frame, bw, bh, font, &label, (lx + pad) as f32, ly as f32 + pad as f32 * 0.5, size, [255, 255, 255]);
            }
        } else if let Some(font) = &self.fonts.ui {
            // Hint: top centre of the monitor under the cursor (or the primary one).
            let (cx, cy) = self.mouse;
            let mon = self
                .monitor_at(cx, cy)
                .or_else(|| self.monitors.iter().find(|m| m.primary && self.bounds().contains(m.rect.x, m.rect.y)))
                .or_else(|| self.monitors.iter().find(|m| self.bounds().contains(m.rect.x, m.rect.y)));
            if let Some(m) = mon {
                let scale = m.dpi as f32 / 96.0;
                let all = self.keys.key("select_all");
                let text = if all.is_empty() {
                    tx("Drag to select a region   ·   Esc: cancel", "Bölge seçmek için sürükleyin   ·   Esc: iptal").to_string()
                } else {
                    tx("Drag to select a region   ·   {}: whole area   ·   Esc: cancel", "Bölge seçmek için sürükleyin   ·   {}: tümü   ·   Esc: iptal").replace("{}", &all)
                };
                let text = text.as_str();
                let size = 14.0 * scale;
                let (tw, th, _, _) = measure_text(font, text, size);
                let pad = (8.0 * scale).round() as i32;
                let lw = tw.ceil() as i32 + pad * 2;
                let lh = th.ceil() as i32 + pad;
                let lx = m.rect.x + (m.rect.w - lw) / 2;
                let ly = m.rect.y + (24.0 * scale) as i32;
                fill_rect(&mut frame, bw, bh, Rect { x: lx, y: ly, w: lw, h: lh }, [20, 20, 22], 215);
                draw_text(&mut frame, bw, bh, font, text, (lx + pad) as f32, ly as f32 + pad as f32 * 0.5, size, [255, 255, 255]);
            }
        }

        if self.preview_visible() {
            self.draw_preview(&mut frame);
        }
        if let Some(bar) = self.layout_bar() {
            self.draw_bar(&mut frame, &bar);
        }
        self.frame = frame;
        if !self.hwnd.is_null() {
            unsafe { InvalidateRect(self.hwnd, null(), 0) };
        }
    }

    fn draw_bar(&self, frame: &mut [u8], bar: &Bar) {
        let (bw, bh) = (self.w, self.h);
        let s = bar.scale;
        {
            let Some(mut pm) = PixmapMut::from_bytes(frame, bw as u32, bh as u32) else { return };
            let id = Transform::identity();
            let r = bar.rect;
            let (rx, ry, rw, rh) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
            // Shadow, so the toolbar separates from the image underneath.
            for i in (1..=5).rev() {
                let e = i as f32 * 1.6 * s;
                if let Some(p) = rounded_rect(rx - e, ry - e + 2.0 * s, rw + e * 2.0, rh + e * 2.0, 7.0 * s + e) {
                    pm.fill_path(&p, &paint([0, 0, 0], 26), FillRule::Winding, id, None);
                }
            }
            if let Some(p) = rounded_rect(rx, ry, rw, rh, 7.0 * s) {
                pm.fill_path(&p, &paint([32, 33, 38], 255), FillRule::Winding, id, None);
                pm.stroke_path(&p, &paint([255, 255, 255], 110), &round_stroke(1.0_f32.max(s)), id, None);
            }
            // Drag grip: two columns of dots.
            let g = bar.grip;
            for col in 0..2 {
                for row in 0..3 {
                    let dx = g.x as f32 + g.w as f32 / 2.0 + (col as f32 - 0.5) * 5.0 * s;
                    let dy = g.y as f32 + g.h as f32 / 2.0 + (row as f32 - 1.0) * 5.0 * s;
                    if let Some(p) = PathBuilder::from_circle(dx, dy, 1.2 * s) {
                        pm.fill_path(&p, &paint([150, 152, 160], 255), FillRule::Winding, id, None);
                    }
                }
            }
            let white = paint([240, 240, 240], 255);
            for (rect, btn) in &bar.buttons {
                let (x, y, w, h) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
                let active = matches!(btn, Btn::Tool(t) if *t == self.tool);
                let hover = self.hover == Some(*btn);
                if active || hover {
                    let c = if active { [70, 120, 220] } else { [70, 72, 80] };
                    if let Some(p) = rounded_rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, 4.0 * s) {
                        pm.fill_path(&p, &paint(c, 255), FillRule::Winding, id, None);
                    }
                }
                let (cx, cy) = (x + w / 2.0, y + h / 2.0);
                let stroke = round_stroke(1.7 * s);
                match btn {
                    Btn::Tool(Tool::Line) => {
                        if let Some(p) = poly_path(&[(x + w * 0.27, y + h * 0.73), (x + w * 0.73, y + h * 0.27)]) {
                            pm.stroke_path(&p, &white, &stroke, id, None);
                        }
                    }
                    Btn::Tool(Tool::Arrow) => {
                        draw_arrow(&mut pm, (x + w * 0.25, y + h * 0.75), (x + w * 0.76, y + h * 0.24), &white, 1.7 * s, id);
                    }
                    Btn::Tool(Tool::Rect) => {
                        if let Some(rr) = tiny_skia::Rect::from_xywh(x + w * 0.24, y + h * 0.3, w * 0.52, h * 0.4) {
                            pm.stroke_path(&PathBuilder::from_rect(rr), &white, &stroke, id, None);
                        }
                    }
                    Btn::Tool(Tool::Number) => {
                        if let Some(p) = PathBuilder::from_circle(cx, cy, 8.5 * s) {
                            pm.stroke_path(&p, &white, &round_stroke(1.5 * s), id, None);
                        }
                    }
                    Btn::Color(i) => {
                        let c = PALETTE[*i];
                        if let Some(p) = PathBuilder::from_circle(cx, cy, 7.0 * s) {
                            pm.fill_path(&p, &paint(c, 255), FillRule::Winding, id, None);
                            pm.stroke_path(&p, &paint([150, 150, 155], 255), &round_stroke(1.0), id, None);
                        }
                        if c == self.color {
                            if let Some(p) = PathBuilder::from_circle(cx, cy, 9.5 * s) {
                                pm.stroke_path(&p, &white, &round_stroke(1.6 * s), id, None);
                            }
                        }
                    }
                    Btn::Thickness => {
                        let rad = (self.thickness * s * 0.8 + 1.5).min(w * 0.4);
                        if let Some(p) = PathBuilder::from_circle(cx, cy, rad) {
                            pm.fill_path(&p, &paint(self.color, 255), FillRule::Winding, id, None);
                            pm.stroke_path(&p, &paint([150, 150, 155], 255), &round_stroke(1.0), id, None);
                        }
                    }
                    _ => {}
                }
            }
        }
        // Glyph icons and the tooltip, drawn with the font rasteriser
        for (rect, btn) in &bar.buttons {
            let Some((ch, fallback)) = glyph(*btn) else { continue };
            let size = 15.0 * s;
            let icon = self.fonts.icons.as_ref().filter(|f| f.lookup_glyph_index(ch) != 0);
            let (m, cov) = match (icon, &self.fonts.ui) {
                (Some(f), _) => f.rasterize(ch, size),
                (None, Some(f)) => f.rasterize(fallback.chars().next().unwrap_or('?'), size),
                (None, None) => continue,
            };
            let gx = rect.x + (rect.w - m.width as i32) / 2;
            let gy = rect.y + (rect.h - m.height as i32) / 2;
            blit_glyph(frame, bw, bh, gx, gy, m.width, m.height, &cov, [240, 240, 240]);
        }
        if let (Some((rect, _)), Some(font)) = (bar.buttons.iter().find(|(_, b)| *b == Btn::Tool(Tool::Number)), &self.fonts.ui) {
            let size = 12.0 * s;
            let (tw, th, _, _) = measure_text(font, "1", size);
            let x = rect.x as f32 + (rect.w as f32 - tw) / 2.0;
            let y = rect.y as f32 + (rect.h as f32 - th) / 2.0;
            draw_text(frame, bw, bh, font, "1", x, y, size, [240, 240, 240]);
        }
        if let (Some(btn), Some(font)) = (self.hover, &self.fonts.ui) {
            if let Some((rect, _)) = bar.buttons.iter().find(|(_, b)| *b == btn) {
                let (name, id) = tooltip(btn);
                let key = self.keys.key(id);
                let text = match btn {
                    Btn::Thickness => tx("Thickness: {} px (mouse wheel)", "Kalınlık: {} px (fare tekerleği)").replace("{}", &(self.thickness.round() as i32).to_string()),
                    Btn::Copy if key.is_empty() => format!("{name} (Enter)"),
                    Btn::Copy => format!("{name} ({key} / Enter)"),
                    Btn::Close => format!("{name} (Esc)"),
                    _ if key.is_empty() => name.to_string(),
                    _ => format!("{name} ({key})"),
                };
                let text = text.as_str();
                let size = 12.5 * s;
                let (tw, th, _, _) = measure_text(font, text, size);
                let pad = (5.0 * s).round() as i32;
                let lw = tw.ceil() as i32 + pad * 2;
                let lh = th.ceil() as i32 + pad;
                let mut ly = bar.rect.bottom() + pad;
                if self.monitor_at(rect.x, ly + lh).is_none() {
                    ly = bar.rect.y - lh - pad;
                }
                let mut lx = rect.x + rect.w / 2 - lw / 2;
                lx = lx.min(bar.rect.right() - lw).max(bar.rect.x.min(bar.rect.right() - lw));
                fill_rect(frame, bw, bh, Rect { x: lx, y: ly, w: lw, h: lh }, [20, 20, 22], 235);
                draw_text(frame, bw, bh, font, text, (lx + pad) as f32, ly as f32 + pad as f32 * 0.5, size, [255, 255, 255]);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Interaction
    // -----------------------------------------------------------------------

    fn commit_text(&mut self) {
        if let Some(te) = self.text_edit.take() {
            if !te.text.trim().is_empty() {
                self.shapes.push(Shape::Text { x: te.x, y: te.y, text: te.text, color: self.color, size: te.size });
                self.redo.clear();
            }
        }
        self.pending_surrogate = None;
    }

    fn set_tool(&mut self, t: Tool) {
        self.commit_text();
        self.tool = if self.tool == t { Tool::None } else { t };
    }

    fn undo(&mut self) {
        if self.text_edit.is_some() {
            self.text_edit = None;
        } else if let Some(s) = self.shapes.pop() {
            self.redo.push(s);
        }
    }

    fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.shapes.push(s);
        }
    }

    fn press(&mut self, btn: Btn) {
        match btn {
            Btn::Tool(t) => self.set_tool(t),
            Btn::Color(i) => self.color = PALETTE[i],
            Btn::Thickness => {
                let next = THICKNESSES.iter().find(|&&t| t > self.thickness + 0.01).copied().unwrap_or(THICKNESSES[0]);
                self.thickness = next;
                self.show_hint();
            }
            Btn::Undo => self.undo(),
            Btn::Redo => self.redo(),
            Btn::CopyPath => self.finish(Btn::CopyPath),
            Btn::Save => self.finish(Btn::Save),
            Btn::Copy => self.finish(Btn::Copy),
            Btn::Close => self.closing = true,
        }
    }

    fn clamp_sel(&self, r: Rect) -> Rect {
        let x0 = r.x.clamp(0, self.w - 1);
        let y0 = r.y.clamp(0, self.h - 1);
        let x1 = r.right().clamp(x0 + 1, self.w);
        let y1 = r.bottom().clamp(y0 + 1, self.h);
        Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
    }

    fn mouse_down(&mut self, x: i32, y: i32) {
        self.mouse = (x, y);
        if let Some(btn) = self.hit_button(x, y) {
            self.press(btn);
            return;
        }
        if let Some(bar) = self.layout_bar().filter(|b| b.rect.contains(x, y)) {
            // Grabbing the toolbar anywhere but a button (grip, gaps) moves it.
            self.drag = Drag::MoveBar { dx: x - bar.rect.x, dy: y - bar.rect.y };
            unsafe { SetCapture(self.hwnd) };
            return;
        }
        self.commit_text();
        let (fx, fy) = (x as f32, y as f32);
        let inside = self.sel.map(|s| s.contains(x, y)).unwrap_or(false);
        if let Some(handle) = self.hit_handle(x, y) {
            self.drag = Drag::Resize { handle, orig: self.sel.unwrap() };
        } else if inside {
            let (color, width) = (self.color, self.thickness * self.scale_at(x, y));
            let sel = self.sel.unwrap();
            match self.tool {
                Tool::None => self.drag = Drag::MoveSel { dx: x - sel.x, dy: y - sel.y },
                Tool::Text => {
                    let size = (10.0 + 4.0 * self.thickness) * self.scale_at(x, y);
                    self.text_edit = Some(TextEdit { x: fx, y: fy - size * 0.6, text: String::new(), size });
                }
                Tool::Number => {
                    let n = self.shapes.iter().filter_map(|s| if let Shape::Number { n, .. } = s { Some(*n) } else { None }).max().unwrap_or(0) + 1;
                    let r = self.number_radius(x, y);
                    self.shapes.push(Shape::Number { x: fx, y: fy, n, color, r });
                    self.redo.clear();
                }
                tool => {
                    let p = (fx, fy);
                    self.current = Some(match tool {
                        Tool::Pen => Shape::Pen { pts: vec![p], color, width },
                        Tool::Marker => Shape::Marker { pts: vec![p], color: marker_color(color), width: width * 5.0 + 6.0 },
                        Tool::Line => Shape::Line { a: p, b: p, color, width },
                        Tool::Arrow => Shape::Arrow { a: p, b: p, color, width },
                        _ => Shape::Rect { a: p, b: p, color, width },
                    });
                    self.drag = Drag::Draw;
                }
            }
        } else {
            self.drag = Drag::NewSel { ax: x, ay: y };
            self.bar_pos = None;
        }
        if !matches!(self.drag, Drag::None) {
            unsafe { SetCapture(self.hwnd) };
        }
    }

    fn mouse_move(&mut self, x: i32, y: i32) {
        self.mouse = (x, y);
        let (cx, cy) = (x.clamp(0, self.w - 1), y.clamp(0, self.h - 1));
        match self.drag {
            Drag::None => {
                self.bar_anchor = (cx, cy);
                let hover = self.hit_button(x, y);
                let follow = self.hint_active() || !matches!(self.tool, Tool::None | Tool::Text);
                if hover != self.hover || follow {
                    self.hover = hover;
                    self.render();
                }
                return;
            }
            Drag::NewSel { ax, ay } => {
                let r = Rect { x: ax.min(cx), y: ay.min(cy), w: (ax - cx).abs() + 1, h: (ay - cy).abs() + 1 };
                self.sel = Some(self.clamp_sel(r));
            }
            Drag::MoveSel { dx, dy } => {
                if let Some(mut s) = self.sel {
                    s.x = (x - dx).clamp(0, self.w - s.w);
                    s.y = (y - dy).clamp(0, self.h - s.h);
                    self.sel = Some(s);
                }
            }
            Drag::Resize { handle, orig } => {
                let (mut l, mut t, mut r, mut b) = (orig.x, orig.y, orig.right(), orig.bottom());
                if handle & 1 != 0 {
                    l = cx;
                }
                if handle & 2 != 0 {
                    r = cx + 1;
                }
                if handle & 4 != 0 {
                    t = cy;
                }
                if handle & 8 != 0 {
                    b = cy + 1;
                }
                let rect = Rect { x: l.min(r), y: t.min(b), w: (r - l).abs().max(1), h: (b - t).abs().max(1) };
                self.sel = Some(self.clamp_sel(rect));
            }
            Drag::MoveBar { dx, dy } => {
                self.bar_pos = Some(((cx - dx).clamp(0, self.w - 1), (cy - dy).clamp(0, self.h - 1)));
            }
            Drag::Draw => {
                let p = (x as f32, y as f32);
                match &mut self.current {
                    Some(Shape::Pen { pts, .. }) | Some(Shape::Marker { pts, .. }) => {
                        if pts.last().map(|l| (l.0 - p.0).abs() + (l.1 - p.1).abs() >= 1.0).unwrap_or(true) {
                            pts.push(p);
                        }
                    }
                    Some(Shape::Line { b, .. }) | Some(Shape::Arrow { b, .. }) | Some(Shape::Rect { b, .. }) => *b = p,
                    _ => {}
                }
            }
        }
        self.render();
    }

    fn mouse_up(&mut self, x: i32, y: i32) {
        self.mouse = (x, y);
        unsafe { ReleaseCapture() };
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::NewSel { ax, ay } => {
                // A click without a drag removes the selection.
                if (ax - x).abs() < 4 && (ay - y).abs() < 4 {
                    self.sel = None;
                }
            }
            Drag::Draw => {
                if let Some(s) = self.current.take() {
                    let keep = match &s {
                        Shape::Line { a, b, .. } | Shape::Arrow { a, b, .. } | Shape::Rect { a, b, .. } => (a.0 - b.0).abs() + (a.1 - b.1).abs() >= 3.0,
                        _ => true,
                    };
                    if keep {
                        self.shapes.push(s);
                        self.redo.clear();
                    }
                }
            }
            _ => {}
        }
        self.hover = self.hit_button(x, y);
        self.render();
    }

    fn cancel_drag(&mut self) {
        unsafe { ReleaseCapture() };
        self.drag = Drag::None;
        self.current = None;
    }

    fn key_down(&mut self, vk: u32) {
        let ctrl = unsafe { GetKeyState(0x11) } < 0;
        let shift = unsafe { GetKeyState(0x10) } < 0;
        let alt = unsafe { GetKeyState(0x12) } < 0;
        let editing = self.text_edit.is_some();
        if std::env::var_os("SNAPMARK_DEBUG").is_some() {
            log(&format!("key: vk={vk:#x} ctrl={ctrl} shift={shift} sel={:?}", self.sel));
        }
        match vk {
            0x1B => {
                if editing {
                    self.text_edit = None;
                } else if !matches!(self.drag, Drag::None) {
                    self.cancel_drag();
                } else {
                    self.closing = true;
                }
            }
            0x0D => {
                if editing {
                    if shift {
                        if let Some(te) = &mut self.text_edit {
                            te.text.push('\n');
                        }
                    } else {
                        self.commit_text();
                    }
                } else {
                    self.finish(Btn::Copy);
                }
            }
            0x08 if editing => {
                if let Some(te) = &mut self.text_edit {
                    te.text.pop();
                }
            }
            0x25..=0x28 if !editing && !ctrl && !alt => {
                if let Some(mut s) = self.sel {
                    let step = if shift { 10 } else { 1 };
                    match vk {
                        0x25 => s.x -= step,
                        0x27 => s.x += step,
                        0x26 => s.y -= step,
                        _ => s.y += step,
                    }
                    s.x = s.x.clamp(0, self.w - s.w);
                    s.y = s.y.clamp(0, self.h - s.h);
                    self.sel = Some(s);
                }
            }
            0x5A if ctrl && shift && !alt => self.redo(),
            _ => {
                let mods = (if ctrl { settings::MOD_CONTROL } else { 0 })
                    | (if shift { settings::MOD_SHIFT } else { 0 })
                    | (if alt { settings::MOD_ALT } else { 0 });
                let Some(id) = self.binds.iter().find(|b| b.1 == vk && b.0 == mods).map(|b| b.2) else { return };
                // While typing text, shortcuts without Ctrl/Alt go into the text as letters.
                if editing && mods & (settings::MOD_CONTROL | settings::MOD_ALT) == 0 {
                    return;
                }
                match id {
                    "pen" => self.set_tool(Tool::Pen),
                    "line" => self.set_tool(Tool::Line),
                    "arrow" => self.set_tool(Tool::Arrow),
                    "rect" => self.set_tool(Tool::Rect),
                    "marker" => self.set_tool(Tool::Marker),
                    "text" => self.set_tool(Tool::Text),
                    "number" => self.set_tool(Tool::Number),
                    "copy" => self.finish(Btn::Copy),
                    "save" => self.finish(Btn::Save),
                    "copy_path" => self.finish(Btn::CopyPath),
                    "undo" => self.undo(),
                    "redo" => self.redo(),
                    "select_all" => {
                        self.commit_text();
                        self.sel = Some(self.bounds());
                    }
                    _ => return,
                }
            }
        }
        if !self.closing {
            self.render();
        }
    }

    fn char_input(&mut self, unit: u16) {
        let Some(te) = &mut self.text_edit else { return };
        let ch = if (0xD800..0xDC00).contains(&unit) {
            self.pending_surrogate = Some(unit);
            return;
        } else if (0xDC00..0xE000).contains(&unit) {
            match self.pending_surrogate.take() {
                Some(hi) => char::decode_utf16([hi, unit]).next().and_then(|r| r.ok()),
                None => None,
            }
        } else {
            char::from_u32(unit as u32)
        };
        if let Some(c) = ch {
            if !c.is_control() {
                te.text.push(c);
                self.render();
            }
        }
    }

    fn wheel(&mut self, delta: i32) {
        let step = if delta > 0 { 1.0 } else { -1.0 };
        self.thickness = (self.thickness + step).clamp(1.0, 12.0);
        if let Some(te) = &mut self.text_edit {
            let scale = te.size / (10.0 + 4.0 * (self.thickness - step));
            te.size = (10.0 + 4.0 * self.thickness) * scale;
        }
        self.show_hint();
        self.render();
    }

    fn file_path(&self) -> std::path::PathBuf {
        output::timestamped_path(&self.save_dir)
    }

    fn finish(&mut self, action: Btn) {
        self.commit_text();
        let Some(sel) = self.sel else { return };
        if !matches!(action, Btn::Copy | Btn::Save | Btn::CopyPath) {
            return;
        }
        let img = self.compose(sel, false);
        // Hide the window right away so the screen is not frozen while the PNG is encoded.
        unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        self.closing = true;
        let started = std::time::Instant::now();
        let png = output::encode_png(&img);
        let path = self.file_path();
        let save = |bytes: &[u8]| output::write_file(bytes, &path);
        match action {
            Btn::Copy => {
                if !output::copy_image(self.hwnd, &img, png.as_deref().ok()) {
                    crate::notify("SnapMark", tx("Could not copy to the clipboard.", "Panoya kopyalanamadı."));
                    log("copying to the clipboard failed");
                }
                if self.auto_save {
                    if let Err(e) = png.as_deref().map_err(|e| e.clone()).and_then(save) {
                        log(&format!("automatic save failed: {e}"));
                    }
                }
            }
            _ => match png.as_deref().map_err(|e| e.clone()).and_then(save) {
                Ok(()) => {
                    let p = path.display().to_string();
                    if action == Btn::CopyPath {
                        output::copy_text(self.hwnd, &p);
                        crate::notify(tx("File path copied", "Dosya yolu kopyalandı"), &p);
                    } else {
                        crate::notify(tx("Saved", "Kaydedildi"), &p);
                    }
                }
                Err(e) => {
                    crate::notify("SnapMark", &format!("{}: {e}", tx("Could not save", "Kaydedilemedi")));
                    log(&format!("save failed: {e}"));
                }
            },
        }
        log(&format!("output {}x{} {} ms", img.w, img.h, started.elapsed().as_millis()));
    }

    fn cursor(&self) -> *const u16 {
        let (x, y) = self.mouse;
        if matches!(self.drag, Drag::MoveBar { .. }) {
            return IDC_SIZEALL;
        }
        if let Some(bar) = self.layout_bar().filter(|b| b.rect.contains(x, y)) {
            return if bar.grip.contains(x, y) { IDC_SIZEALL } else { IDC_ARROW };
        }
        let handle = match self.drag {
            Drag::Resize { handle, .. } => Some(handle),
            Drag::None => self.hit_handle(x, y),
            _ => None,
        };
        if let Some(h) = handle {
            return match h {
                5 | 10 => IDC_SIZENWSE,
                6 | 9 => IDC_SIZENESW,
                1 | 2 => IDC_SIZEWE,
                _ => IDC_SIZENS,
            };
        }
        let inside = self.sel.map(|s| s.contains(x, y)).unwrap_or(false);
        match (inside, self.tool) {
            (true, Tool::None) => IDC_SIZEALL,
            (true, Tool::Text) => IDC_IBEAM,
            _ => IDC_CROSS,
        }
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
            SetDIBitsToDevice(hdc, 0, 0, self.w as u32, self.h as u32, 0, 0, 0, self.h as u32, self.frame.as_ptr() as _, &bi, DIB_RGB_COLORS);
            EndPaint(self.hwnd, &ps);
        }
    }
}

fn xy(lparam: LPARAM) -> (i32, i32) {
    ((lparam & 0xFFFF) as i16 as i32, ((lparam >> 16) & 0xFFFF) as i16 as i32)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Overlay;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let o = &mut *ptr;
        let mut result = 0;
        match msg {
            WM_PAINT => o.paint(),
            WM_ERASEBKGND => result = 1,
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(null_mut(), o.cursor()));
                result = 1;
            }
            WM_LBUTTONDOWN => {
                let (x, y) = xy(lparam);
                o.mouse_down(x, y);
                if !o.closing {
                    o.render();
                }
            }
            WM_MOUSEMOVE => {
                let (x, y) = xy(lparam);
                o.mouse_move(x, y);
            }
            WM_LBUTTONUP => {
                let (x, y) = xy(lparam);
                if !matches!(o.drag, Drag::None) {
                    o.mouse_up(x, y);
                }
            }
            WM_MOUSEWHEEL => o.wheel(((wparam >> 16) & 0xFFFF) as i16 as i32),
            WM_KEYDOWN | WM_SYSKEYDOWN => o.key_down(wparam as u32),
            WM_CHAR => o.char_input(wparam as u16),
            WM_TIMER => {
                KillTimer(hwnd, 1);
                if !o.hint_active() {
                    o.hint_until = None;
                }
                o.render();
            }
            WM_CLOSE => o.closing = true,
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        if o.closing {
            // Clear the pointer before destroying the window so nested messages cannot touch the state.
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let state = Box::from_raw(ptr);
            ReleaseCapture();
            DestroyWindow(hwnd);
            OPEN.with(|c| c.set(false));
            crate::remember_style(state.color, state.thickness);
        }
        result
    }
}
