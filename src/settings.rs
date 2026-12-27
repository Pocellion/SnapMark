//! Settings: %APPDATA%\SnapMark\settings.json

use crate::lang::tx;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// Global shortcut that opens region selection, e.g. "PrintScreen" or "Ctrl+Shift+S".
    pub hotkey_region: String,
    /// Global shortcut that opens with the whole capture area selected.
    pub hotkey_full: String,
    /// "all" = every monitor, "cursor" = the monitor under the cursor, "monitor" = monitor_index.
    pub scope: String,
    /// Used when scope is "monitor"; 1 is the leftmost monitor.
    pub monitor_index: usize,
    /// Pictures\SnapMark is used when this is empty.
    pub save_dir: String,
    /// Also write the PNG to the save folder when copying to the clipboard.
    pub auto_save: bool,
    /// Last used colour (RGB) and thickness.
    pub color: [u8; 3],
    pub thickness: f32,
    /// Shortcuts on the capture screen.
    pub keys: Keys,
    /// Interface language: "auto" (Windows display language), "en" or "tr".
    pub language: String,
}

/// Shortcuts that apply on the capture screen (overlay). An empty string means no shortcut.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Keys {
    pub pen: String,
    pub line: String,
    pub arrow: String,
    pub rect: String,
    pub marker: String,
    pub text: String,
    pub number: String,
    pub copy: String,
    pub save: String,
    pub copy_path: String,
    pub undo: String,
    pub redo: String,
    pub select_all: String,
}

impl Default for Keys {
    fn default() -> Self {
        Keys {
            pen: "P".into(),
            line: "L".into(),
            arrow: "A".into(),
            rect: "B".into(),
            marker: "M".into(),
            text: "T".into(),
            number: "N".into(),
            copy: "C".into(),
            save: "Ctrl+S".into(),
            copy_path: "Ctrl+Shift+C".into(),
            undo: "Ctrl+Z".into(),
            redo: "Ctrl+Y".into(),
            select_all: "Ctrl+A".into(),
        }
    }
}

/// Every configurable shortcut: (id, English name, is it a global shortcut). Use `label` for the
/// name in the current interface language.
pub const BINDINGS: [(&str, &str, bool); 15] = [
    ("hotkey_region", "Capture region", true),
    ("hotkey_full", "Capture full screen", true),
    ("copy", "Copy to clipboard", false),
    ("save", "Save", false),
    ("copy_path", "Save and copy file path", false),
    ("pen", "Pen", false),
    ("line", "Line", false),
    ("arrow", "Arrow", false),
    ("rect", "Rectangle", false),
    ("marker", "Highlighter", false),
    ("text", "Text", false),
    ("number", "Number stamp", false),
    ("undo", "Undo", false),
    ("redo", "Redo", false),
    ("select_all", "Select whole area", false),
];

impl Default for Settings {
    fn default() -> Self {
        Settings {
            hotkey_region: "PrintScreen".into(),
            hotkey_full: "Ctrl+PrintScreen".into(),
            scope: "all".into(),
            monitor_index: 1,
            save_dir: String::new(),
            auto_save: true,
            color: [230, 30, 40],
            thickness: 3.0,
            keys: Keys::default(),
            language: "auto".into(),
        }
    }
}

pub fn app_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("SnapMark")
}

pub fn settings_path() -> PathBuf {
    app_dir().join("settings.json")
}

pub fn log(msg: &str) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(app_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(app_dir().join("snapmark.log")) {
        let _ = writeln!(f, "{msg}");
    }
}

/// Name of a configurable shortcut in the current interface language.
pub fn label(id: &str) -> &'static str {
    match id {
        "hotkey_region" => tx("Capture region", "Bölge yakala"),
        "hotkey_full" => tx("Capture full screen", "Tam ekran yakala"),
        "copy" => tx("Copy to clipboard", "Panoya kopyala"),
        "save" => tx("Save", "Kaydet"),
        "copy_path" => tx("Save and copy file path", "Kaydet ve dosya yolunu kopyala"),
        "pen" => tx("Pen", "Kalem"),
        "line" => tx("Line", "Çizgi"),
        "arrow" => tx("Arrow", "Ok"),
        "rect" => tx("Rectangle", "Dikdörtgen"),
        "marker" => tx("Highlighter", "Fosforlu kalem"),
        "text" => tx("Text", "Yazı"),
        "number" => tx("Number stamp", "Numara damgası"),
        "undo" => tx("Undo", "Geri al"),
        "redo" => tx("Redo", "Yinele"),
        "select_all" => tx("Select whole area", "Tüm alanı seç"),
        _ => "",
    }
}

