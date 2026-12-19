//! Presses NVIDIA's "toggle Instant Replay" shortcut, as configured in the NVIDIA App.
//!
//! Letting the Overlay switch Instant Replay on itself is what keeps its other shortcuts
//! (e.g. saving a replay) working. NVIDIA reads the shortcut through Raw Input, which only
//! real or `SendInput`-injected keystrokes produce, so the press cannot be aimed at NVIDIA
//! alone: the focused window sees it too.

use std::fmt;
use std::io;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyNameTextW, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC,
    MapVirtualKeyW, SendInput,
};

use crate::replay_switch::NVSPCAPS_KEY;
use crate::win::read_hkcu_u32;

/// The Instant Replay toggle: virtual-key codes, modifiers first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut(Vec<u16>);

impl Shortcut {
    /// The toggle as currently set in the NVIDIA App; `None` if none is set.
    pub fn from_nvidia_config() -> Option<Self> {
        let count = read_hkcu_u32(NVSPCAPS_KEY, "IRToggleHKeyCount")?;
        if count == 0 || count > 8 {
            return None;
        }
        (0..count)
            .map(|i| {
                let vk = read_hkcu_u32(NVSPCAPS_KEY, &format!("IRToggleHKey{i}"))?;
                u16::try_from(vk).ok().filter(|&vk| vk != 0)
            })
            .collect::<Option<Vec<u16>>>()
            .map(Self)
    }

    /// Presses every key in order, then releases them in reverse, as one atomic input batch.
    pub fn press(&self) -> io::Result<()> {
        let downs = self.0.iter().map(|&vk| key_event(vk, 0));
        let ups = self
            .0
            .iter()
            .rev()
            .map(|&vk| key_event(vk, KEYEVENTF_KEYUP));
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
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<String> = self.0.iter().map(|&vk| key_name(vk)).collect();
        f.write_str(&names.join("+"))
    }
}

fn key_name(vk: u16) -> String {
    match vk {
        0x10 => "Shift".into(),
        0x11 => "Ctrl".into(),
        0x12 => "Alt".into(),
        0x5B | 0x5C => "Win".into(),
        0x30..=0x39 | 0x41..=0x5A => char::from(vk as u8).into(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => system_key_name(vk).unwrap_or_else(|| format!("key {vk:#04x}")),
    }
}

/// The keyboard layout's own name for a key.
fn system_key_name(vk: u16) -> Option<String> {
    // SAFETY: MapVirtualKeyW has no preconditions.
    let scan = unsafe { MapVirtualKeyW(vk.into(), MAPVK_VK_TO_VSC) };
    let mut buffer = [0u16; 32];
    // SAFETY: the buffer is live and its length is passed.
    let len = unsafe {
        GetKeyNameTextW(
            (scan << 16) as i32,
            buffer.as_mut_ptr(),
            buffer.len() as i32,
        )
    };
    (len > 0).then(|| String::from_utf16_lossy(&buffer[..len as usize]))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_default_toggle() {
        assert_eq!(
            Shortcut(vec![0x12, 0x10, 0x79]).to_string(),
            "Alt+Shift+F10"
        );
        assert_eq!(Shortcut(vec![0x11, 0x41]).to_string(), "Ctrl+A");
    }
}
