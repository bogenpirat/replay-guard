//! Live check: does the NVIDIA API route work on this machine?
//!
//! Not part of the regular suite (the test is `#[ignore]`d). Run it with
//!
//! ```text
//! cargo nvidia-check
//! ```
//!
//! It talks to the running NVIDIA App the way the tray app does: starts Instant Replay
//! through `nvspapi64.dll` and confirms NVIDIA logged it. If Instant Replay was off
//! because you turned it off, it is switched off again afterwards.

use std::fmt::Display;
use std::time::{Duration, Instant};

use replay_guard::log_parse::{LogParser, OffReason, ReplayState};
use replay_guard::log_tail::LogFollower;
use replay_guard::shadowplay::ShadowPlayApi;

const CONFIRM_TIMEOUT: Duration = Duration::from_secs(10);

#[test]
#[ignore = "talks to the running NVIDIA App; run with `cargo nvidia-check`"]
fn nvidia_api_route_works() {
    println!("\nChecking the NVIDIA API route on this machine\n");
    let mut log = step("read NVIDIA's capture log", NvidiaLog::open());
    let before = log.state;
    println!("    Instant Replay before the check: {}", describe(before));

    let api = step("load nvspapi64.dll and create the API interface", ShadowPlayApi::connect());
    step(
        "reach the ShadowPlay service over NVIDIA's message bus",
        api.instant_replay_session(),
    );
    step("send the Instant Replay start command", api.start_instant_replay());
    step(
        "NVIDIA reports Instant Replay as running",
        expect_state(log.next_state(CONFIRM_TIMEOUT), ReplayState::On),
    );

    match before {
        Some(ReplayState::Off(OffReason::User | OffReason::Unknown)) => {
            step("restore: send the stop command", api.stop_instant_replay());
            let restored = log.next_state(CONFIRM_TIMEOUT);
            step(
                "restore: NVIDIA reports Instant Replay as stopped",
                match restored {
                    Some(ReplayState::Off(_)) => Ok(()),
                    other => Err(format!("saw {} instead", describe(other))),
                },
            );
        }
        Some(ReplayState::Off(OffReason::ProtectedContent)) => {
            println!("    note: it was off for protected content; left on (NVIDIA turns it off again if that is still on screen)");
        }
        None => println!("    note: the state before was unknown; Instant Replay is now on"),
        Some(ReplayState::On) => {}
    }
    println!("\nThe NVIDIA API route works.\n");
}

/// Prints a passed step, or fails the test naming the step that broke.
fn step<T, E: Display>(name: &str, result: Result<T, E>) -> T {
    match result {
        Ok(value) => {
            println!("  ok    {name}");
            value
        }
        Err(e) => {
            println!("  FAIL  {name}: {e}");
            panic!("NVIDIA API route is broken at: {name}: {e}");
        }
    }
}

fn expect_state(seen: Option<ReplayState>, expected: ReplayState) -> Result<(), String> {
    match seen {
        Some(state) if state == expected => Ok(()),
        other => Err(format!(
            "expected {expected:?} within {}s, saw {}",
            CONFIRM_TIMEOUT.as_secs(),
            describe(other)
        )),
    }
}

fn describe(state: Option<ReplayState>) -> String {
    match state {
        None => "nothing / unknown".into(),
        Some(ReplayState::On) => "on".into(),
        Some(ReplayState::Off(reason)) => format!("off ({reason:?})"),
    }
}

/// NVIDIA's capture log, followed from its current end.
struct NvidiaLog {
    follower: LogFollower,
    parser: LogParser,
    state: Option<ReplayState>,
}

impl NvidiaLog {
    fn open() -> std::io::Result<Self> {
        let mut follower = LogFollower::new(LogFollower::default_dir());
        let mut parser = LogParser::default();
        let history = follower.read_history()?;
        let state = parser.feed_all(history.iter().map(String::as_str));
        Ok(Self { follower, parser, state })
    }

    /// The first state change NVIDIA logs from now on, if any within `timeout`.
    fn next_state(&mut self, timeout: Duration) -> Option<ReplayState> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let lines = self.follower.poll().unwrap_or_default();
            if let Some(state) = lines.iter().find_map(|line| self.parser.feed(line)) {
                self.state = Some(state);
                return Some(state);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        None
    }
}
