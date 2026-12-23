use std::{
  sync::{Arc, Mutex},
  time::Duration,
};

use gpui::{
  App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement, Render,
  SharedString, Styled, Window, div, px,
};
use woocraft::{
  ActiveTheme, Button, ButtonVariants as _, CodeEditor, DiffEditor, DiffLayout, DiffOptions,
  DiffState, DockArea, EditorActionSink, EditorBackend, EditorBackendCapabilities,
  EditorContextMenuProvider, EditorHighlighterProvider, EditorSnapshot, EditorState, IconName,
  Panel, PanelEvent, Placement, Rope, RopeEditorSnapshot, RopeExt, Selectable as _, Sizable, Theme,
  ThemeMode, TitleBar, WindowBorder, h_flex, v_flex,
};

const RUST_SAMPLE: &str = r#"use std::collections::HashMap;

fn collect_scores(names: &[&str]) -> HashMap<String, usize> {
  let mut scores = HashMap::new();
  for (ix, name) in names.iter().enumerate() {
    scores.insert((*name).to_string(), ix * 10 + 42);
  }
  scores
}

fn main() {
  let users = ["alice", "bob", "charlie"];
  let scores = collect_scores(&users);

  for (name, score) in scores {
    println!("{name}: {score}");
  }
}
"#;

const TYPESCRIPT_SAMPLE: &str = r#"type User = {
  id: string;
  name: string;
  admin?: boolean;
};

export function makeGreeting(user: User): string {
  const role = user.admin ? "admin" : "member";
  return `[${role}] hello, ${user.name}`;
}

const users: User[] = [
  { id: "1", name: "Lin" },
  { id: "2", name: "River", admin: true },
];

console.log(users.map(makeGreeting).join("\n"));
"#;

const PYTHON_SAMPLE: &str = r#"from dataclasses import dataclass
from typing import Iterable

@dataclass
class Item:
    name: str
    price: float

def total(items: Iterable[Item]) -> float:
    return sum(item.price for item in items)

basket = [Item("apple", 2.5), Item("orange", 3.2)]
print(f"total={total(basket):.2f}")
"#;

const TOML_SAMPLE: &str = r#"[package]
name = "woocraft-example"
version = "0.1.0"
edition = "2024"

[dependencies]
anyhow = "1.0"
serde = { version = "1.0", features = ["derive"] }

[profile.release]
lto = "thin"
opt-level = 3
"#;

const JSON_SAMPLE: &str = r#"{
  "name": "editor-demo",
  "active": true,
  "tags": ["dock", "editor", "highlight"],
  "threshold": 0.875,
  "nested": {
    "count": 3,
    "nullable": null
  }
}
"#;

const MARKDOWN_SAMPLE: &str = r#"# Woocraft Editor

This panel uses `markdown` highlighting with code fences:

```rust
pub fn clamp(v: i32, min: i32, max: i32) -> i32 {
  v.max(min).min(max)
}
```

```toml
[workspace]
members = ["crates/*"]
```
"#;

const YAML_SAMPLE: &str = r#"version: "3.9"
services:
  web:
    image: nginx:alpine
    ports:
      - "8080:80"
    environment:
      APP_ENV: development
      LOG_LEVEL: debug
"#;

const BASH_SAMPLE: &str = r#"#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
echo "root=${ROOT_DIR}"

