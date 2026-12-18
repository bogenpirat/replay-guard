//! Keeps NVIDIA Instant Replay on after the NVIDIA App auto-disables it for protected content.

pub mod guard;
pub mod log_parse;
pub mod log_tail;
pub mod replay_starter;
pub mod shadowplay;
pub mod win;
