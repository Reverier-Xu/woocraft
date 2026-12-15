# Woocraft

Woocraft is a Rust component library built on top of [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui).

This repository is organized as a Cargo workspace, with the main maintained crate at `crates/woocraft`.

## Features

- Composable UI components powered by GPUI
- Built-in theme system (Light / Dark)
- Optional embedded icon and font assets
- Built-in internationalization (i18n)
- Multiple runnable examples

## Component Overview

`woocraft` re-exports gpui itself (`woocraft::gpui`, plus
`woocraft::gpui_platform`, `woocraft::gpui_macros` and
`woocraft::gpui_sum_tree`), so a downstream crate can use gpui's types without
pinning a separate copy of the fork (see [Quick Start](#quick-start)).

The crate exports the following modules/groups:

- **Core primitives** (`woocraft::base`): `Theme`, `Icon`, style extensions
  (`ActiveTheme`, `Sizable`, `StyledExt`), layout helpers (`h_flex`, `v_flex`,
  `window_border`, …), `IndexPath`, plus motion/selection/time utilities.
- **Common controls**: `Button`, `Input`, `Checkbox`, `CheckboxGroup`, `Radio`,
  `RadioGroup`, `Switch`, `Slider`, `Spinner`, `Progress`, `Tag`, `Kbd`,
  `Label`, `Link`, `IconLabel`.
- **Navigation & feedback**: `Breadcrumb`, `Pagination`, `Popover`, `Tooltip`,
  `Notification`, `Menu`, `Tree`, `SelectionTree`, `List`, `VirtualList`.
- **Layout & structure**: `Divider`, `TitleBar`, `WindowBorder`, `WidgetGroup`,
  `Resizable`, `Scroll`, `Dock`, `Tab`.
- **Data & pickers**: `Avatar`, `Badge`, `Calendar`, `DatePicker`, `Table`,
  `Chart`, `ColorPicker`.
- **Editors & content**: `CodeEditor` (the `editor` module), `Form`, `Dialog`,
  and — with the `markdown` feature — `Markdown` (CommonMark + GFM, highlighted
  code blocks, clickable links).
- **Feature-gated**: `TerminalView` (`terminal`), `Player` / `PlayerView` /
  `PlayerTransport` (`media`), `Tray` (`tray`).

> For exact exports, see `crates/woocraft/src/widgets/mod.rs` and `crates/woocraft/src/base/mod.rs`.

## Requirements

- Rust `1.100.0` or newer

## Installation

on crates.io:

```toml
[dependencies]
woocraft = "0.11"
```

To use directly from this repository:

```toml
[dependencies]
woocraft = { git = "https://github.com/Reverier-Xu/woocraft", package = "woocraft" }
```

## Quick Start

`woocraft::gpui` re-exports gpui, and `woocraft::gpui_platform` re-exports
its platform runner, so you do not need a separate gpui dependency for the
common types — and you always resolve the same fork/revision the library
itself uses.

```rust
use woocraft::gpui::App;

fn main() {
  // `gpui_platform::application()` is gpui's platform runner. With the
  // default `resources` feature enabled, built-in assets (icons/fonts) are
  // injected with `with_assets`.
  woocraft::gpui_platform::application()
    .with_assets(woocraft::Assets)
    .run(|cx: &mut App| {
      woocraft::init(cx);
      // Create and open your windows/components here.
    });
}
```

`woocraft::init(cx)` will:

- Initialize i18n
- Register global actions
- Initialize base theme/style state
- Initialize component-level features (such as input/list/menu)

## Run Examples

Run from the repository root with `cargo run -p woocraft --example <name>`.
Most examples need the `resources` feature (enabled by default); the
feature-gated ones are noted below.

```bash
# Core controls and layout
cargo run -p woocraft --example button
cargo run -p woocraft --example controls
cargo run -p woocraft --example form
cargo run -p woocraft --example dialog
cargo run -p woocraft --example menu
cargo run -p woocraft --example pagination
cargo run -p woocraft --example markdown

# Navigation and structure
cargo run -p woocraft --example dock
cargo run -p woocraft --example tree
cargo run -p woocraft --example table
cargo run -p woocraft --example resizable
cargo run -p woocraft --example motion

# Editors and pickers
cargo run -p woocraft --example editor
cargo run -p woocraft --example code_editor
cargo run -p woocraft --example color_picker

# Charts
cargo run -p woocraft --example chart_bar_candlestick
cargo run -p woocraft --example chart_line_area
cargo run -p woocraft --example chart_pie

# Theme, palette, icons and loading states
cargo run -p woocraft --example palette
cargo run -p woocraft --example icon_external
cargo run -p woocraft --example loading
cargo run -p woocraft --example slider

# Terminal (default `terminal` feature)
cargo run -p woocraft --example terminal
cargo run -p woocraft --example terminal_dock
cargo run -p woocraft --example terminal_headless

# Media (optional `media` feature + system libmpv)
cargo run -p woocraft --features media --example player -- /path/to/file.mp4
```

Example sources are located in `crates/woocraft/examples/`.

## Internationalization (i18n)

Built-in locales: the 28 entries of `woocraft::SUPPORTED_LOCALES` (East
Asian, major European and major South-East Asian languages).
`woocraft::DEFAULT_LOCALE` is `en-us`.

Component strings are translated with the `t!` macro:

```rust
let title = woocraft::t!("title_bar.untitled");
let greeting = woocraft::t!("Hello %{name}", name);
let count = woocraft::t!("app.count", count = 3, item = "files");
let localized = woocraft::t!("app.greeting", locale = "zh-hans", name = "世界");
```

`t!` accepts a bare key (`menu.file`), a fully qualified key, or an
application key registered through `load_locale` / `extend_locale`. It returns
a `gpui::SharedString`, caches resolved templates per `(locale, key)`, and
interpolates `%{name}` placeholders (unmatched placeholders are left intact).
Keys that do not resolve are returned unchanged, with interpolation applied,
so widgets that take a label can be handed either a key or literal text.

Locale handling:

- `detect_locale` reads `LC_ALL`, `LC_MESSAGES` and `LANG` in that order;
  `woocraft::init` applies it unless `set_locale` was called first.
- `normalize_locale` trims, lowercases and hyphenates tags, aliases
  language-only tags (`zh` → `zh-hans`, `pt` → `pt-br`), maps the POSIX
  `C`/`POSIX` names to `en-us`, and preserves regional variants such as
  `fr-ca` and `en-gb`.
- `set_locale` switches the active locale at runtime; `locale` reads it,
  defaulting to `en-us` before `init` or an explicit `set_locale`.
- `available_locales` lists builtin and registered custom locales, while
  `locale_display_name` returns a locale's native display name.
- `load_locale` replaces a locale's translation table and `extend_locale`
  merges into it; both accept any iterator of `(key, value)` pairs. Keys in
  woocraft's domain may be written bare (`menu.file`) or fully qualified
  (`tech.woooo.woocraft.menu.file`) — both are equivalent — and application
  entries may override builtin translations.
- `remove_locale` drops one custom locale, `clear_custom_locales` drops all of
  them, and `custom_locales` / `custom_translations` inspect what is
  registered.
- `has_translation` checks whether a key resolves for a locale, while
  `translation_generation` is a counter bumped whenever translations or the
  active locale change.

You can switch the locale at runtime and register custom translations:

```rust
use std::collections::HashMap;

woocraft::set_locale("zh-CN");
let current = woocraft::locale();

let mut custom = HashMap::<String, String>::new();
custom.insert("title_bar.untitled".into(), "Sans titre".into());
woocraft::load_locale("fr-fr", custom);

woocraft::extend_locale(
  "en-us",
  [("title_bar.untitled", "Untitled Window")],
);
```


## Feature Flags

- `resources` (enabled by default):
  - Enables `rust-embed`
  - Exposes `woocraft::Assets`
  - Automatically registers embedded fonts (inside `woocraft::init`)
- `terminal` (enabled by default): terminal widget and `woocraft-terminal`
- `markdown` (enabled by default): `Markdown` renderer on top of
  `pulldown-cmark`
- `tree-sitter-languages` (enabled by default): per-language syntax
  highlighting for the code editor (the tree-sitter grammar crates)
- `tray`: system tray support
- `media` (disabled by default): [`Player`]/[`PlayerView`] on top of libmpv —
  one player for audio and video, with audio filters/equalizer, subtitles and
  hardware decoding. Enabling it links the system `libmpv`; see
  [`docs/media.md`](docs/media.md)

Disable default features:

```toml
[dependencies]
woocraft = { version = "0.11.0", default-features = false }
```

## Repository Layout

```text
.
├─ crates/
│  ├─ woocraft/        # Main crate
│  ├─ colors/          # HCT colour core (`woocraft-colors`)
│  └─ terminal/        # PTY + emulator core (`woocraft-terminal`)
├─ docs/               # media transport and GPU notes
└─ packages/
   └─ woocraft/        # npm package metadata (version alignment)
```

## Development

```bash
cargo +nightly fmt
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## License

Copyright 2026 Reverier-Xu.

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at [http://www.apache.org/licenses/LICENSE-2.0](http://www.apache.org/licenses/LICENSE-2.0) .
Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
