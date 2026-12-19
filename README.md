<div align="center">

<img src="docs/icons/on.png" width="72" alt="">

# replay-guard

**Keeps NVIDIA Instant Replay on.**

The NVIDIA App switches Instant Replay off whenever protected content is on screen,<br>
such as a banking site or DRM video, and never switches it back on. replay-guard does.

[![build](https://github.com/bogenpirat/replay-guard/actions/workflows/build.yml/badge.svg)](https://github.com/bogenpirat/replay-guard/actions/workflows/build.yml)
![Windows](https://img.shields.io/badge/Windows-11-0078D4?logo=windows11&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-2024-B7410E?logo=rust&logoColor=white)

**[Download the latest build](https://github.com/bogenpirat/replay-guard/releases/latest/download/replay-guard.exe)**

</div>

---

## How it works

```
NVIDIA turns Instant Replay off  →  you leave the page  →  replay-guard turns it back on
```

- **Watches** NVIDIA's capture log, so it knows the moment recording stops and why, and reads the Instant Replay switch NVIDIA saves in the registry, so it also knows the state after a reboot.
- **Only undoes NVIDIA's shutdown.** If you turn Instant Replay off yourself, it stays off.
- **Waits until you leave the page**: it retries when you switch windows or the tab title changes, and once a minute as a fallback.
- **Uses NVIDIA's own API**, the call the NVIDIA Overlay makes, so no keys are pressed. If the API ever fails, it falls back to your Instant Replay hotkey.

## Tray

| | |
| :-: | --- |
| <img src="docs/icons/on.png" width="24" alt="green"> | Instant Replay is on |
| <img src="docs/icons/waiting.png" width="24" alt="orange"> | Off because of protected content; will be restored |
| <img src="docs/icons/off.png" width="24" alt="grey, hollow"> | Turned off by you; left alone |
| <img src="docs/icons/paused.png" width="24" alt="grey, paused"> | Paused |
| <img src="docs/icons/unknown.png" width="24" alt="grey, small dot"> | State not known yet |
| <img src="docs/icons/on-fallback.png" width="24" alt="yellow badge"> | **Yellow badge:** NVIDIA's API is unavailable, so restores press the hotkey instead |

Right-click for **Turn on now** · **Pause** · **Start with Windows** · **Open log folder** · **Quit**.

## Install

Download [`replay-guard.exe`](https://github.com/bogenpirat/replay-guard/releases/latest/download/replay-guard.exe), run it, then tick **Start with Windows** in the tray menu.<br>
The `latest` release is rebuilt from `main` on every successful build.

Or build it yourself:

```sh
cargo build --release
```

## Is the API route working?

```sh
cargo nvidia-check
```

This checks your machine step by step: it loads NVIDIA's DLL, reaches the ShadowPlay service, starts Instant Replay and confirms NVIDIA logged it. It reports which step broke, if any. It isn't part of `cargo test`, and it leaves Instant Replay off if you had turned it off.

## Notes

- The NVIDIA API is undocumented; its layouts are written down in [`src/shadowplay.rs`](src/shadowplay.rs).
  An NVIDIA App update may break it, in which case the hotkey fallback takes over and the tray shows the yellow badge.
- To try the fallback, start the app with `REPLAY_GUARD_NVSPAPI` set to a path that doesn't exist.
- Logs are kept in `%LOCALAPPDATA%\replay-guard`.
- Not affiliated with or endorsed by NVIDIA.
