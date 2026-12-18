//! Tray icon with a coloured status dot and the helper's menu.

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::guard::Status;

pub enum Command {
    RetryNow,
    SetPaused(bool),
    SetAutostart(bool),
    OpenLogFolder,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    status_item: MenuItem,
    retry_item: MenuItem,
    pause_item: CheckMenuItem,
    autostart_item: CheckMenuItem,
    open_log_item: MenuItem,
    quit_item: MenuItem,
    shown: Option<Status>,
}

impl Tray {
    pub fn new(autostart: bool) -> Result<Self, Box<dyn std::error::Error>> {
        let status_item = MenuItem::new("Instant Replay: unknown", false, None);
        let retry_item = MenuItem::new("Turn Instant Replay on now", false, None);
        let pause_item = CheckMenuItem::new("Pause", true, false, None);
        let autostart_item = CheckMenuItem::new("Start with Windows", true, autostart, None);
        let open_log_item = MenuItem::new("Open log folder", true, None);
        let quit_item = MenuItem::new("Quit", true, None);
        let menu = Menu::with_items(&[
            &status_item,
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
            .with_icon(dot_icon(Status::Unknown)?)
            .with_tooltip("replay-guard")
            .build()?;
        Ok(Self {
            icon,
            status_item,
            retry_item,
            pause_item,
            autostart_item,
            open_log_item,
            quit_item,
            shown: None,
        })
    }

    /// Updates icon, tooltip and menu; cheap when the status has not changed.
    pub fn show(&mut self, status: Status, replay_is_off: bool) {
        self.retry_item.set_enabled(replay_is_off);
        if self.shown == Some(status) {
            return;
        }
        self.shown = Some(status);
        let text = status_text(status);
        self.status_item.set_text(text);
        let _ = self.icon.set_tooltip(Some(format!("replay-guard: {text}")));
        if let Ok(icon) = dot_icon(status) {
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

fn status_text(status: Status) -> &'static str {
    match status {
        Status::Unknown => "Instant Replay: unknown (waiting for NVIDIA)",
        Status::On => "Instant Replay: on",
        Status::OffByUser => "Instant Replay: off (turned off by you)",
        Status::WaitingToRestore => "Instant Replay: off (protected content), will restore",
        Status::Paused => "Paused",
    }
}

/// A 32×32 anti-aliased filled circle in the status colour.
fn dot_icon(status: Status) -> Result<Icon, tray_icon::BadIcon> {
    const SIZE: u32 = 32;
    let (r, g, b) = match status {
        Status::On => (0x2e, 0xa0, 0x43),
        Status::WaitingToRestore => (0xf0, 0x8c, 0x00),
        Status::OffByUser => (0xc0, 0x39, 0x2b),
        Status::Paused | Status::Unknown => (0x8a, 0x8a, 0x8a),
    };
    let center = (SIZE as f32 - 1.0) / 2.0;
    let radius = SIZE as f32 * 0.4;
    let rgba = (0..SIZE * SIZE)
        .flat_map(|i| {
            let (x, y) = ((i % SIZE) as f32, (i / SIZE) as f32);
            let distance = ((x - center).powi(2) + (y - center).powi(2)).sqrt();
            let coverage = (radius - distance + 0.5).clamp(0.0, 1.0);
            [r, g, b, (coverage * 255.0) as u8]
        })
        .collect();
    Icon::from_rgba(rgba, SIZE, SIZE)
}
