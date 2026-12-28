# woocraft-terminal

Cross-platform PTY terminal session core for the [Woocraft](https://github.com/Reverier-Xu/woocraft) design system, headless-friendly.

`woocraft-terminal` provides everything needed to run and control a terminal outside of a GUI:

- Cross-platform PTY sessions (openpty on Linux/macOS, ConPTY on Windows)
- Terminal emulation based on `alacritty_terminal`
- A headless external-control API (spawn a program, feed input, wait for output, capture the screen)
- Runtime-agnostic event delivery through `async-channel`; no tokio/smol dependency

The GPUI view components built on top of this crate live in the [`woocraft`](https://crates.io/crates/woocraft) crate (e.g. `woocraft::TerminalView`, re-exported from the crate root).

## Requirements

- Rust `1.100.0` or newer
- Linux, macOS, or Windows

## Installation

```toml
[dependencies]
woocraft-terminal = "0.11"
```

## Quick Start

Typical external-control usage, no GUI required:

```rust
use std::time::Duration;

use woocraft_terminal::control::{spawn_with_events, wait_for_text_blocking};
use woocraft_terminal::{Rgb, SpawnOptions, TerminalBounds, TerminalEvent};

let (session, events) = spawn_with_events(
  SpawnOptions::shell(("sh".into(), vec![])),
  TerminalBounds::new(20.0, 8.0, 80, 24),
)?;
let text = std::thread::scope(|scope| {
  // Example host policy: never share clipboard contents and report gray.
  scope.spawn(|| {
    while let Ok(event) = events.recv_blocking() {
      match event {
        TerminalEvent::ClipboardLoad(format) => session.write_pty(format("")),
        TerminalEvent::ColorRequest { formatter, .. } => {
          session.write_pty(formatter(Rgb { r: 128, g: 128, b: 128 }));
        }
        TerminalEvent::Exit => break,
        _ => {}
      }
    }
  });
  session.input_str("echo hello-woocraft\r");
  let result = wait_for_text_blocking(&events, &session, "hello-woocraft", Duration::from_secs(5));
  session.kill(); // End the pump even on timeout, before joining it.
  result
})?;
assert!(text.contains("hello-woocraft"));
```

Events are delivered through an `async_channel` receiver, so they can be awaited from any executor (for example the one built into GPUI) or consumed synchronously via `recv_blocking`.

Use **one event consumer per session**. `session.events()` and all receiver clones share one queue; they do not subscribe to independent broadcasts. A `TerminalView` already consumes that queue. Neither `wait_for_text_blocking` nor `wait_for_exit_blocking` takes events, so a headless host can run its own event pump while waiting. Without a pump, a child waiting for a protocol reply can stall until the wait times out.

Drain events while the session runs. Delivery is asynchronous even for `feed_display`: a snapshot can already reflect a change before the corresponding event arrives. Wakeups, bells, cursor blink changes and titles may coalesce. Clipboard and color requests are ordered and use a bounded backlog. If that backlog fills, the session requests PTY shutdown instead of blocking the emulator or growing memory indefinitely. `session.event_delivery_failed()` distinguishes this case from a normal exit. Drain already accepted events through `ChildExit` and `Exit` before discarding the receiver.

## Run Examples

Run from the repository root:

```bash
cargo run -p woocraft --example terminal
cargo run -p woocraft --example terminal_headless
```

Example sources are located in `crates/woocraft/examples/`.

## Development

```bash
cargo +nightly fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
```

## License

Copyright 2026 Reverier-Xu.

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at [http://www.apache.org/licenses/LICENSE-2.0](http://www.apache.org/licenses/LICENSE-2.0) .
Unless required by applicable law or agreed to in writing, software distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
