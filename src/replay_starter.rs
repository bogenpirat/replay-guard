//! Runs ShadowPlay API calls on a worker thread, so a slow or hung NVIDIA service
//! never freezes the tray.

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;

use crate::shadowplay::{ApiError, ShadowPlayApi};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiCall {
    /// Start Instant Replay.
    Start,
    /// Check the API works without changing anything (only safe while Instant Replay is on).
    Probe,
}

#[derive(Debug)]
pub struct ApiOutcome {
    pub call: ApiCall,
    pub result: Result<(), String>,
}

/// Owns the worker thread; requests and outcomes travel over channels.
pub struct ReplayStarter {
    requests: Sender<ApiCall>,
    outcomes: Receiver<ApiOutcome>,
    pending: Option<ApiCall>,
}

impl ReplayStarter {
    pub fn spawn() -> Self {
        let (requests, request_rx) = mpsc::channel::<ApiCall>();
        let (outcome_tx, outcomes) = mpsc::channel();
        thread::Builder::new()
            .name("shadowplay-api".into())
            .spawn(move || {
                // Connected lazily and kept: the interface is a per-process singleton.
                let mut api: Option<ShadowPlayApi> = None;
                for call in request_rx {
                    let result = perform(&mut api, call).map_err(|e| e.to_string());
                    if outcome_tx.send(ApiOutcome { call, result }).is_err() {
                        break;
                    }
                }
            })
            .expect("spawn shadowplay-api thread");
        Self {
            requests,
            outcomes,
            pending: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.pending.is_some()
    }

    /// Hands `call` to the worker. Refused (false) while a previous call is still running.
    pub fn request(&mut self, call: ApiCall) -> bool {
        if self.is_busy() || self.requests.send(call).is_err() {
            return false;
        }
        self.pending = Some(call);
        true
    }

    /// The outcome of the running call, once it has finished.
    pub fn poll_outcome(&mut self) -> Option<ApiOutcome> {
        match self.outcomes.try_recv() {
            Ok(outcome) => {
                self.pending = None;
                Some(outcome)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => self.pending.take().map(|call| ApiOutcome {
                call,
                result: Err("ShadowPlay API worker stopped".into()),
            }),
        }
    }
}

fn perform(api: &mut Option<ShadowPlayApi>, call: ApiCall) -> Result<(), ApiError> {
    if api.is_none() {
        *api = Some(ShadowPlayApi::connect()?);
    }
    let api = api.as_ref().expect("connected above");
    match call {
        ApiCall::Start => api.start_instant_replay(),
        ApiCall::Probe => api.instant_replay_session().map(|_| ()),
    }
}
