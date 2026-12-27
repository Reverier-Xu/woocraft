use std::rc::Rc;

use gpui::{
  App, AppContext as _, Bounds, Context, Empty, Entity, IntoElement, Pixels, Point, Render, Styled,
  Window, prelude::FluentBuilder as _, px,
};

use super::{Popover, render_markdown};
use crate::{
  ActiveTheme as _, HighlightTheme,
  widgets::editor::{InputState, highlighter::DiagnosticEntry},
};

pub struct DiagnosticPopover {
  state: Entity<InputState>,
  pub(crate) diagnostic: Rc<DiagnosticEntry>,
  bounds: Bounds<Pixels>,
  open: bool,
}

impl DiagnosticPopover {
  pub fn new(
    diagnostic: &DiagnosticEntry, state: Entity<InputState>, cx: &mut App,
  ) -> Entity<Self> {
    let diagnostic = Rc::new(diagnostic.clone());

    cx.new(|_| Self {
      diagnostic,
      state,
      bounds: Bounds::default(),
      open: true,
    })
  }

  pub(crate) fn show(&mut self, cx: &mut Context<Self>) {
    self.open = true;
    cx.notify();
  }

  pub(crate) fn hide(&mut self, cx: &mut Context<Self>) {
    self.open = false;
    cx.notify();
  }

  pub(crate) fn check_to_hide(&mut self, mouse_position: Point<Pixels>, cx: &mut Context<Self>) {
    if !self.open {
      return;
    }

    let padding = px(4.);
    let bounds = Bounds {
      origin: self.bounds.origin.map(|v| v - padding),
      size: self.bounds.size.map(|v| v + padding * 2.),
    };

    if !bounds.contains(&mouse_position) {
      self.hide(cx);
    }
  }
}

impl Render for DiagnosticPopover {
  fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    if !self.open {
      return Empty.into_any_element();
    }

    let message = self.diagnostic.message.clone();

    let highlight = HighlightTheme::from_theme(cx.theme());
    let style = self.diagnostic.severity.style(&highlight.style.status, cx);

    Popover::new(
      "diagnostic-popover",
      self.state.clone(),
      self.diagnostic.range.clone(),
      move |window, cx| render_markdown("message", message.clone(), window, cx),
    )
    .when(!self.open, |this| this.invisible())
    .px(cx.theme().spacing.x2s)
    .py(cx.theme().spacing.x3s)
    .bg(style.background)
    .text_color(style.foreground)
    .border_1()
    .border_color(style.border)
    .into_any_element()
  }
}
