//! Screen capture and monitor information. All coordinates are physical pixels in
//! virtual-desktop space (x is negative when a second monitor sits to the left).

use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
}

#[derive(Clone, Debug)]
pub struct Monitor {
    pub rect: Rect,
    pub dpi: u32,
    pub primary: bool,
}

/// BGRA, top-down, alpha always 255.
pub struct Image {
    pub w: i32,
    pub h: i32,
    pub data: Vec<u8>,
}

unsafe extern "system" fn enum_proc(hmon: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> i32 {
    unsafe {
        let list = &mut *(lp as *mut Vec<Monitor>);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(hmon, &mut mi) != 0 {
            let (mut dx, mut dy) = (96u32, 96u32);
            GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let r = mi.rcMonitor;
            list.push(Monitor {
                rect: Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top },
                dpi: dx,
                primary: mi.dwFlags & 1 != 0, // MONITORINFOF_PRIMARY
            });
        }
        1
    }
}

/// Monitors are returned left to right, then top to bottom.
pub fn monitors() -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), std::ptr::null(), Some(enum_proc), &mut list as *mut _ as LPARAM);
    }
    list.sort_by_key(|m| (m.rect.x, m.rect.y));
    list
}

pub fn virtual_screen() -> Rect {
    unsafe {
        Rect {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN),
            y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            w: GetSystemMetrics(SM_CXVIRTUALSCREEN),
            h: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

pub fn cursor_pos() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// Captures the given virtual-desktop rectangle.
pub fn capture(area: Rect) -> Option<Image> {
    if area.w <= 0 || area.h <= 0 {
        return None;
    }
    unsafe {
        let screen = GetDC(null_mut());
        let mem = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = area.w;
        bi.bmiHeader.biHeight = -area.h; // top-down
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let dib = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if dib.is_null() || bits.is_null() {
            DeleteDC(mem);
            ReleaseDC(null_mut(), screen);
            return None;
        }
        let old = SelectObject(mem, dib as _);
        let ok = BitBlt(mem, 0, 0, area.w, area.h, screen, area.x, area.y, SRCCOPY | CAPTUREBLT);
        let len = (area.w as usize) * (area.h as usize) * 4;
        let mut data = vec![0u8; len];
        if ok != 0 {
            std::ptr::copy_nonoverlapping(bits as *const u8, data.as_mut_ptr(), len);
        }
        SelectObject(mem, old);
        DeleteObject(dib as _);
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
        if ok == 0 {
            return None;
        }
        for px in data.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Some(Image { w: area.w, h: area.h, data })
    }
}
