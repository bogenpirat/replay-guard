//! Turns NVIDIA's `CaptureCore.log` lines into Instant Replay state changes.
//!
//! Matching is on stable substrings only (no timestamps or thread ids), so small
//! format changes in NVIDIA App updates are tolerated.

/// Why Instant Replay was switched off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffReason {
    /// NVIDIA disabled it because protected content (e.g. a banking site) was on screen.
    ProtectedContent,
    /// Someone pressed the toggle hotkey or used the overlay.
    User,
    /// The log did not say.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayState {
    On,
    Off(OffReason),
}

const ACTIVE_TRUE: &str = "DVR Active = true";
const ACTIVE_FALSE: &str = "DVR Active = false";
const AUTO_DISABLE: &str = "Auto-Disable IR Session";
const USER_STOP: &str = "cmd: (IR_STOP)";

/// How many lines a reason marker stays attached to the next "DVR Active = false".
/// In real logs the gap is 1 line (auto) or 3 lines (user); other threads can interleave.
const MARKER_REACH: u32 = 40;

/// Stateful line parser: a reason marker is remembered until the state line follows it.
#[derive(Debug, Default)]
pub struct LogParser {
    pending_reason: Option<(OffReason, u32)>,
}

impl LogParser {
    /// Feeds one line; returns the new state if this line is a state change.
    pub fn feed(&mut self, line: &str) -> Option<ReplayState> {
        self.age_pending_reason();
        if line.contains(AUTO_DISABLE) {
            self.pending_reason = Some((OffReason::ProtectedContent, 0));
        } else if line.contains(USER_STOP) {
            self.pending_reason = Some((OffReason::User, 0));
        } else if line.contains(ACTIVE_TRUE) {
            self.pending_reason = None;
            return Some(ReplayState::On);
        } else if line.contains(ACTIVE_FALSE) {
            let reason = self.pending_reason.take().map_or(OffReason::Unknown, |(r, _)| r);
            return Some(ReplayState::Off(reason));
        }
        None
    }

    fn age_pending_reason(&mut self) {
        if let Some((_, age)) = &mut self.pending_reason {
            *age += 1;
            if *age > MARKER_REACH {
                self.pending_reason = None;
            }
        }
    }

    /// Feeds many lines; returns the last state change among them.
    pub fn feed_all<'a>(&mut self, lines: impl IntoIterator<Item = &'a str>) -> Option<ReplayState> {
        lines.into_iter().filter_map(|line| self.feed(line)).last()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Real excerpts from CaptureCore.log (NVIDIA App, 2026-12-18).
    const USER_OFF: &str = "\
[18:15:26:25:248][R][OVERLAY:29512:26676] CShadowPlayApi::CaptureSessionControl: IN hSession(0X1C80D7A65A0) eControlCmd(4)
[18:15:26:25:248][R][CNTNR:26564:51408] CServerImpl::CaptureSessionControl: IN pArgs[0X10615780] hSession(0X1C80D7A65A0) cmd: (IR_STOP) controller: (OSCUI)
[18:15:26:25:248][R][CNTNR:26564:51408] CCaptureSession::EvaluateDVRStop: IR(0) HL(0) DVR(1)
[18:15:26:25:248][R][CNTNR:26564:51408] DVR Active = false
[18:15:26:25:255][R][CNTNR:26564:51408] CCaptureSession::StopDVRCapture: IN";

    const USER_ON: &str = "\
[18:15:29:16:511][R][CNTNR:26564:51408] CServerImpl::CaptureSessionControl: IN pArgs[0X106175C0] hSession(0X1C80D7A65A0) cmd: (IR_START) controller: (OSCUI)
[18:15:29:16:511][R][CNTNR:26564:51408] DVR Active = true
[18:15:29:16:521][R][CNTNR:26564:61560] CCaptureSession::EvaluateAutoDVRStart: Starting DVR capture. IR(1) HL(0) nDisable(0)";

    const PROTECTED_OFF: &str = "\
[18:15:29:29:468][E][CNTNR:26564:53472] CVideoCapture::Capture: NvFBCH264GrabFrame failed with error = NVFBC_ERROR_PROTECTED_CONTENT
[18:15:29:29:554][R][CNTNR:26564:61560] CCaptureSession::IsDVRDisableRequired YES : err(121:0) hr(0X80004005)
[18:15:29:29:675][R][OVERLAY:29512:53540] CShadowPlayNotifications::EnqueueNotification: uMsg(0x4A), wParam(0x0), lParam(0xD64FF670) dwData(0x90C)
[18:15:29:29:675][R][CNTNR:26564:61560] CCaptureControl::DisableIR: Auto-Disable IR Session
[18:15:29:29:675][R][CNTNR:26564:61560] DVR Active = false
[18:15:29:29:675][R][CNTNR:26564:61560] CCaptureSession::EvaluateDVRStop: IR(0) HL(0) DVR(0)";

    fn last_state(log: &str) -> Option<ReplayState> {
        LogParser::default().feed_all(log.lines())
    }

    #[test]
    fn hotkey_off_is_a_user_off() {
        assert_eq!(last_state(USER_OFF), Some(ReplayState::Off(OffReason::User)));
    }

    #[test]
    fn hotkey_on_is_on() {
        assert_eq!(last_state(USER_ON), Some(ReplayState::On));
    }

    #[test]
    fn protected_content_off_is_recognised() {
        assert_eq!(
            last_state(PROTECTED_OFF),
            Some(ReplayState::Off(OffReason::ProtectedContent))
        );
    }

    #[test]
    fn full_session_ends_in_the_last_state() {
        let session = [USER_OFF, USER_ON, PROTECTED_OFF].join("\n");
        assert_eq!(
            last_state(&session),
            Some(ReplayState::Off(OffReason::ProtectedContent))
        );
        let session = [PROTECTED_OFF, USER_ON].join("\n");
        assert_eq!(last_state(&session), Some(ReplayState::On));
    }

    #[test]
    fn off_without_a_marker_has_unknown_reason() {
        assert_eq!(
            last_state("[x][R][CNTNR:1:2] DVR Active = false"),
            Some(ReplayState::Off(OffReason::Unknown))
        );
    }

    #[test]
    fn a_stale_marker_is_not_attributed() {
        let filler = "[x][R][OVERLAY:1:2] unrelated\n".repeat(MARKER_REACH as usize + 1);
        let log = format!("{AUTO_DISABLE}\n{filler}{ACTIVE_FALSE}");
        assert_eq!(last_state(&log), Some(ReplayState::Off(OffReason::Unknown)));
    }

    #[test]
    fn a_marker_is_not_reused_after_turning_on() {
        let log = format!("{AUTO_DISABLE}\n{ACTIVE_TRUE}\n{ACTIVE_FALSE}");
        assert_eq!(last_state(&log), Some(ReplayState::Off(OffReason::Unknown)));
    }

    #[test]
    fn unrelated_lines_yield_nothing() {
        assert_eq!(last_state("hello\nworld"), None);
    }
}
