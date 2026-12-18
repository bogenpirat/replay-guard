//! Presses NVIDIA's "toggle Instant Replay" hotkey, as configured in the NVIDIA App.
//!
//! NVIDIA reads the hotkey through Raw Input, which only real or `SendInput`-injected
//! keystrokes produce, so the press cannot be aimed at NVIDIA alone: the focused window
//! sees it too.

use std::io;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW,
    SendInput,
};

use crate::win::read_hkcu_u32;

const SHADOWPLAY_KEY: &str = r"Software\NVIDIA Corporation\Global\ShadowPlay\NVSPCAPS";

/// Alt+Shift+F10, NVIDIA's default, used when the registry cannot be read.
pub const DEFAULT_TOGGLE: [u16; 3] = [0x12, 0x10, 0x79];

/// Virtual-key codes of the Instant Replay toggle, modifiers first.
pub fn toggle_keys() -> Vec<u16> {
    read_toggle_keys().unwrap_or_else(|| DEFAULT_TOGGLE.to_vec())
}

fn read_toggle_keys() -> Option<Vec<u16>> {
    let count = read_hkcu_u32(SHADOWPLAY_KEY, "IRToggleHKeyCount")?;
    if count == 0 || count > 8 {
        return None;
    }
    (0..count)
        .map(|i| {
            let vk = read_hkcu_u32(SHADOWPLAY_KEY, &format!("IRToggleHKey{i}"))?;
            u16::try_from(vk).ok().filter(|&vk| vk != 0)
        })
        .collect()
}

/// Presses every key in order, then releases them in reverse, as one atomic input batch.
pub fn press_chord(keys: &[u16]) -> io::Result<()> {
    let downs = keys.iter().map(|&vk| key_event(vk, 0));
    let ups = keys.iter().rev().map(|&vk| key_event(vk, KEYEVENTF_KEYUP));
    let inputs: Vec<INPUT> = downs.chain(ups).collect();
    // SAFETY: `inputs` is a live slice of fully initialised INPUT structs.
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn key_event(vk: u16, flags: u32) -> INPUT {
    // SAFETY: MapVirtualKeyW has no preconditions.
    let scan = unsafe { MapVirtualKeyW(vk.into(), MAPVK_VK_TO_VSC) } as u16;
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}
