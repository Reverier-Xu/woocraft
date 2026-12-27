//! Date picker component with popup calendar and optional presets.
//!
//! DatePicker wraps the Calendar component in a Popover, providing a text input
//! that displays the Calendar on click or keyboard activation. Supports single
//! date or date range selection with optional preset buttons (e.g., "Today",
//! "Last 7 Days"). Formats selected dates for display, validates against
//! disabled date rules, and emits change events.
//!
//! # Modes
//! - **Single Date**: Pick one specific date (default)
//! - **Date Range**: Pick start and end dates for a range (via `.range()`)
//!
//! # Features
//! - **Popup Calendar**: Click input to open calendar picker
//! - **Keyboard Support**: Enter/Escape to confirm/cancel, arrow keys in
//!   calendar
//! - **Date Presets**: Quick-select buttons for common ranges ("Today", "Last
//!   30 Days", etc.)
//! - **Disabled Dates**: Block specific dates via custom matcher (e.g.,
//!   weekends)
//! - **Format Control**: Customize date display format
//! - **Clear Button**: Delete button to unset the date
//!
//! # Example
//! ```no_run
//! use gpui::{AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Window, div};
//! use woocraft::{DatePicker, DatePickerState, gpui::TestAppContext};
//!
//! struct Demo {
//!   date_picker: Entity<DatePickerState>,
//!   date_range_picker: Entity<DatePickerState>,
//! }
//!
//! impl Render for Demo {
//!   fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
//!     div().child(DatePicker::new(&self.date_picker))
//!   }
//! }
//!
//! let mut app = TestAppContext::single();
//! let _window = app.add_window(|window, cx| {
//!   let date_picker = cx.new(|cx| DatePickerState::new(window, cx));
//!   let date_range_picker = cx.new(|cx| DatePickerState::range(window, cx));
//!   Demo {
//!     date_picker,
//!     date_range_picker,
//!   }
//! });
//! ```

use std::{cell::RefCell, rc::Rc};

use gpui::{
  Anchor, AnyElement, App, AppContext, ClickEvent, Context, ElementId, Empty, Entity, EventEmitter,
  FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyBinding, MouseButton,
  ParentElement as _, Render, RenderOnce, SharedString, StyleRefinement, Styled, Subscription,
  Window, actions, div, prelude::FluentBuilder as _, rems,
};
use jiff::civil::Date as CivilDate;

use crate::{
  ActiveTheme, Button, ButtonVariants as _, Calendar, CalendarEvent, CalendarState, Date,
  Disableable, Icon, IconName, LocaleCache, Matcher, Popover, Sizable, Size, StyledExt as _,
  actions::{Cancel, Confirm},
  h_flex, t, v_flex,
};

const CONTEXT: &str = crate::contexts::DATE_PICKER_CONTEXT;

actions!(
  date_picker,
  [
    /// Clear the picked date.
    Delete,
  ]
);

static PLACEHOLDER: LocaleCache<SharedString> = LocaleCache::new();

/// Translated default placeholder for the active locale, cached per locale so
/// the per-frame render path avoids translation lookups and allocations.
fn placeholder_text() -> SharedString {
  PLACEHOLDER.get(|| t!("date_picker.placeholder"))
}

pub(crate) fn init(cx: &mut App) {
  cx.bind_keys([
    KeyBinding::new("enter", Confirm { secondary: false }, Some(CONTEXT)),
    KeyBinding::new("escape", Cancel, Some(CONTEXT)),
    KeyBinding::new("delete", Delete, Some(CONTEXT)),
    KeyBinding::new("backspace", Delete, Some(CONTEXT)),
  ]);
}

/// Events emitted by the DatePicker.
///
/// Currently emits `Change` event when the user selects a date or date range.
#[derive(Clone)]
pub enum DatePickerEvent {
  /// Emitted when user selects a date or closes the calendar with a selection.
  Change(Date),
}

/// Preset value for date range selection.
///
/// Represents either a single date or a date range that can be applied via a
/// quick-select button.
#[derive(Clone)]
pub enum DateRangePresetValue {
  /// Single date preset.
  Single(CivilDate),
  /// Date range preset (start, end).
  Range(CivilDate, CivilDate),
}

/// Quick-select preset button for date picker.
///
/// Provides a label and corresponding date(s) that users can click to quickly
/// populate the date picker without manually selecting from the calendar.
/// Useful for common ranges like "Today", "Last 7 Days", "This Month", etc.
#[derive(Clone)]
pub struct DateRangePreset {
  label: SharedString,
  value: DateRangePresetValue,
}

impl DateRangePreset {
  /// Create a preset with a single date.
  ///
  /// # Arguments
  /// * `label` - Display text for the preset button
  /// * `date` - The date to apply
  pub fn single(label: impl Into<SharedString>, date: CivilDate) -> Self {
    Self {
      label: label.into(),
      value: DateRangePresetValue::Single(date),
    }
  }

