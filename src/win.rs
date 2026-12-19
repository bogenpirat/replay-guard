//! Thin safe wrappers over the few raw Win32 calls this crate needs.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_SUCCESS, GetLastError};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MessageBoxW};

/// NUL-terminated UTF-16 copy of `s`, for passing to `W` APIs.
pub fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

/// Reads a little-endian u32 from a REG_BINARY or REG_DWORD value under HKCU.
pub fn read_hkcu_u32(subkey: &str, value: &str) -> Option<u32> {
    let bytes = read_hkcu(subkey, value, RRF_RT_REG_BINARY | RRF_RT_REG_DWORD)?;
    let first_four: [u8; 4] = bytes.get(..4)?.try_into().ok()?;
    Some(u32::from_le_bytes(first_four))
}

/// Reads a REG_SZ value under HKCU.
pub fn read_hkcu_string(subkey: &str, value: &str) -> Option<String> {
    let bytes = read_hkcu(subkey, value, RRF_RT_REG_SZ)?;
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .take_while(|&unit| unit != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

/// Writes a REG_SZ value under HKCU, creating the key if needed.
pub fn write_hkcu_string(subkey: &str, value: &str, data: &str) -> std::io::Result<()> {
    let data_w = wide(data);
    // SAFETY: all pointers reference live buffers; the size matches `data_w` in bytes.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(subkey).as_ptr(),
            wide(value).as_ptr(),
            REG_SZ,
            data_w.as_ptr().cast(),
            (data_w.len() * 2) as u32,
        )
    };
    win32_result(status)
}

/// Deletes a value under HKCU; succeeds if it did not exist.
pub fn delete_hkcu_value(subkey: &str, value: &str) -> std::io::Result<()> {
    // SAFETY: both strings are NUL-terminated and live for the call.
    let status = unsafe {
        RegDeleteKeyValueW(
            HKEY_CURRENT_USER,
            wide(subkey).as_ptr(),
            wide(value).as_ptr(),
        )
    };
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    win32_result(status)
}

fn read_hkcu(subkey: &str, value: &str, flags: u32) -> Option<Vec<u8>> {
    let mut buffer = vec![0u8; 4096];
    let mut size = buffer.len() as u32;
    // SAFETY: all pointers reference live, correctly sized buffers for the duration of the call.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(subkey).as_ptr(),
            wide(value).as_ptr(),
            flags,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    (status == ERROR_SUCCESS).then(|| {
        buffer.truncate(size as usize);
        buffer
    })
}

fn win32_result(status: u32) -> std::io::Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(status as i32))
    }
}

/// Claims a per-session named mutex; returns false if another instance already holds it.
/// The handle is deliberately leaked so the claim lasts for the life of the process.
pub fn claim_single_instance(name: &str) -> bool {
    // SAFETY: the name is NUL-terminated; a null security descriptor means the default.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide(name).as_ptr()) };
    // SAFETY: GetLastError has no preconditions.
    !handle.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS
}

/// Shows a blocking warning dialog (used only for fatal startup errors).
pub fn warn_dialog(title: &str, text: &str) {
    // SAFETY: both strings are NUL-terminated and live for the call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(text).as_ptr(),
            wide(title).as_ptr(),
            MB_ICONWARNING,
        );
    }
}

/// Opts into per-monitor DPI awareness so the tray icon is drawn at its real pixel size
/// instead of being scaled up blurrily. Call before creating any window.
pub fn enable_dpi_awareness() {
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    // SAFETY: no preconditions; fails harmlessly if awareness was already set.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Pixel size of a small icon (the tray icon size) at the current DPI.
pub fn small_icon_size() -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
    // SAFETY: GetSystemMetrics has no preconditions.
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) };
    u32::try_from(size).unwrap_or(16).clamp(16, 64)
}
