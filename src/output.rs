//! PNG encoding and clipboard access.

use crate::capture::Image;
use std::path::Path;
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn to_rgba(img: &Image) -> Vec<u8> {
    let mut out = img.data.clone();
    for px in out.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
    out
}

pub fn encode_png(img: &Image) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(img.data.len() / 4);
    {
        let mut enc = png::Encoder::new(&mut bytes, img.w as u32, img.h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        // Fast compression, so full-screen images do not make the user wait.
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&to_rgba(img)).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
    }
    Ok(bytes)
}

pub fn write_file(bytes: &[u8], path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

pub fn save_png(img: &Image, path: &Path) -> Result<(), String> {
    write_file(&encode_png(img)?, path)
}

unsafe fn set_data(format: u32, bytes: &[u8]) -> bool {
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if h.is_null() {
            return false;
        }
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() {
            GlobalFree(h);
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        GlobalUnlock(h);
        if SetClipboardData(format, h as _).is_null() {
            GlobalFree(h);
            return false;
        }
        true
    }
}

fn open_clipboard(owner: HWND) -> bool {
    // Another app may hold the clipboard briefly; retry a few times.
    for _ in 0..10 {
        if unsafe { OpenClipboard(owner) } != 0 {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}

/// Puts the image on the clipboard as both CF_DIB and the "PNG" format.
pub fn copy_image(owner: HWND, img: &Image, png_bytes: Option<&[u8]>) -> bool {
    let row = img.w as usize * 4;
    let mut dib = Vec::with_capacity(40 + img.data.len());
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&img.w.to_le_bytes());
    dib.extend_from_slice(&img.h.to_le_bytes()); // positive: bottom-up
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    dib.extend_from_slice(&(img.data.len() as u32).to_le_bytes());
    dib.extend_from_slice(&[0u8; 16]);
    for y in (0..img.h as usize).rev() {
        dib.extend_from_slice(&img.data[y * row..(y + 1) * row]);
    }

    if !open_clipboard(owner) {
        return false;
    }
    unsafe {
        EmptyClipboard();
        let ok = set_data(CF_DIB, &dib);
        if let Some(png) = png_bytes {
            let fmt = RegisterClipboardFormatW(wide("PNG").as_ptr());
            if fmt != 0 {
                set_data(fmt, png);
            }
        }
        CloseClipboard();
        ok
    }
}

pub fn copy_text(owner: HWND, text: &str) -> bool {
    let w = wide(text);
    let bytes: Vec<u8> = w.iter().flat_map(|c| c.to_le_bytes()).collect();
    if !open_clipboard(owner) {
        return false;
    }
    unsafe {
        EmptyClipboard();
        let ok = set_data(CF_UNICODETEXT, &bytes);
        CloseClipboard();
        ok
    }
}

/// Builds a non-clashing file path in the save folder: "SnapMark_YYYY-MM-DD_HH-MM-SS.png".
pub fn timestamped_path(dir: &Path) -> std::path::PathBuf {
    let t = unsafe {
        let mut t = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
        t
    };
    let stem = format!("SnapMark_{:04}-{:02}-{:02}_{:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let mut path = dir.join(format!("{stem}.png"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem}_{n}.png"));
        n += 1;
    }
    path
}
