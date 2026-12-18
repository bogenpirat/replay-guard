//! Runs ShadowPlay API calls on a worker thread, so a slow or hung NVIDIA service
//! never freezes the tray.

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;

use crate::shadowplay::ShadowPlayApi;

/// Owns the worker thread; requests and results travel over channels.
pub struct ReplayStarter {
    requests: Sender<()>,
    results: Receiver<Result<(), String>>,
    busy: bool,
}

impl ReplayStarter {
    pub fn spawn() -> Self {
        let (requests, request_rx) = mpsc::channel::<()>();
        let (result_tx, results) = mpsc::channel();
        thread::Builder::new()
            .name("shadowplay-api".into())
            .spawn(move || {
                // Connected lazily and kept: the interface is a per-process singleton.
                let mut api: Option<ShadowPlayApi> = None;
                for () in request_rx {
                    let result = start(&mut api).map_err(|e| e.to_string());
                    if result_tx.send(result).is_err() {
                        break;
                    }
                }
            })
            .expect("spawn shadowplay-api thread");
        Self {
            requests,
            results,
            busy: false,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    /// Asks the worker to start Instant Replay. Ignored while a request is still running.
    pub fn request_start(&mut self) -> bool {
        if self.busy || self.requests.send(()).is_err() {
            return false;
        }
        self.busy = true;
        true
    }

    /// The outcome of the last request, once it has finished.
    pub fn poll_result(&mut self) -> Option<Result<(), String>> {
        match self.results.try_recv() {
            Ok(result) => {
                self.busy = false;
                Some(result)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.busy = false;
                Some(Err("ShadowPlay API worker stopped".into()))
            }
        }
    }
}

fn start(api: &mut Option<ShadowPlayApi>) -> Result<(), crate::shadowplay::ApiError> {
    if api.is_none() {
        *api = Some(ShadowPlayApi::connect()?);
    }
    api.as_ref().expect("connected above").start_instant_replay()
}