for file in src/*.rs; do
  echo "checking ${file}"
done
"#;

const DIFF_OLD_SAMPLE: &str = r#"use std::collections::HashMap;

/// Collect the score of every user, keeping the best result per name.
fn collect_scores(names: &[&str]) -> HashMap<String, usize> {
  let mut scores = HashMap::new();
  for (ix, name) in names.iter().enumerate() {
    scores.insert((*name).to_string(), ix * 10 + 42);
  }
  scores
}

fn format_score(name: &str, score: usize) -> String {
  format!("{name}: {score}")
}

fn main() {
  let users = ["alice", "bob", "charlie"];
  let scores = collect_scores(&users);

  for (name, score) in scores {
    println!("{}", format_score(&name, score));
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn scores_are_distinct() {
    let users = ["alice", "bob"];
    let scores = collect_scores(&users);
    assert_ne!(scores["alice"], scores["bob"]);
  }
}
"#;

const DIFF_NEW_SAMPLE: &str = r#"use std::collections::HashMap;

/// Collect the score of every user, keeping the best result per name.
fn collect_scores(names: &[&str]) -> HashMap<String, usize> {
  let mut scores = HashMap::new();
  for (ix, name) in names.iter().enumerate() {
    let score = scores.entry((*name).to_string()).or_insert(0);
    *score = (*score).max(ix * 10 + 42);
  }
  scores
}

fn format_score(name: &str, score: usize) -> String {
  let badge = if score >= 100 { "gold" } else { "silver" };
  format!("{name}: {score} ({badge})")
}

fn total(scores: &HashMap<String, usize>) -> usize {
  scores.values().sum()
}

fn main() {
  let users = ["alice", "bob", "charlie"];
  let scores = collect_scores(&users);

  for (name, score) in &scores {
    println!("{}", format_score(name, *score));
  }

  println!("total = {}", total(&scores));
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn scores_are_distinct() {
    let users = ["alice", "bob"];
    let scores = collect_scores(&users);
    assert_ne!(scores["alice"], scores["bob"]);
    assert_eq!(total(&scores), scores.values().sum::<usize>());
  }
}
"#;

// ---------------------------------------------------------------------------
// Live log panel – a read-only editor streaming log batches through a custom
// backend, with follow-tail scrolling.
// ---------------------------------------------------------------------------

/// A read-only editor backend whose content lives in shared state, so a
/// producer outside the editor can append batches between frames.
#[derive(Clone)]
struct LiveLogBackend {
  state: Arc<Mutex<LiveLogState>>,
}

struct LiveLogState {
  text: Rope,
  revision: u64,
  seq: u64,
}

impl LiveLogBackend {
  fn new() -> Self {
    Self {
      state: Arc::new(Mutex::new(LiveLogState {
        text: Rope::from("woocraft log viewer ready\n"),
        revision: 1,
        seq: 0,
      })),
    }
  }

  /// Append a batch of realistic-looking log lines.
  fn push(&self, lines: usize) {
    const LEVELS: [&str; 5] = ["INFO", "WARN", "DEBUG", "ERROR", "TRACE"];
    let mut state = self.state.lock().unwrap();
    let mut batch = String::new();
    for _ in 0..lines {
      state.seq += 1;
      let level = LEVELS[(state.seq % LEVELS.len() as u64) as usize];
      let line = format!(
        "2026-02-08 12:34:{:02}.{:03} [{level:>5}] worker-{:02} — processed request #{:06} successfully in {} ms\n",
        (state.seq % 60) as u8,
        (state.seq % 1000) as u16,
        (state.seq % 8) + 1,
        state.seq * 37,
        3 + (state.seq % 40),
      );
      batch.push_str(&line);
      if state.seq.is_multiple_of(17) {
        batch.push_str(&format!(
          "2026-02-08 12:34:{:02}.{:03} [{level:>5}] worker-{:02} — detail: payload {{\"id\": {:06}, \"path\": \"/api/v1/items?query=aVeryLongFilterStringToForceHorizontalScrolling\", \"ok\": true}}\n",
          (state.seq % 60) as u8,
          (state.seq % 1000) as u16,
          (state.seq % 8) + 1,
          state.seq * 37,
        ));
      }
    }
    let mut text = std::mem::take(&mut state.text);
    text.replace(text.len()..text.len(), &batch);
    state.text = text;
    state.revision += 1;
  }

  fn line_count(&self) -> usize {
    self.state.lock().unwrap().text.lines_len()
  }
}

impl EditorActionSink for LiveLogBackend {}
impl EditorContextMenuProvider for LiveLogBackend {}
impl EditorHighlighterProvider for LiveLogBackend {}

impl EditorBackend for LiveLogBackend {
  fn revision(&self) -> u64 {
    self.state.lock().unwrap().revision
  }

  fn capabilities(&self) -> EditorBackendCapabilities {
    EditorBackendCapabilities::read_only()
  }

  fn snapshot(&self) -> Arc<dyn EditorSnapshot> {
    let state = self.state.lock().unwrap();
    Arc::new(RopeEditorSnapshot::new(state.revision, state.text.clone()))
  }
}

struct LiveLogPanel {
  backend: LiveLogBackend,
  editor_state: Entity<EditorState>,
  streaming: bool,
  focus_handle: FocusHandle,
}

impl LiveLogPanel {
  fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
    let backend = LiveLogBackend::new();
    backend.push(40);

    let editor_state = cx.new(|cx| {
      EditorState::new(cx)
        .code_editor("text")
        .read_only(true)
        .follow_output(true)
        .line_number(false)
        .backend(backend.clone())
    });

    // Stream a small batch every few hundred milliseconds. The editor picks
    // the changes up on its next render (revision bump), re-wraps only the
    // appended lines and keeps the viewport pinned to the tail while the
    // user has not scrolled away.
    let stream = backend.clone();
    cx.spawn_in(window, async move |this, cx| {
      loop {
        cx.background_executor()
          .timer(Duration::from_millis(350))
          .await;
        if this
          .update(cx, |panel, cx| {
            if panel.streaming {
              stream.push(2 + (panel.backend.line_count() % 5));
              cx.notify();
            }
          })
          .is_err()
        {
          // Panel dropped (dock closed) — stop streaming.
          break;
        }
      }
    })
    .detach();

    Self {
      backend,
      editor_state,
      streaming: true,
      focus_handle: cx.focus_handle(),
    }
  }
}

impl Panel for LiveLogPanel {
  fn panel_name(&self) -> &'static str {
    "LiveLogPanel"
  }

  fn tab_name(&self, _cx: &App) -> Option<SharedString> {
    Some("Live Log".into())
  }

  fn title(&self, _cx: &App) -> SharedString {
    "Live Log".into()
  }

  fn icon(&self, _cx: &App) -> IconName {
    IconName::DocumentText
  }

  fn inner_padding(&self, _cx: &App) -> bool {
    false
  }
}

impl gpui::EventEmitter<PanelEvent> for LiveLogPanel {}

impl Focusable for LiveLogPanel {
  fn focus_handle(&self, _cx: &App) -> FocusHandle {
    self.focus_handle.clone()
  }
}

impl Render for LiveLogPanel {
  fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let editor = self.editor_state.clone();
    let streaming = self.streaming;
    let line_count = self.backend.line_count();

    v_flex()
      .size_full()
      .min_h_0()
      .bg(cx.theme().background)
      .child(
        h_flex()
          .h(px(32.))
          .px_3()
          .gap_2()
          .items_center()
          .justify_between()
          .border_b_1()
          .border_color(cx.theme().border)
          .text_xs()
          .text_color(cx.theme().muted_foreground)
          .child(format!("Streaming log · {line_count} lines · read-only"))
          .child(
            h_flex()
              .gap_2()
              .child(
                Button::new("log-stream")
                  .label(if streaming { "Pause" } else { "Resume" })
                  .small()
                  .flat()
                  .on_click(cx.listener(|this, _, _, cx| {
                    this.streaming = !this.streaming;
                    cx.notify();
                  })),
              )
              .child(
                Button::new("log-tail")
                  .label("Jump to tail")
                  .small()
                  .flat()
                  .on_click(move |_, window, cx| {
                    editor.update(cx, |state, cx| {
                      state.scroll_to_bottom(window, cx);
                    });
                  }),
              ),
          ),
      )
      .child(
        div().flex_1().min_h_0().child(
          CodeEditor::new(&self.editor_state)
            .h_full()
            .w_full()
            .appearance(false)
            .bordered(false)
            .focus_bordered(false),
        ),
      )
  }
}

struct DiffPanel {
  diff: Entity<DiffState>,
  hunk: usize,
  focus_handle: FocusHandle,
}

impl DiffPanel {
  fn new(cx: &mut Context<Self>) -> Self {
    let diff = cx.new(|cx| {
      DiffState::with_options(
        DIFF_OLD_SAMPLE,
        DIFF_NEW_SAMPLE,
        DiffOptions::default()
          .language("rust")
          .layout(DiffLayout::Unified)
          .context_lines(3),
        cx,
      )
    });
    Self {
      diff,
      hunk: 0,
      focus_handle: cx.focus_handle(),
    }
  }

  fn switch_layout(&mut self, layout: DiffLayout, cx: &mut Context<Self>) {
    self
      .diff
      .update(cx, |state, cx| state.set_layout(layout, cx));
    cx.notify();
  }

  fn step_hunk(&mut self, delta: isize, cx: &mut Context<Self>) {
    let count = self.diff.read(cx).hunk_count();
    if count == 0 {
      return;
    }
    let current = self.hunk.min(count - 1) as isize;
    self.hunk = (current + delta).rem_euclid(count as isize) as usize;
    let index = self.hunk;
    self
      .diff
      .update(cx, |state, cx| state.scroll_to_hunk(index, cx));
    cx.notify();
  }
}

impl Panel for DiffPanel {
  fn panel_name(&self) -> &'static str {
    "DiffPanel"
  }

  fn tab_name(&self, _cx: &App) -> Option<SharedString> {
    Some("diff.rs".into())
  }

  fn title(&self, _cx: &App) -> SharedString {
    "Diff".into()
  }

  fn icon(&self, _cx: &App) -> IconName {
    IconName::Code
  }

  fn inner_padding(&self, _cx: &App) -> bool {
    false
  }
}

impl gpui::EventEmitter<PanelEvent> for DiffPanel {}

impl Focusable for DiffPanel {
  fn focus_handle(&self, _cx: &App) -> FocusHandle {
    self.focus_handle.clone()
  }
}

impl Render for DiffPanel {
  fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let layout = self.diff.read(cx).layout();
    let stats = self.diff.read(cx).stats();

    v_flex()
      .size_full()
      .min_h_0()
      .bg(cx.theme().background)
      .child(
        h_flex()
          .h(px(32.))
          .px_3()
          .gap_2()
          .border_b_1()
          .border_color(cx.theme().border)
          .text_xs()
          .text_color(cx.theme().muted_foreground)
          .child("diff.rs")
          .child(
            div()
              .text_color(cx.theme().success)
              .child(format!("+{}", stats.added)),
          )
          .child(
            div()
              .text_color(cx.theme().danger)
              .child(format!("-{}", stats.removed)),
          )
          .child(div().flex_1())
          .child(
            Button::new("diff-unified")
              .label("Unified")
              .small()
              .flat()
              .selected(layout == DiffLayout::Unified)
              .on_click(cx.listener(|this, _, _, cx| {
                this.switch_layout(DiffLayout::Unified, cx);
              })),
          )
          .child(
            Button::new("diff-split")
              .label("Split")
              .small()
              .flat()
              .selected(layout == DiffLayout::Split)
              .on_click(cx.listener(|this, _, _, cx| {
                this.switch_layout(DiffLayout::Split, cx);
              })),
          )
          .child(
            Button::new("diff-prev-hunk")
              .label("Prev")
              .small()
              .flat()
              .on_click(cx.listener(|this, _, _, cx| this.step_hunk(-1, cx))),
          )
          .child(
            Button::new("diff-next-hunk")
              .label("Next")
              .small()
              .flat()
              .on_click(cx.listener(|this, _, _, cx| this.step_hunk(1, cx))),
          ),
      )
      .child(
        div().flex_1().min_h_0().child(
          DiffEditor::new(&self.diff)
            .h_full()
            .w_full()
            .appearance(false)
            .bordered(false)
            .focus_bordered(false),
        ),
      )
  }
}

struct EditorPanel {
  title: SharedString,
  language: SharedString,
  editor_state: Entity<EditorState>,
  focus_handle: FocusHandle,
}

impl EditorPanel {
  fn new(
    title: impl Into<SharedString>, language: impl Into<SharedString>,
    editor_state: Entity<EditorState>, cx: &mut Context<Self>,
  ) -> Self {
    Self {
      title: title.into(),
      language: language.into(),
      editor_state,
      focus_handle: cx.focus_handle(),
    }
  }
}

impl Panel for EditorPanel {
  fn panel_name(&self) -> &'static str {
    "EditorPanel"
  }

  fn tab_name(&self, _cx: &App) -> Option<SharedString> {
    Some(self.title.clone())
  }

  fn title(&self, _cx: &App) -> SharedString {
    self.title.clone()
  }

  fn icon(&self, _cx: &App) -> IconName {
    IconName::Grid
  }

  fn inner_padding(&self, _cx: &App) -> bool {
    false
  }
}

impl gpui::EventEmitter<PanelEvent> for EditorPanel {}

impl Focusable for EditorPanel {
  fn focus_handle(&self, _cx: &App) -> FocusHandle {
    self.focus_handle.clone()
  }
}

impl Render for EditorPanel {
  fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    v_flex()
      .size_full()
      .min_h_0()
      .bg(cx.theme().background)
      .child(
        h_flex()
          .h(px(32.))
          .px_3()
          .items_center()
          .justify_between()
          .border_b_1()
          .border_color(cx.theme().border)
          .text_xs()
          .text_color(cx.theme().muted_foreground)
          .child(format!("Language: {}", self.language))
          .child("Ctrl/Cmd+F Search"),
      )
      .child(
        div().flex_1().min_h_0().child(
          CodeEditor::new(&self.editor_state)
            .h_full()
            .w_full()
            .appearance(false)
            .bordered(false)
            .focus_bordered(false),
        ),
      )
  }
}

struct EditorDockExample {
  dock_area: Entity<DockArea>,
}

impl EditorDockExample {
  fn editor_panel(
    title: impl Into<SharedString>, language: impl Into<SharedString>, source: &'static str,
    show_whitespaces: bool, cx: &mut App,
  ) -> Entity<EditorPanel> {
    let title: SharedString = title.into();
    let language: SharedString = language.into();
    let language_for_editor = language.clone();

    let editor_state = cx.new(move |cx| {
      EditorState::new(cx)
        .code_editor(language_for_editor.clone())
        .line_number(true)
        .show_whitespaces(show_whitespaces)
        .default_value(source)
    });

    cx.new(move |cx| EditorPanel::new(title.clone(), language.clone(), editor_state.clone(), cx))
  }

  fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
    let dock_area = cx.new(|cx| DockArea::new("editor-dock-example", Some(1), window, cx));

    let rust = Self::editor_panel("main.rs", "rust", RUST_SAMPLE, true, cx);
    let ts = Self::editor_panel("greet.ts", "typescript", TYPESCRIPT_SAMPLE, true, cx);
    let python = Self::editor_panel("billing.py", "python", PYTHON_SAMPLE, true, cx);
    let toml = Self::editor_panel("Cargo.toml", "toml", TOML_SAMPLE, true, cx);
    let json = Self::editor_panel("settings.json", "json", JSON_SAMPLE, true, cx);
    let markdown = Self::editor_panel("README.md", "markdown", MARKDOWN_SAMPLE, false, cx);
    let yaml = Self::editor_panel("docker-compose.yml", "yaml", YAML_SAMPLE, true, cx);
    let bash = Self::editor_panel("bootstrap.sh", "bash", BASH_SAMPLE, true, cx);
    let live_log = cx.new(|cx| LiveLogPanel::new(window, cx));
    let diff = cx.new(DiffPanel::new);

    dock_area.update(cx, |dock, cx| {
      // Add panels to center area
      dock.add_to_center(Arc::new(rust.clone()), window, cx);
      dock.add_to_center(Arc::new(ts.clone()), window, cx);
      dock.add_to_center(Arc::new(markdown.clone()), window, cx);
      dock.add_to_center(Arc::new(diff.clone()), window, cx);

      // Add panels to side docks
      dock.add_panel(Arc::new(python.clone()), Placement::Left, window, cx);
      dock.add_panel(Arc::new(toml.clone()), Placement::Left, window, cx);
      dock.add_panel(Arc::new(live_log.clone()), Placement::Bottom, window, cx);
      dock.add_panel(Arc::new(json.clone()), Placement::Bottom, window, cx);
      dock.add_panel(Arc::new(bash.clone()), Placement::Bottom, window, cx);
      dock.add_panel(Arc::new(yaml.clone()), Placement::Right, window, cx);

      // Configure dock sizes
      dock.set_dock_size(Placement::Left, px(320.), window, cx);
      dock.set_dock_size(Placement::Bottom, px(250.), window, cx);
      dock.set_dock_size(Placement::Right, px(340.), window, cx);
    });

    cx.new(|_| Self { dock_area })
  }
}

impl Render for EditorDockExample {
  fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let view = cx.entity().clone();

    WindowBorder::new().child(
      v_flex()
        .size_full()
        .min_h_0()
        .child(
          TitleBar::new()
            .title("Woocraft Editor Example")
            .zoom_button(true),
        )
        .child(
          h_flex()
            .h(px(48.))
            .px_4()
            .gap_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().title_bar)
            .child(
              Button::new("dock-theme")
                .label("Toggle Theme")
                .on_click(|_, _, cx| {
                  let next = if cx.theme().is_dark() {
                    ThemeMode::Light
                  } else {
                    ThemeMode::Dark
                  };
                  Theme::set_mode(next, cx);
                }),
            )
            .child(Button::new("toggle-left").label("Left").flat().on_click({
              let view = view.clone();
              move |_, window, cx| {
                view.update(cx, |this, cx| {
                  this.dock_area.update(cx, |dock, cx| {
                    dock.toggle_dock(Placement::Left, window, cx);
                  });
                });
              }
            }))
            .child(
              Button::new("toggle-bottom")
                .label("Bottom")
                .flat()
                .on_click({
                  let view = view.clone();
                  move |_, window, cx| {
                    view.update(cx, |this, cx| {
                      this.dock_area.update(cx, |dock, cx| {
                        dock.toggle_dock(Placement::Bottom, window, cx);
                      });
                    });
                  }
                }),
            )
            .child(Button::new("toggle-right").label("Right").flat().on_click(
              move |_, window, cx| {
                view.update(cx, |this, cx| {
                  this.dock_area.update(cx, |dock, cx| {
                    dock.toggle_dock(Placement::Right, window, cx);
                  });
                });
              },
            )),
        )
        .child(self.dock_area.clone()),
    )
  }
}

fn main() {
  gpui_platform::application()
    .with_assets(woocraft::Assets)
    .run(|cx: &mut App| {
      woocraft::init(cx).expect("failed to initialize woocraft");
      cx.activate(true);

      cx.spawn(async move |cx| {
        let window = cx
          .open_window(TitleBar::window_options(), EditorDockExample::view)
          .await
          .expect("open editor example window failed");

        window
          .update(cx, |_, window, _| {
            window.activate_window();
            window.set_window_title("Woocraft Editor Dock Example");
          })
          .expect("update editor example window failed");
      })
      .detach();
    });
}