  /// Create a preset with a date range.
  ///
  /// # Arguments
  /// * `label` - Display text for the preset button
  /// * `start` - Start date of the range
  /// * `end` - End date of the range
  pub fn range(label: impl Into<SharedString>, start: CivilDate, end: CivilDate) -> Self {
    Self {
      label: label.into(),
      value: DateRangePresetValue::Range(start, end),
    }
  }
}

/// Internal state management for the date picker component.
///
/// Manages the open/closed state of the popup calendar, the selected date(s),
/// date format, disabled date rules, and subscriptions to calendar selection
/// events. Use `DatePickerState::new()` for single-date mode or `.range()` for
/// date range mode.
pub struct DatePickerState {
  focus_handle: FocusHandle,
  date: Date,
  open: bool,
  calendar: Entity<CalendarState>,
  date_format: SharedString,
  number_of_months: usize,
  // The builder has no GPUI context; share the rule with the calendar from
  // construction so even assignments before first render see the same rule.
  disabled_matcher: Rc<RefCell<Option<Matcher>>>,
  _subscriptions: Vec<Subscription>,
}

impl Focusable for DatePickerState {
  fn focus_handle(&self, _: &App) -> FocusHandle {
    self.focus_handle.clone()
  }
}

impl EventEmitter<DatePickerEvent> for DatePickerState {}

impl DatePickerState {
  /// Create a date picker for selecting a single date.
  ///
  /// Starts with no date selected. User can click the input or press Enter to
  /// open the calendar.
  pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
    Self::new_with_range(false, window, cx)
  }

  /// Create a date picker for selecting a date range.
  ///
  /// Starts with no range selected. User can click the input or press Enter to
  /// open the calendar. Calendar will display 2 months to make range
  /// selection easier.
  pub fn range(window: &mut Window, cx: &mut Context<Self>) -> Self {
    Self::new_with_range(true, window, cx)
  }

  fn new_with_range(is_range: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
    let date = if is_range {
      Date::Range(None, None)
    } else {
      Date::Single(None)
    };

    let calendar = cx.new(|cx| {
      let mut this = CalendarState::new(window, cx);
      this.set_date(date, window, cx);
      this
    });

    let subscriptions = vec![cx.subscribe_in(
      &calendar,
      window,
      |this, _, event: &CalendarEvent, window, cx| match event {
        CalendarEvent::Selected(date) => {
          this.commit_date(*date, true, cx);
          this.focus_handle.focus(window, cx);
        }
      },
    )];

    Self {
      focus_handle: cx.focus_handle(),
      date,
      disabled_matcher: calendar.read(cx).disabled_matcher.clone(),
      calendar,
      open: false,
      date_format: "%Y-%m-%d".into(),
      number_of_months: if is_range { 2 } else { 1 },
      _subscriptions: subscriptions,
    }
  }

  /// Set display format, default: `%Y-%m-%d`.
  pub fn date_format(mut self, format: impl Into<SharedString>) -> Self {
    self.date_format = format.into();
    self
  }

  /// Set number of months in the popover calendar.
  ///
  /// Default: 1 for a single-date picker, 2 for a range picker.
  pub fn number_of_months(mut self, number_of_months: usize) -> Self {
    self.number_of_months = number_of_months;
    self
  }

  /// Get current date value.
  pub fn date(&self) -> Date {
    self.date
  }

  /// Assign a date without emitting a change event. The selection must match
  /// the mode chosen at construction. Reversed ranges and disabled endpoints
  /// are rejected, including disabled endpoints of incomplete ranges.
  pub fn set_date(&mut self, date: impl Into<Date>, _: &mut Window, cx: &mut Context<Self>) {
    self.update_date(date.into(), false, cx);
  }

  /// Set disabled matcher for the calendar.
  pub fn disabled_matcher(self, disabled: impl Into<Matcher>) -> Self {
    self.disabled_matcher.replace(Some(disabled.into()));
    self
  }

  fn update_date(&mut self, date: Date, emit: bool, cx: &mut Context<Self>) {
    if date.is_single() == self.date.is_single()
      && self
        .calendar
        .update(cx, |calendar, cx| calendar.try_set_date(date, cx))
    {
      self.commit_date(date, emit, cx);
    }
  }

  /// The calendar already accepted the selection; do not run a custom rule
  /// twice.
  fn commit_date(&mut self, date: Date, emit: bool, cx: &mut Context<Self>) {
    self.date = date;
    self.open = false;
    if emit {
      cx.emit(DatePickerEvent::Change(date));
    }
    cx.notify();
  }

  fn on_escape(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
    if !self.open {
      cx.propagate();
      return;
    }

    self.set_open(false, window, cx);
  }

  fn on_enter(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
    self.set_open(true, window, cx);
  }

  fn on_delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
    self.clean(&ClickEvent::default(), window, cx);
  }

  // If focus stays inside date picker when closing popover, focus back to
  // input.
  fn focus_back_if_need(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    if self.focus_handle.contains_focused(window, cx) {
      self.focus_handle.focus(window, cx);
    }
  }

  fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
    if self.open == open {
      return;
    }

    self.open = open;
    if !open {
      // The first click in a range edits only the calendar. Dismissing the
      // popover without a commit discards that draft.
      if self.calendar.read(cx).date() != self.date {
        self.calendar.update(cx, |calendar, cx| {
          calendar.apply_accepted_date(self.date, cx);
        });
      }
      self.focus_back_if_need(window, cx);
    }
    cx.notify();
  }

  fn clean(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
    cx.stop_propagation();
    let empty = match self.date {
      Date::Single(_) => Date::Single(None),
      Date::Range(..) => Date::Range(None, None),
    };
    self.update_date(empty, true, cx);
  }

  fn select_preset(&mut self, preset: &DateRangePreset, cx: &mut Context<Self>) {
    let date = match preset.value {
      DateRangePresetValue::Single(day) if self.date.is_single() => Date::from(day),
      DateRangePresetValue::Single(day) => Date::from((day, day)),
      DateRangePresetValue::Range(start, end) => Date::from((start, end)),
    };
    self.update_date(date, true, cx);
  }
}

