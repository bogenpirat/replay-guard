//! Tray icon and the helper's menu.

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::api_health::ApiHealth;
use crate::guard::Status;
use crate::icon::{self, IconSpec};
use crate::win::small_icon_size;

pub enum Command {
    RetryNow,
    SetPaused(bool),
    SetAutostart(bool),
    OpenLogFolder,
    Quit,
}

/// Everything the tray displays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayState {
    pub status: Status,
    pub api: ApiHealth,
    pub replay_is_off: bool,
}

pub struct Tray {
    icon: TrayIcon,
    status_item: MenuItem,
    method_item: MenuItem,
    retry_item: MenuItem,
    pause_item: CheckMenuItem,
    autostart_item: CheckMenuItem,
    open_log_item: MenuItem,
    quit_item: MenuItem,
    shown: Option<TrayState>,
}

impl Tray {
    pub fn new(autostart: bool) -> Result<Self, Box<dyn std::error::Error>> {
        let status_item = MenuItem::new(status_text(Status::Unknown), false, None);
        let method_item = MenuItem::new(method_text(ApiHealth::Unknown), false, None);
        let retry_item = MenuItem::new("Turn Instant Replay on now", false, None);
        let pause_item = CheckMenuItem::new("Pause", true, false, None);
        let autostart_item = CheckMenuItem::new("Start with Windows", true, autostart, None);
        let open_log_item = MenuItem::new("Open log folder", true, None);
        let quit_item = MenuItem::new("Quit", true, None);
        let menu = Menu::with_items(&[
            &status_item,
            &method_item,
            &PredefinedMenuItem::separator(),
            &retry_item,
            &pause_item,
            &autostart_item,
            &PredefinedMenuItem::separator(),
            &open_log_item,
            &quit_item,
        ])?;
        let initial = IconSpec {
            status: Status::Unknown,
            hotkey_fallback: false,
        };
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_icon(tray_icon(initial)?)
            .with_tooltip("replay-guard")
            .build()?;
        Ok(Self {
            icon,
            status_item,
            method_item,
            retry_item,
            pause_item,
            autostart_item,
            open_log_item,
            quit_item,
            shown: None,
        })
    }

    /// Updates icon, tooltip and menu; does nothing when nothing changed.
    pub fn show(&mut self, state: TrayState) {
        if self.shown == Some(state) {
            return;
        }
        self.shown = Some(state);
        let hotkey_fallback = state.api == ApiHealth::Broken;
        self.retry_item.set_enabled(state.replay_is_off);
        self.status_item.set_text(status_text(state.status));
        self.method_item.set_text(method_text(state.api));
        let tooltip = if hotkey_fallback {
            format!("replay-guard: {}\nNVIDIA API unavailable: using the hotkey", status_text(state.status))
        } else {
            format!("replay-guard: {}", status_text(state.status))
        };
        let _ = self.icon.set_tooltip(Some(tooltip));
        if let Ok(icon) = tray_icon(IconSpec {
            status: state.status,
            hotkey_fallback,
        }) {
            let _ = self.icon.set_icon(Some(icon));
        }
    }

    /// Next menu command clicked since the last call, if any.
    pub fn next_command(&self) -> Option<Command> {
        let event = MenuEvent::receiver().try_recv().ok()?;
        let id = event.id();
        if id == self.retry_item.id() {
            Some(Command::RetryNow)
        } else if id == self.pause_item.id() {
            Some(Command::SetPaused(self.pause_item.is_checked()))
        } else if id == self.autostart_item.id() {
            Some(Command::SetAutostart(self.autostart_item.is_checked()))
        } else if id == self.open_log_item.id() {
            Some(Command::OpenLogFolder)
        } else if id == self.quit_item.id() {
            Some(Command::Quit)
        } else {
            None
        }
    }

    /// Puts a check item back if applying its change failed.
    pub fn set_autostart_checked(&self, checked: bool) {
        self.autostart_item.set_checked(checked);
    }
}

fn tray_icon(spec: IconSpec) -> Result<Icon, tray_icon::BadIcon> {
    let size = small_icon_size();
    Icon::from_rgba(icon::render(spec, size), size, size)
}

fn status_text(status: Status) -> &'static str {
    match status {
        Status::Unknown => "Instant Replay: unknown (waiting for NVIDIA)",
        Status::On => "Instant Replay: on",
        Status::OffByUser => "Instant Replay: off (turned off by you)",
        Status::WaitingToRestore => "Instant Replay: off (protected content), will restore",
        Status::Paused => "Paused",
    }
}

fn method_text(api: ApiHealth) -> &'static str {
    match api {
        ApiHealth::Unknown => "Restores via the NVIDIA API (not checked yet)",
        ApiHealth::Working => "Restores via the NVIDIA API",
        ApiHealth::Broken => "⚠ NVIDIA API unavailable: restores press the hotkey",
    }
}
