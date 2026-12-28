// SPDX-License-Identifier: MIT
//! Global hotkeys (`RegisterHotKey`), delivered as `Handler::on_hotkey`.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
};

/// A key combination such as Win+Shift+V.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Virtual-key code (`'V' as u32`).
    pub vk: u32,
}

impl Hotkey {
    /// Parses `"Win+Shift+V"`, `"Ctrl+Alt+H"` (letters, digits, F1–F24).
    pub fn parse(s: &str) -> Option<Hotkey> {
        let mut h = Hotkey { ctrl: false, alt: false, shift: false, win: false, vk: 0 };
        for part in s.split('+').map(|p| p.trim().to_ascii_lowercase()) {
            match part.as_str() {
                "ctrl" | "control" => h.ctrl = true,
                "alt" => h.alt = true,
                "shift" => h.shift = true,
                "win" | "windows" => h.win = true,
                k if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) => h.vk = k.to_ascii_uppercase().as_bytes()[0] as u32,
                "space" => h.vk = 0x20,
                "printscreen" | "prtsc" | "print" => h.vk = 0x2C,
                "`" | "backtick" => h.vk = 0xC0,
                "up" => h.vk = 0x26,
                "down" => h.vk = 0x28,
                "left" => h.vk = 0x25,
                "right" => h.vk = 0x27,
                "pageup" | "pgup" => h.vk = 0x21,
                "pagedown" | "pgdn" => h.vk = 0x22,
                "volumeup" => h.vk = 0xAF,
                "volumedown" => h.vk = 0xAE,
                "volumemute" => h.vk = 0xAD,
                k if k.starts_with('f') && k[1..].parse::<u32>().is_ok_and(|n| (1..=24).contains(&n)) => h.vk = 0x6F + k[1..].parse::<u32>().unwrap_or(1),
                _ => return None,
            }
        }
        (h.vk != 0).then_some(h)
    }

    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.win {
            parts.push("Win".to_string());
        }
        parts.push(match self.vk {
            0x70..=0x87 => format!("F{}", self.vk - 0x6F),
            0x20 => "Space".into(),
            0x2C => "PrintScreen".into(),
            0xC0 => "`".into(),
            0x26 => "Up".into(),
            0x28 => "Down".into(),
            0x25 => "Left".into(),
            0x27 => "Right".into(),
            0x21 => "PageUp".into(),
            0x22 => "PageDown".into(),
            0xAF => "VolumeUp".into(),
            0xAE => "VolumeDown".into(),
            0xAD => "VolumeMute".into(),
            v => char::from_u32(v).map(String::from).unwrap_or_default(),
        });
        parts.join("+")
    }

    fn modifiers(&self) -> HOT_KEY_MODIFIERS {
        let mut m = MOD_NOREPEAT;
        if self.ctrl {
            m |= MOD_CONTROL;
        }
        if self.alt {
            m |= MOD_ALT;
        }
        if self.shift {
            m |= MOD_SHIFT;
        }
        if self.win {
            m |= MOD_WIN;
        }
        m
    }
}

/// Registers `hk` for `hwnd` under `id`. False if another program already owns it.
pub fn register(hwnd: HWND, id: i32, hk: Hotkey) -> bool {
    // SAFETY: plain registration on our own window.
    unsafe { RegisterHotKey(Some(hwnd), id, hk.modifiers(), hk.vk).is_ok() }
}

/// Like [`register`], but holding the keys repeats (volume and brightness steps).
pub fn register_repeating(hwnd: HWND, id: i32, hk: Hotkey) -> bool {
    let m = HOT_KEY_MODIFIERS(hk.modifiers().0 & !MOD_NOREPEAT.0);
    // SAFETY: plain registration on our own window.
    unsafe { RegisterHotKey(Some(hwnd), id, m, hk.vk).is_ok() }
}

pub fn unregister(hwnd: HWND, id: i32) {
    // SAFETY: plain unregistration.
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_and_label() {
        let h = Hotkey::parse("Win+Shift+V").unwrap();
        assert!(h.win && h.shift && !h.ctrl && h.vk == 'V' as u32);
        assert_eq!(h.label(), "Shift+Win+V");
        assert_eq!(Hotkey::parse("ctrl+alt+f5").unwrap().vk, 0x74);
        assert!(Hotkey::parse("Ctrl+").is_none());
    }
}

#[cfg(test)]
mod more_tests {
    use super::*;

    #[test]
    fn parses_and_labels() {
        let h = Hotkey::parse("Ctrl+Alt+Up").unwrap();
        assert!(h.ctrl && h.alt && h.vk == 0x26);
        assert_eq!(h.label(), "Ctrl+Alt+Up");
        assert_eq!(Hotkey::parse("VolumeUp").unwrap().vk, 0xAF);
        assert_eq!(Hotkey::parse("Win+Shift+V").unwrap().label(), "Shift+Win+V");
        assert!(Hotkey::parse("Ctrl+Alt").is_none());
    }
}