/// A DatePicker element.
#[derive(IntoElement)]
pub struct DatePicker {
  id: ElementId,
  style: StyleRefinement,
  state: Entity<DatePickerState>,
  cleanable: bool,
  placeholder: Option<SharedString>,
  size: Size,
  /// Number of months in the popover calendar. `None` defers to the state
  /// (1 for single-date, 2 for range pickers).
  number_of_months: Option<usize>,
  presets: Option<Vec<DateRangePreset>>,
  appearance: bool,
  disabled: bool,
}

impl_sizable!(DatePicker);

impl Focusable for DatePicker {
  fn focus_handle(&self, cx: &App) -> FocusHandle {
    self.state.focus_handle(cx)
  }
}

impl_styled!(DatePicker);
impl_disableable!(DatePicker);

impl Render for DatePickerState {
  fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
    Empty
  }
}

impl DatePicker {
  /// Create a new DatePicker with the given [`DatePickerState`].
  pub fn new(state: &Entity<DatePickerState>) -> Self {
    Self {
      id: ("date-picker", state.entity_id()).into(),
      state: state.clone(),
      cleanable: false,
      placeholder: None,
      size: Size::default(),
      style: StyleRefinement::default(),
      number_of_months: None,
      presets: None,
      appearance: true,
      disabled: false,
    }
  }

  /// Set placeholder.
  pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
    self.placeholder = Some(placeholder.into());
    self
  }

  /// Set whether clear button should be shown when value exists.
  pub fn cleanable(mut self, cleanable: bool) -> Self {
    self.cleanable = cleanable;
    self
  }

  /// Set quick selections. In range mode a single-day preset selects that day
  /// as both endpoints. Single-date pickers ignore range presets. As with
  /// `set_date`, reversed or disabled selections are ignored without an event.
  pub fn presets(mut self, presets: Vec<DateRangePreset>) -> Self {
    self.presets = Some(presets);
    self
  }

  /// Set number of months to display in the popover calendar.
  ///
  /// When unset, the picker uses its state's value: 1 for a single-date picker
  /// and 2 for a range picker.
  pub fn number_of_months(mut self, number_of_months: usize) -> Self {
    self.number_of_months = Some(number_of_months);
    self
  }

  /// Set appearance style.
  pub fn appearance(mut self, appearance: bool) -> Self {
    self.appearance = appearance;
    self
  }
}

impl RenderOnce for DatePicker {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    self.state.update(cx, |state, _| {
      // Write back only on change to avoid a redundant state update every
      // frame. An explicit element override wins; otherwise keep the state's
      // value so `DatePickerState::number_of_months` is not overwritten.
      if let Some(number_of_months) = self.number_of_months
        && state.number_of_months != number_of_months
      {
        state.number_of_months = number_of_months;
      }
    });

    let state_view = self.state.read(cx);
    let show_clean = self.cleanable && state_view.date.is_some() && !self.disabled;
    let placeholder = self.placeholder.clone().unwrap_or_else(placeholder_text);
    let display_title = state_view
      .date
      .format(&state_view.date_format)
      .unwrap_or_else(|| placeholder.clone());
    let open = state_view.open;
    let number_of_months = self
      .number_of_months
      .unwrap_or(state_view.number_of_months)
      .max(1);

