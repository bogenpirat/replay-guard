#![windows_subsystem = "windows"]

//! Tray helper that turns NVIDIA Instant Replay back on after the NVIDIA App
//! switched it off for protected content (e.g. a banking website).

use std::time::Instant;

use replay_guard::guard::{Action, Guard};
use replay_guard::hotkey::Shortcut;
use replay_guard::log_parse::{LogParser, ReplayState};
use replay_guard::log_tail::LogFollower;
use replay_guard::tray::{Command, Tray, TrayState};
use replay_guard::{applog, autostart, replay_switch, win, window_watch};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PostQuitMessage, SetTimer, TranslateMessage, WM_TIMER,
};

const TICK_MS: u32 = 1000;

fn main() {
    if !win::claim_single_instance(r"Local\replay-guard-single-instance") {
        return;
    }
    applog::write("started");
    win::enable_dpi_awareness();
    let mut app = match App::new() {
        Ok(app) => app,
        Err(e) => {
            applog::write(format!("startup failed: {e}"));
            win::warn_dialog(
                "replay-guard",
                &format!("replay-guard could not start:\n{e}"),
            );
            return;
        }
    };
    if !window_watch::install() {
        applog::write("window hooks unavailable; relying on the fallback timer");
    }
    // SAFETY: a thread timer (null window) posts WM_TIMER to this thread's queue.
    unsafe { SetTimer(std::ptr::null_mut(), 0, TICK_MS, None) };
    run_message_loop(|msg| {
        if msg.message == WM_TIMER && msg.hwnd.is_null() {
            app.tick();
        }
        app.handle_menu();
    });
    applog::write("stopped");
}

/// Pumps this thread's messages (tray icon, window hooks, timer) until WM_QUIT.
fn run_message_loop(mut after_each: impl FnMut(&MSG)) {
    let mut msg = MSG::default();
    // SAFETY: standard message pump on the thread that owns the tray window and hooks.
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        after_each(&msg);
    }
}

struct App {
    follower: LogFollower,
    parser: LogParser,
    guard: Guard,
    tray: Tray,
    log_error_reported: bool,
}

impl App {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let mut app = Self {
            follower: LogFollower::new(LogFollower::default_dir()),
            parser: LogParser::default(),
            guard: Guard::default(),
            tray: Tray::new(autostart::is_enabled())?,
            log_error_reported: false,
        };
        match app.follower.read_history() {
            Ok(lines) => {
                let last = app.parser.feed_all(lines.iter().map(String::as_str));
                if let Some(state) = last {
                    app.guard.observe(state, Instant::now());
                }
            }
            Err(e) => app.consume_log_lines(Err(e)),
        }
        app.sync_replay_switch(Instant::now());
        applog::write(format!("initial status: {:?}", app.guard.status()));
        app.refresh_tray();
        Ok(app)
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let lines = self.follower.poll();
        self.consume_log_lines(lines);
        self.sync_replay_switch(now);
        if window_watch::take_changed() {
            self.guard.window_changed(now);
        }
        if self.guard.tick(now) == Action::TurnOn {
            self.turn_on("automatic");
        }
        self.refresh_tray();
    }

    fn consume_log_lines(&mut self, lines: std::io::Result<Vec<String>>) {
        match lines {
            Ok(lines) => {
                if self.log_error_reported {
                    applog::write("NVIDIA capture log readable again");
                    self.log_error_reported = false;
                }
                let now = Instant::now();
                for state in lines.iter().filter_map(|line| self.parser.feed(line)) {
                    applog::write(format!("NVIDIA reports {state:?}"));
                    self.guard.observe(state, now);
                }
            }
            Err(e) if !self.log_error_reported => {
                applog::write(format!(
                    "cannot read NVIDIA capture log in {}: {e}",
                    self.follower.dir().display()
                ));
                self.log_error_reported = true;
            }
            Err(_) => {}
        }
    }

    /// Follows NVIDIA's saved Instant Replay switch, which changes without a log line when
    /// the NVIDIA service starts (e.g. after a reboot).
    fn sync_replay_switch(&mut self, now: Instant) {
        let Some(switch_on) = replay_switch::is_on() else {
            return;
        };
        if let Some(state) = self.guard.sync_switch(switch_on, now) {
            applog::write(format!("NVIDIA's saved switch says {state:?}"));
        }
    }

    /// Presses NVIDIA's Instant Replay shortcut. It is a toggle: the guard only asks for this
    /// while Instant Replay is known to be off.
    fn turn_on(&mut self, why: &str) {
        let Some(shortcut) = Shortcut::from_nvidia_config() else {
            applog::write(format!(
                "{why} attempt skipped: no Instant Replay shortcut set in the NVIDIA App"
            ));
            return;
        };
        match shortcut.press() {
            Ok(()) => applog::write(format!("{why} attempt: pressed {shortcut}")),
            Err(e) => applog::write(format!("{why} attempt: pressing {shortcut} failed: {e}")),
        }
    }

    fn handle_menu(&mut self) {
        while let Some(command) = self.tray.next_command() {
            match command {
                Command::RetryNow => {
                    if self.guard.retry_now(Instant::now()) == Action::TurnOn {
                        self.turn_on("manual");
                    }
                }
                Command::SetPaused(paused) => {
                    self.guard.set_paused(paused);
                    applog::write(if paused { "paused" } else { "resumed" });
                }
                Command::SetAutostart(enabled) => {
                    if let Err(e) = autostart::set_enabled(enabled) {
                        applog::write(format!("could not change autostart: {e}"));
                        self.tray.set_autostart_checked(!enabled);
                    }
                }
                Command::OpenLogFolder => {
                    let _ = std::process::Command::new("explorer")
                        .arg(applog::dir())
                        .spawn();
                }
                // SAFETY: posts WM_QUIT to this thread's queue, ending the message loop.
                Command::Quit => unsafe { PostQuitMessage(0) },
            }
            self.refresh_tray();
        }
    }

    fn refresh_tray(&mut self) {
        self.tray.show(TrayState {
            status: self.guard.status(),
            replay_is_off: matches!(self.guard.state(), Some(ReplayState::Off(_))),
            shortcut: Shortcut::from_nvidia_config(),
        });
    }
}
