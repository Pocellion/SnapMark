//! Interface language. The app ships with English and Turkish; every user-facing string is
//! written at its call site as `tx("English", "Türkçe")`.

use std::sync::atomic::{AtomicU8, Ordering};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

const EN: u8 = 0;
const TR: u8 = 1;

static LANG: AtomicU8 = AtomicU8::new(EN);

/// Applies the `language` setting: "tr", "en", or anything else for the Windows display language.
/// The SNAPMARK_LANG environment variable overrides the setting (used by the render tests).
pub fn init(setting: &str) {
    let forced = std::env::var("SNAPMARK_LANG").ok();
    let lang = match forced.as_deref().unwrap_or(setting) {
        "tr" => TR,
        "en" => EN,
        // Primary language id 0x1F is Turkish.
        _ => {
            if unsafe { GetUserDefaultUILanguage() } & 0x3FF == 0x1F {
                TR
            } else {
                EN
            }
        }
    };
    LANG.store(lang, Ordering::Relaxed);
}

/// Picks the string for the current interface language.
pub fn tx(en: &'static str, tr: &'static str) -> &'static str {
    if LANG.load(Ordering::Relaxed) == TR { tr } else { en }
}
