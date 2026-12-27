//! Ayarlar: %APPDATA%\SnapMark\settings.json

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// Bölge seçimini açan global kısayol. Örn: "PrintScreen", "Ctrl+Shift+S".
    pub hotkey_region: String,
    /// Yakalama alanının tamamını seçili açan global kısayol.
    pub hotkey_full: String,
    /// "all" = tüm monitörler, "cursor" = imlecin olduğu monitör, "monitor" = monitor_index.
    pub scope: String,
    /// scope "monitor" iken kullanılır; 1 = en soldaki monitör.
    pub monitor_index: usize,
    /// Boşsa Resimler\SnapMark kullanılır.
    pub save_dir: String,
    /// Panoya kopyalarken PNG'yi ayrıca kayıt klasörüne de yaz.
    pub auto_save: bool,
    /// Son kullanılan renk (RGB) ve kalınlık.
    pub color: [u8; 3],
    pub thickness: f32,
}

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

impl Settings {
    pub fn load() -> Settings {
        match std::fs::read_to_string(settings_path()) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                log(&format!("settings.json okunamadi, varsayilanlar kullaniliyor: {e}"));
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

/// "Ctrl+Shift+S" gibi bir metni (modifier bayrakları, sanal tuş kodu) çiftine çevirir.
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

/// Kullanıcının gerçek Resimler klasörü (OneDrive'a yönlendirilmiş olsa bile).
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
