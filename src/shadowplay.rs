//! Direct access to the NVIDIA App's ShadowPlay client API (`nvspapi64.dll`), the same
//! interface the NVIDIA Overlay uses to start Instant Replay. No keystrokes involved.
//!
//! The API is undocumented. Layouts below were derived from `nvspapi64.dll` and the
//! Overlay's `ShareServer.dll` (NVIDIA App, December 2026): every argument struct begins
//! with a u32 header of `(struct version << 16) | struct size`, and every method is
//! `HRESULT method(this, args*)` reached through the interface's vtable.
//!
//! Calls are synchronous IPC to the NVIDIA container service and can block for seconds
//! (up to ~30 s if the message bus is unreachable), so keep them off the UI thread.

use std::ffi::c_void;
use std::fmt;
use std::path::PathBuf;
use std::ptr::NonNull;

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;

use crate::win::wide;

/// API client id to register as (accepted range 3..=11). Ids 3..=9 join NVIDIA's message bus
/// under one fixed address each, which only one process can hold (5, `ShadowPlayApi_OSCUI`,
/// belongs to the running Overlay). Ids 10 and 11 get a per-process address
/// (`ShadowPlayApi_OverlaySDK#<pid>` for 11), so any number of processes can connect at once,
/// e.g. the tray app and the live check.
pub const DEFAULT_CLIENT_ID: i32 = 11;
const API_VERSION: u32 = 0x10008;
/// Instant Replay capture session.
const SESSION_TYPE_INSTANT_REPLAY: u32 = 1;
/// Controller the Overlay uses for Instant Replay (logged by NVIDIA as `OSCUI`).
const CONTROLLER_OVERLAY: u32 = 3;

/// vtable slots of the `CShadowPlayApi` interface.
const SLOT_CREATE_CAPTURE_SESSION: usize = 10;
const SLOT_CAPTURE_SESSION_CONTROL: usize = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ControlCommand {
    StartInstantReplay = 3,
    StopInstantReplay = 4,
}

#[derive(Debug)]
pub enum ApiError {
    Load(std::io::Error),
    MissingExport,
    Failed { call: &'static str, hresult: i32 },
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(e) => write!(f, "cannot load nvspapi64.dll: {e}"),
            Self::MissingExport => f.write_str("nvspapi64.dll has no CreateShadowPlayApiInterface"),
            Self::Failed { call, hresult } => write!(f, "{call} failed with {:#010x}", *hresult as u32),
        }
    }
}

impl std::error::Error for ApiError {}

#[repr(C)]
struct CreateInterfaceArgs {
    header: u32,
    api_version: u32,
    client_id: i32,
    _pad: u32,
    interface_out: *mut *mut c_void,
}

#[repr(C)]
struct CreateCaptureSessionArgs {
    header: u32,
    reserved: u32,
    session_out: u64,
    session_type: u32,
    controller: u32,
    process_id: u32,
    _pad: u32,
}

#[repr(C)]
struct CaptureSessionControlArgs {
    header: u32,
    reserved: u32,
    session: u64,
    param_10: u32,
    param_14: u32,
    param_18: u32,
    _pad: u32,
    param_20: u64,
    command: u32,
    data_size: u32,
    data: *const c_void,
}

const _: () = assert!(size_of::<CreateInterfaceArgs>() == 0x18);
const _: () = assert!(size_of::<CreateCaptureSessionArgs>() == 0x20);
const _: () = assert!(size_of::<CaptureSessionControlArgs>() == 0x38);

const fn header<T>(version: u32) -> u32 {
    (version << 16) | size_of::<T>() as u32
}

type CreateInterfaceFn = unsafe extern "system" fn(*mut CreateInterfaceArgs) -> i32;
type MethodFn<A> = unsafe extern "system" fn(*mut c_void, *mut A) -> i32;

/// A connection to the ShadowPlay service through NVIDIA's client DLL.
/// The DLL stays loaded for the life of the process (the interface is a process-wide singleton).
pub struct ShadowPlayApi {
    interface: NonNull<c_void>,
}

impl ShadowPlayApi {
    pub fn connect() -> Result<Self, ApiError> {
        Self::connect_as(DEFAULT_CLIENT_ID)
    }

