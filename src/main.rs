#![windows_subsystem = "windows"]

//! Tray helper that turns NVIDIA Instant Replay back on after the NVIDIA App
//! switched it off for protected content (e.g. a banking website).

use std::time::Instant;

use replay_guard::api_health::{ApiHealth, HealthTracker};
use replay_guard::guard::{Action, Guard};
use replay_guard::log_parse::{LogParser, ReplayState};
use replay_guard::log_tail::LogFollower;
use replay_guard::replay_starter::{ApiCall, ApiOutcome, ReplayStarter};
use replay_guard::tray::{Command, Tray, TrayState};
use replay_guard::{applog, autostart, hotkey, replay_switch, win, window_watch};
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
            win::warn_dialog("replay-guard", &format!("replay-guard could not start:\n{e}"));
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
    starter: ReplayStarter,
    api_health: HealthTracker,
    /// Why the in-flight API request was made, for the log.
    pending_reason: &'static str,
    log_error_reported: bool,
}

impl App {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let mut app = Self {
            follower: LogFollower::new(LogFollower::default_dir()),
            parser: LogParser::default(),
            guard: Guard::default(),
            tray: Tray::new(autostart::is_enabled())?,
            starter: ReplayStarter::spawn(),
            api_health: HealthTracker::default(),
            pending_reason: "",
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
        if let Some(outcome) = self.starter.poll_outcome() {
            self.handle_api_outcome(outcome);
        }
        if self.guard.tick(now) == Action::TurnOn {
            self.turn_on("automatic");
        }
        self.probe_api_if_due(now);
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

    /// Starts Instant Replay through NVIDIA's API on the worker thread.
    fn turn_on(&mut self, why: &'static str) {
        if self.starter.request(ApiCall::Start) {
            self.pending_reason = why;
            applog::write(format!("{why} attempt: starting Instant Replay via the NVIDIA API"));
        } else {
            applog::write(format!("{why} attempt skipped: previous API call still running"));
        }
    }

    /// Checks the API while it is safe to (Instant Replay on), at startup and while broken.
    fn probe_api_if_due(&mut self, now: Instant) {
        let replay_is_on = self.guard.state() == Some(ReplayState::On);
        if !self.starter.is_busy() && self.api_health.take_probe_slot(now, replay_is_on) {
            self.starter.request(ApiCall::Probe);
        }
    }

    fn handle_api_outcome(&mut self, outcome: ApiOutcome) {
        if let Some(health) = self.api_health.record(outcome.result.is_ok()) {
            applog::write(match health {
                ApiHealth::Working => "NVIDIA API works".to_owned(),
                _ => format!("NVIDIA API unavailable, restores will press the hotkey ({:?} failed)", outcome.call),
            });
        }
        if let (ApiCall::Start, Err(e)) = (outcome.call, &outcome.result) {
            let why = self.pending_reason;
            applog::write(format!("{why} attempt: NVIDIA API failed ({e})"));
            self.press_hotkey_fallback(why);
        } else if let (ApiCall::Probe, Err(e)) = (outcome.call, &outcome.result) {
            applog::write(format!("API probe failed: {e}"));
        }
    }

    /// Last resort when the API fails. The hotkey is a toggle, so only while still off.
    fn press_hotkey_fallback(&mut self, why: &str) {
        if !matches!(self.guard.state(), Some(ReplayState::Off(_))) {
            applog::write(format!("{why} attempt: no hotkey fallback, state is {:?}", self.guard.state()));
            return;
        }
        let keys = hotkey::toggle_keys();
        match hotkey::press_chord(&keys) {
            Ok(()) => applog::write(format!("{why} attempt: pressed hotkey {keys:02X?} instead")),
            Err(e) => applog::write(format!("{why} attempt: hotkey fallback failed: {e}")),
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
                    let _ = std::process::Command::new("explorer").arg(applog::dir()).spawn();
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
            api: self.api_health.health(),
            replay_is_off: matches!(self.guard.state(), Some(ReplayState::Off(_))),
        });
    }
}