    let trigger_state = self.state.clone();
    let trigger = Button::new(("date-picker-trigger", self.state.entity_id()))
      .with_size(self.size)
      .map(|this| {
        if self.appearance {
          this.with_default()
        } else {
          this.flat()
        }
      })
      // The trigger is marked selected while the popover is open, which
      // `Popover::trigger` applies from the open state. Adding focus here as well
      // kept the button lit after the popover closed, because closing hands focus
      // back to the trigger.
      .disabled(self.disabled)
      .expand(true)
      .child(
        h_flex()
          .w_full()
          .relative()
          .items_center()
          .justify_between()
          .min_w_0()
          // The clear button lives in an absolute overlay pinned to the right
          // edge, so it cannot stretch the trigger's layout height. Reserve
          // its width plus a gap so the title never runs underneath it. The
          // button is rendered at `self.size`, so the reservation must use the
          // same tier's `component_height` (not the smaller one).
          .when(show_clean, |this| {
            this.pr(self.size.component_height() + self.size.container_gap())
          })
          .child(
            div()
              .min_w_0()
              .overflow_hidden()
              .when(!trigger_state.read(cx).date.is_some(), |this| {
                this.text_color(cx.theme().muted_foreground)
              })
              .child(display_title),
          )
          .when(!show_clean, |this| {
            this.child(
              Icon::new(IconName::Calendar)
                .with_size(self.size)
                .text_color(cx.theme().muted_foreground),
            )
          })
          .when(show_clean, |this| {
            // The trigger is a `Button`, whose own `component_px` padding
            // insets this content box. Push the overlay back out by that
            // padding so the clear button sits flush with the border box, the
            // same place `Input`'s suffix lands.
            this.child(
              div()
                .absolute()
                .top_0()
                .bottom_0()
                .right(rems(-self.size.component_px().0))
                .flex()
                .items_center()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                  cx.stop_propagation();
                })
                .child(
                  crate::widgets::input::clear_button(
                    ("date-picker-clean", self.state.entity_id()),
                    self.size,
                    cx,
                  )
                  .on_click({
                    let state = self.state.clone();
                    move |_, window, cx| {
                      state.update(cx, |state, cx| {
                        state.clean(&ClickEvent::default(), window, cx);
                        state.focus_handle.focus(window, cx);
                      });
                    }
                  }),
                ),
            )
          }),
      );

    let state_for_popover = self.state.clone();
    let presets = self.presets.clone();
    let size = self.size;

    let field: AnyElement = if self.disabled {
      trigger.into_any_element()
    } else {
      Popover::new(("date-picker-popover", self.state.entity_id()))
        .anchor(Anchor::BottomLeft)
        .open(open)
        .track_focus(&self.focus_handle(cx))
        .overlay_closable(true)
        .on_open_change({
          let state = self.state.clone();
          move |open, window, cx| {
            state.update(cx, |state, cx| {
              state.set_open(*open, window, cx);
            });
          }
        })
        .trigger(trigger)
        .content(move |_, _window, cx| {
          h_flex()
            .gap(size.em(0.75))
            .items_start()
            .when_some(presets.clone(), |this, presets| {
              this.child(
                v_flex()
                  .my(size.container_gap())
                  .gap(size.component_gap())
                  .justify_end()
                  .children(presets.into_iter().enumerate().map(|(ix, preset)| {
                    Button::new(("preset", ix))
                      // Presets are part of the picker popover, so they follow
                      // the picker's size tier like the trigger and calendar.
                      .with_size(size)
                      .flat()
                      .tab_stop(false)
                      .label(preset.label.clone())
                      .on_click({
                        let state = state_for_popover.clone();
                        move |_, _, cx| {
                          state.update(cx, |state, cx| {
                            state.select_preset(&preset, cx);
                          });
                        }
                      })
                  })),
              )
            })
            .child(
              Calendar::new(&state_for_popover.read(cx).calendar)
                .number_of_months(number_of_months)
                .border_0()
                .rounded(rems(0.))
                .p_0()
                .with_size(size),
            )
        })
        .into_any_element()
    };

    div()
      .id(self.id.clone())
      .w_full()
      .key_context(CONTEXT)
      .track_focus(&self.focus_handle(cx).tab_stop(true))
      .when(!self.disabled, |this| {
        this
          .on_action(window.listener_for(&self.state, DatePickerState::on_enter))
          .on_action(window.listener_for(&self.state, DatePickerState::on_delete))
      })
      .when(open && !self.disabled, |this| {
        this.on_action(window.listener_for(&self.state, DatePickerState::on_escape))
      })
      .refine_style(&self.style)
      .child(field)
  }
}
