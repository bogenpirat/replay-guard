<div align="center">

# replay-guard

**Keeps NVIDIA Instant Replay on.**

The NVIDIA App switches Instant Replay off whenever protected content is on screen,<br>
such as a banking site or DRM video, and never switches it back on. replay-guard does.

![Windows](https://img.shields.io/badge/Windows-11-0078D4?logo=windows11&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-2024-B7410E?logo=rust&logoColor=white)
![Tray app](https://img.shields.io/badge/runs_in-the_tray-555)

</div>

---

## How it works

```
NVIDIA turns Instant Replay off  →  you leave the page  →  replay-guard turns it back on
```

- **Watches** NVIDIA's capture log, so it knows the moment recording stops and why.
- **Only undoes NVIDIA's shutdown.** If you turn Instant Replay off yourself, it stays off.
- **Waits until you leave the page**: it retries when you switch windows or the tab title changes, and once a minute as a fallback.
- **Uses NVIDIA's own API**, the call the NVIDIA Overlay makes, so no keys are pressed. If the API ever fails, it falls back to your Instant Replay hotkey.

## Tray

|    |                                                    |
| -- | -------------------------------------------------- |
| 🟢 | Instant Replay is on                               |
| 🟠 | Off because of protected content; will be restored |
| 🔴 | Turned off by you; left alone                      |
| ⚪ | Paused, or state not known yet                     |

Right-click for **Turn on now** · **Pause** · **Start with Windows** · **Open log folder** · **Quit**.

## Install

```sh
cargo build --release
```

Run `target\release\replay-guard.exe`, then tick **Start with Windows** in the tray menu.

## Notes

- The NVIDIA API is undocumented; its layouts are written down in [`src/shadowplay.rs`](src/shadowplay.rs).
  An NVIDIA App update may break it, in which case the hotkey fallback takes over.
  `cargo run --example api_probe -- start` tests the API on its own.
- Logs are kept in `%LOCALAPPDATA%\replay-guard`.
- Not affiliated with or endorsed by NVIDIA.
