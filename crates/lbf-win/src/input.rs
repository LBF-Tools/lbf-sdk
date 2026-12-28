// SPDX-License-Identifier: MIT
//! Synthetic keyboard input.

use windows::Win32::UI::Input::KeyboardAndMouse::*;

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 } },
    }
}

/// Releases modifier keys that are still physically held (e.g. from a hotkey),
/// then sends Ctrl+V to the foreground window.
pub fn send_paste() -> bool {
    let mut seq = Vec::new();
    for m in [VK_LWIN, VK_RWIN, VK_SHIFT, VK_MENU, VK_CONTROL] {
        // SAFETY: plain key-state query.
        if unsafe { GetAsyncKeyState(m.0 as i32) } < 0 {
            seq.push(key(m, true));
        }
    }
    seq.extend([key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)]);
    // SAFETY: well-formed INPUT array.
    unsafe { SendInput(&seq, std::mem::size_of::<INPUT>() as i32) as usize == seq.len() }
}

/// Passes a Ctrl+V that a hotkey took on to the foreground window. While Ctrl is still held only V is sent, so the
/// next V press is again Ctrl+V.
pub fn resend_paste() -> bool {
    // SAFETY: plain key-state query.
    if unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } >= 0 {
        return send_paste();
    }
    let seq = [key(VK_V, false), key(VK_V, true)];
    // SAFETY: well-formed INPUT array.
    unsafe { SendInput(&seq, std::mem::size_of::<INPUT>() as i32) as usize == seq.len() }
}
