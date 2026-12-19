//! Probe for the direct ShadowPlay API:
//! `api_probe <connect|session|capturing|start|stop|worker-start> [client id]`.
//! `worker-start` goes through the same worker thread the tray app uses.

use replay_guard::replay_starter::{ApiCall, ReplayStarter};
use replay_guard::shadowplay::{DEFAULT_CLIENT_ID, ShadowPlayApi};

fn main() {
    let mut args = std::env::args().skip(1);
    let action = args.next().unwrap_or_else(|| "connect".into());
    if action == "worker-start" {
        let mut starter = ReplayStarter::spawn();
        starter.request(ApiCall::Start);
        let result = loop {
            if let Some(outcome) = starter.poll_outcome() {
                break outcome.result;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        return println!("worker-start: {result:?}");
    }
    let client_id = args.next().map_or(DEFAULT_CLIENT_ID, |id| id.parse().expect("client id"));
    let api = match ShadowPlayApi::connect_as(client_id) {
        Ok(api) => api,
        Err(e) => return println!("connect as {client_id}: {e}"),
    };
    println!("connect as {client_id}: ok");
    let result = match action.as_str() {
        "start" => api.start_instant_replay(),
        "stop" => api.stop_instant_replay(),
        "session" => api.instant_replay_session().map(|h| println!("session {h:#x}")),
        "capturing" => api.is_instant_replay_capturing().map(|on| println!("capturing: {on}")),
        _ => Ok(()),
    };
    println!("{action}: {result:?}");
}
