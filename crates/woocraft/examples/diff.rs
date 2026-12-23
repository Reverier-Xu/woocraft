use gpui::{
  App, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div, px,
};
use woocraft::{
  ActiveTheme, Button, ButtonVariants as _, DiffEditor, DiffLayout, DiffOptions, DiffState,
  Disableable as _, Selectable as _, Sizable as _, Size, StyledExt as _, Theme, ThemeMode,
  TitleBar, WindowBorder, h_flex, v_flex,
};

const OLD_SOURCE: &str = r#"use std::collections::HashMap;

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

const NEW_SOURCE: &str = r#"use std::collections::HashMap;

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

struct DiffExample {
  diff: Entity<DiffState>,
  hunk: usize,
}

impl DiffExample {
  fn view(_window: &mut Window, cx: &mut App) -> Entity<Self> {
    let diff = cx.new(|cx| {
      DiffState::with_options(
        OLD_SOURCE,
        NEW_SOURCE,
        DiffOptions::default()
          .language("rust")
          .layout(DiffLayout::Unified)
          .context_lines(3),
        cx,
      )
    });
    cx.new(|_| Self { diff, hunk: 0 })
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

impl Render for DiffExample {
  fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let layout = self.diff.read(cx).layout();
    let stats = self.diff.read(cx).stats();
    let hunk_count = self.diff.read(cx).hunk_count();

    WindowBorder::new().child(
      v_flex()
        .size_full()
        .min_h_0()
        .bg(cx.theme().background)
        .text_color(cx.theme().foreground)
        .child(
          TitleBar::new()
            .title("Woocraft Diff Example")
            .zoom_button(true)
            .theme_button(true),
        )
        .child(
          h_flex()
            .h(px(40.))
            .px_4()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().title_bar)
            .child(div().font_semibold().child("src/main.rs"))
            .child(
              div()
                .text_color(cx.theme().muted_foreground)
                .child("Rust · compare working tree"),
            )
            .child(
              h_flex()
                .gap_1()
                .text_color(cx.theme().success)
                .child(format!("+{}", stats.added)),
            )
            .child(
              h_flex()
                .gap_1()
                .text_color(cx.theme().danger)
                .child(format!("-{}", stats.removed)),
            )
            .child(div().flex_1())
            .child(
              Button::new("layout-unified")
                .label("Unified")
                .small()
                .flat()
                .selected(layout == DiffLayout::Unified)
                .on_click(cx.listener(|this, _, _, cx| {
                  this.switch_layout(DiffLayout::Unified, cx);
                })),
            )
            .child(
              Button::new("layout-split")
                .label("Split")
                .small()
                .flat()
                .selected(layout == DiffLayout::Split)
                .on_click(cx.listener(|this, _, _, cx| {
                  this.switch_layout(DiffLayout::Split, cx);
                })),
            )
            .child(
              Button::new("prev-hunk")
                .label("Prev hunk")
                .small()
                .flat()
                .disabled(hunk_count == 0)
                .on_click(cx.listener(|this, _, _, cx| this.step_hunk(-1, cx))),
            )
            .child(
              Button::new("next-hunk")
                .label("Next hunk")
                .small()
                .flat()
                .disabled(hunk_count == 0)
                .on_click(cx.listener(|this, _, _, cx| this.step_hunk(1, cx))),
            )
            .child(
              Button::new("theme")
                .label("Theme")
                .small()
                .flat()
                .on_click(|_, _, cx| {
                  let next = if cx.theme().is_dark() {
                    ThemeMode::Light
                  } else {
                    ThemeMode::Dark
                  };
                  Theme::set_mode(next, cx);
                }),
            ),
        )
        .child(
          div().flex_1().min_h_0().p_4().child(
            DiffEditor::new(&self.diff)
              .h_full()
              .w_full()
              .with_size(Size::Medium),
          ),
        ),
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
          .open_window(TitleBar::window_options(), DiffExample::view)
          .await
          .expect("open diff example window failed");
        window
          .update(cx, |_, window, _| {
            window.activate_window();
            window.set_window_title("Woocraft Diff Example");
          })
          .expect("update diff example window failed");
      })
      .detach();
    });
}
