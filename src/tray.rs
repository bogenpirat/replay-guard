//! Tray icon and the helper's menu.

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::guard::Status;
use crate::hotkey::Shortcut;
use crate::icon;
use crate::win::small_icon_size;

pub enum Command {
    RetryNow,
    SetPaused(bool),
    SetAutostart(bool),
    OpenLogFolder,
    Quit,
}

/// Everything the tray displays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayState {
    pub status: Status,
    pub replay_is_off: bool,
    /// The Instant Replay shortcut set in the NVIDIA App, which restores press.
    pub shortcut: Option<Shortcut>,
}

pub struct Tray {
    icon: TrayIcon,
    status_item: MenuItem,
    shortcut_item: MenuItem,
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
        let shortcut_item = MenuItem::new(shortcut_text(None), false, None);
        let retry_item = MenuItem::new("Turn Instant Replay on now", false, None);
        let pause_item = CheckMenuItem::new("Pause", true, false, None);
        let autostart_item = CheckMenuItem::new("Start with Windows", true, autostart, None);
        let open_log_item = MenuItem::new("Open log folder", true, None);
        let quit_item = MenuItem::new("Quit", true, None);
        let menu = Menu::with_items(&[
            &status_item,
            &shortcut_item,
            &PredefinedMenuItem::separator(),
            &retry_item,
            &pause_item,
            &autostart_item,
            &PredefinedMenuItem::separator(),
            &open_log_item,
            &quit_item,
        ])?;
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_icon(tray_icon(Status::Unknown)?)
            .with_tooltip("replay-guard")
            .build()?;
        Ok(Self {
            icon,
            status_item,
            shortcut_item,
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
        if self.shown.as_ref() == Some(&state) {
            return;
        }
        self.retry_item
            .set_enabled(state.replay_is_off && state.shortcut.is_some());
        self.status_item.set_text(status_text(state.status));
        self.shortcut_item
            .set_text(shortcut_text(state.shortcut.as_ref()));
        let mut tooltip = format!("replay-guard: {}", status_text(state.status));
        if state.shortcut.is_none() {
            tooltip.push('\n');
            tooltip.push_str(&shortcut_text(None));
        }
        let _ = self.icon.set_tooltip(Some(tooltip));
        if self
            .shown
            .as_ref()
            .is_none_or(|shown| shown.status != state.status)
            && let Ok(icon) = tray_icon(state.status)
        {
            let _ = self.icon.set_icon(Some(icon));
        }
        self.shown = Some(state);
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

fn tray_icon(status: Status) -> Result<Icon, tray_icon::BadIcon> {
    let size = small_icon_size();
    Icon::from_rgba(icon::render(status, size), size, size)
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

fn shortcut_text(shortcut: Option<&Shortcut>) -> String {
    match shortcut {
        Some(shortcut) => format!("Restores press {shortcut}"),
        None => "⚠ No Instant Replay shortcut set in the NVIDIA App: cannot restore".into(),
    }
}