    /// Connects as API client `client_id`; the service gives each client id one bus address.
    pub fn connect_as(client_id: i32) -> Result<Self, ApiError> {
        let module = load_client_dll()?;
        // SAFETY: the name is NUL-terminated; the export has the signature declared above.
        let create: CreateInterfaceFn = unsafe {
            let proc = GetProcAddress(module, c"CreateShadowPlayApiInterface".as_ptr().cast())
                .ok_or(ApiError::MissingExport)?;
            std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateInterfaceFn>(proc)
        };
        let mut interface = std::ptr::null_mut();
        let mut args = CreateInterfaceArgs {
            header: header::<CreateInterfaceArgs>(1),
            api_version: API_VERSION,
            client_id,
            _pad: 0,
            interface_out: &mut interface,
        };
        // SAFETY: `args` is a valid, correctly laid out argument block.
        let hresult = unsafe { create(&mut args) };
        check("CreateShadowPlayApiInterface", hresult)?;
        let interface = NonNull::new(interface).ok_or(ApiError::Failed {
            call: "CreateShadowPlayApiInterface",
            hresult,
        })?;
        Ok(Self { interface })
    }

    /// Starts Instant Replay. Unlike the hotkey this is not a toggle: it never turns it off.
    pub fn start_instant_replay(&self) -> Result<(), ApiError> {
        self.control_instant_replay(ControlCommand::StartInstantReplay)
    }

    pub fn stop_instant_replay(&self) -> Result<(), ApiError> {
        self.control_instant_replay(ControlCommand::StopInstantReplay)
    }

    fn control_instant_replay(&self, command: ControlCommand) -> Result<(), ApiError> {
        let session = self.instant_replay_session()?;
        let mut args = CaptureSessionControlArgs {
            header: header::<CaptureSessionControlArgs>(5),
            reserved: 0,
            session,
            param_10: CONTROLLER_OVERLAY,
            param_14: 0,
            param_18: 0,
            _pad: 0,
            param_20: 0,
            command: command as u32,
            data_size: 0,
            data: std::ptr::null(),
        };
        // SAFETY: slot and argument layout match the interface (see module docs).
        let hresult = unsafe { self.call(SLOT_CAPTURE_SESSION_CONTROL, &mut args) };
        check("CaptureSessionControl", hresult)
    }

    /// Returns the Instant Replay session handle; the service hands out the same one to every caller.
    pub fn instant_replay_session(&self) -> Result<u64, ApiError> {
        let mut args = CreateCaptureSessionArgs {
            header: header::<CreateCaptureSessionArgs>(1),
            reserved: 0,
            session_out: 0,
            session_type: SESSION_TYPE_INSTANT_REPLAY,
            controller: CONTROLLER_OVERLAY,
            // SAFETY: GetCurrentProcessId has no preconditions.
            process_id: unsafe { GetCurrentProcessId() },
            _pad: 0,
        };
        // SAFETY: slot and argument layout match the interface (see module docs).
        let hresult = unsafe { self.call(SLOT_CREATE_CAPTURE_SESSION, &mut args) };
        check("CreateCaptureSession", hresult)?;
        Ok(args.session_out)
    }

    /// Calls vtable `slot` with `args`.
    ///
    /// # Safety
    /// `slot` must be a method taking a pointer to exactly `A`.
    unsafe fn call<A>(&self, slot: usize, args: &mut A) -> i32 {
        unsafe {
            let vtable = *self.interface.as_ptr().cast::<*const MethodFn<A>>();
            let method = *vtable.add(slot);
            method(self.interface.as_ptr(), args)
        }
    }
}

fn check(call: &'static str, hresult: i32) -> Result<(), ApiError> {
    if hresult >= 0 {
        Ok(())
    } else {
        Err(ApiError::Failed { call, hresult })
    }
}

/// Overrides the DLL path; point it at a missing file to try out the hotkey fallback.
pub const DLL_OVERRIDE_VAR: &str = "REPLAY_GUARD_NVSPAPI";

fn client_dll_path() -> PathBuf {
    if let Some(path) = std::env::var_os(DLL_OVERRIDE_VAR) {
        return path.into();
    }
    let program_files = std::env::var_os("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into());
    PathBuf::from(program_files).join(r"NVIDIA Corporation\NVIDIA App\ShadowPlay\nvspapi64.dll")
}

fn load_client_dll() -> Result<HMODULE, ApiError> {
    let path = client_dll_path();
    // Altered search path: the DLL's own dependencies resolve from its own folder.
    // SAFETY: the path is NUL-terminated.
    let module = unsafe {
        LoadLibraryExW(
            wide(&path.to_string_lossy()).as_ptr(),
            std::ptr::null_mut(),
            LOAD_WITH_ALTERED_SEARCH_PATH,
        )
    };
    if module.is_null() {
        Err(ApiError::Load(std::io::Error::last_os_error()))
    } else {
        Ok(module)
    }
}