impl Settings {
    fn slot(&mut self, id: &str) -> Option<&mut String> {
        Some(match id {
            "hotkey_region" => &mut self.hotkey_region,
            "hotkey_full" => &mut self.hotkey_full,
            "pen" => &mut self.keys.pen,
            "line" => &mut self.keys.line,
            "arrow" => &mut self.keys.arrow,
            "rect" => &mut self.keys.rect,
            "marker" => &mut self.keys.marker,
            "text" => &mut self.keys.text,
            "number" => &mut self.keys.number,
            "copy" => &mut self.keys.copy,
            "save" => &mut self.keys.save,
            "copy_path" => &mut self.keys.copy_path,
            "undo" => &mut self.keys.undo,
            "redo" => &mut self.keys.redo,
            "select_all" => &mut self.keys.select_all,
            _ => return None,
        })
    }

    pub fn key(&self, id: &str) -> String {
        self.clone().slot(id).map(|s| s.clone()).unwrap_or_default()
    }

    pub fn set_key(&mut self, id: &str, value: &str) {
        if let Some(slot) = self.slot(id) {
            *slot = value.to_string();
        }
    }

    pub fn load() -> Settings {
        match std::fs::read_to_string(settings_path()) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                log(&format!("could not read settings.json, using defaults: {e}"));
                Settings::default()
            }),
            Err(_) => {
                let s = Settings::default();
                s.save();
                s
            }
        }
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(app_dir());
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(settings_path(), text);
        }
    }

    pub fn save_dir(&self) -> PathBuf {
        if !self.save_dir.trim().is_empty() {
            return PathBuf::from(self.save_dir.trim());
        }
        pictures_dir().join("SnapMark")
    }
}

pub const MOD_ALT: u32 = 1;
pub const MOD_CONTROL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;

/// Parses text such as "Ctrl+Shift+S" into a (modifier flags, virtual-key code) pair.
pub fn parse_hotkey(text: &str) -> Option<(u32, u32)> {
    let mut mods = 0u32;
    let mut vk = None;
    for part in text.split('+') {
        let p = part.trim().to_ascii_lowercase();
        match p.as_str() {
            "" => return None,
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "shift" => mods |= MOD_SHIFT,
            "alt" => mods |= MOD_ALT,
            "win" | "windows" => mods |= MOD_WIN,
            "printscreen" | "prtsc" | "prtscn" | "print" => vk = Some(0x2C),
            "pause" => vk = Some(0x13),
            "insert" => vk = Some(0x2D),
            "home" => vk = Some(0x24),
            "end" => vk = Some(0x23),
            "scrolllock" => vk = Some(0x91),
            "space" => vk = Some(0x20),
            "tab" => vk = Some(0x09),
            "delete" | "del" => vk = Some(0x2E),
            "pageup" => vk = Some(0x21),
            "pagedown" => vk = Some(0x22),
            _ => {
                if let Some(n) = p.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
                    if (1..=24).contains(&n) {
                        vk = Some(0x70 + n - 1);
                        continue;
                    }
                }
                let b = p.as_bytes();
                if b.len() == 1 && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit()) {
                    vk = Some(b[0].to_ascii_uppercase() as u32);
                } else {
                    return None;
                }
            }
        }
    }
    vk.map(|v| (mods, v))
}

/// The user's real Pictures folder, even when it is redirected to OneDrive.
fn pictures_dir() -> PathBuf {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath};
    unsafe {
        let mut p: *mut u16 = std::ptr::null_mut();
        if SHGetKnownFolderPath(&FOLDERID_Pictures, 0, std::ptr::null_mut(), &mut p) == 0 && !p.is_null() {
            let mut len = 0;
            while *p.add(len) != 0 {
                len += 1;
            }
            let path = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            CoTaskMemFree(p as _);
            return PathBuf::from(path);
        }
        if !p.is_null() {
            CoTaskMemFree(p as _);
        }
    }
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join("Pictures")
}

/// Formats a (modifier flags, virtual-key code) pair as text such as "Ctrl+Shift+S".
/// Returns None for keys that are not supported.
pub fn format_hotkey(mods: u32, vk: u32) -> Option<String> {
    let key = match vk {
        0x2C => "PrintScreen".to_string(),
        0x13 => "Pause".to_string(),
        0x2D => "Insert".to_string(),
        0x24 => "Home".to_string(),
        0x23 => "End".to_string(),
        0x91 => "ScrollLock".to_string(),
        0x20 => "Space".to_string(),
        0x09 => "Tab".to_string(),
        0x2E => "Delete".to_string(),
        0x21 => "PageUp".to_string(),
        0x22 => "PageDown".to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x70 + 1),
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        _ => return None,
    };
    let mut out = String::new();
    for (flag, name) in [(MOD_CONTROL, "Ctrl+"), (MOD_ALT, "Alt+"), (MOD_SHIFT, "Shift+"), (MOD_WIN, "Win+")] {
        if mods & flag != 0 {
            out.push_str(name);
        }
    }
    out.push_str(&key);
    Some(out)
}
