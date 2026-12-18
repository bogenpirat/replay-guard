//! Notices when the user switches windows or the active window's title changes,
//! e.g. when the banking tab is closed or another tab is selected.
//!
//! The hooks are out-of-context, so the callback runs on the installing thread's
//! message loop; it only sets a flag that the main loop collects.

use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_NAMECHANGE, EVENT_SYSTEM_FOREGROUND, GetForegroundWindow, OBJID_WINDOW,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

static CHANGED: AtomicBool = AtomicBool::new(false);

/// Installs the hooks for the life of the process. Must be called on a thread that pumps messages.
pub fn install() -> bool {
    // The two events are far apart, and a single ranged hook would receive
    // every object event in between, so each one gets its own hook.
    [EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_NAMECHANGE]
        .into_iter()
        .all(|event| {
            // SAFETY: `on_event` matches WINEVENTPROC; out-of-context hooks need no module handle.
            let hook = unsafe {
                SetWinEventHook(
                    event,
                    event,
                    std::ptr::null_mut(),
                    Some(on_event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            };
            !hook.is_null()
        })
}

/// True if a relevant change happened since the last call.
pub fn take_changed() -> bool {
    CHANGED.swap(false, Ordering::Relaxed)
}

unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    let relevant = event == EVENT_SYSTEM_FOREGROUND
        || (id_object == OBJID_WINDOW && id_child == 0 && hwnd == unsafe { GetForegroundWindow() });
    if relevant {
        CHANGED.store(true, Ordering::Relaxed);
    }
}
