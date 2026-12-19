//! The Instant Replay switch as the NVIDIA App saves it in the registry.
//!
//! The capture service writes this value every time the switch changes (in the same
//! function that logs `DVR Active = true/false`, just before the log line) and reads it back
//! when it starts. Restoring the saved state at startup is never logged, so after a reboot
//! the log alone cannot tell whether Instant Replay is on; this value can.

use crate::win::read_hkcu_u32;

/// NVIDIA's per-user ShadowPlay settings key.
pub const NVSPCAPS_KEY: &str = r"Software\NVIDIA Corporation\Global\ShadowPlay\NVSPCAPS";
/// REG_BINARY, 4 bytes: 1 while the switch is on (`_nvspcaps64.dll`, the `DVR Active` setter).
const SWITCH_VALUE: &str = "{1B1D3DAA-601D-49E5-8508-81736CA28C6D}";

/// Whether the Instant Replay switch is on; `None` if NVIDIA has not saved it (yet).
pub fn is_on() -> Option<bool> {
    read_hkcu_u32(NVSPCAPS_KEY, SWITCH_VALUE).map(|value| value != 0)
}
