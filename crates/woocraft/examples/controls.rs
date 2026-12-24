use gpui::{
  AnyElement, App, AppContext, Context, Entity, IntoElement, Menu, ParentElement, Pixels, Render,
  ScrollStrategy, SharedString, Styled, Subscription, Task, Window, div,
  prelude::FluentBuilder as _, px,
};
use jiff::{ToSpan, ZonedDateTime, civil::Date};
use woocraft::{
  ActiveTheme, AppMenuBar, Avatar, AvatarGroup, Badge, Breadcrumb, BreadcrumbItem, Button,
  ButtonVariants, Calendar, CalendarEvent, CalendarState, Checkbox, CheckboxGroup, CheckboxOption,
  ColorPicker, ColorPickerEvent, ColorPickerState, DatePicker, DatePickerEvent, DatePickerState,
  DateRangePreset, Disableable, Divider, Icon, IconLabel, IndexPath, Input, InputState, Kbd, Label,
  Link, List, ListDelegate, ListItem, ListState, Matcher, MenuExt as _, Notification,
  NotificationCenter, NotificationPlacement, NotificationState, NotificationType, NumberInput,
  Pagination, Popover, PopupMenuItem, Progress, ProgressCircle, Radio, RadioGroup, RadioOption,
  Scroll, Selectable, Sizable, Slider, SliderState, Spinner, StyledExt, Switch, Tag, TitleBar,
  Tooltip, WidgetGroup, WindowBorder, h_flex, h_resizable, init, resizable_panel, v_flex,
  v_resizable,
};

mod support;

fn resizable_panel_box(content: impl Into<String>) -> AnyElement {
  div()
    .p_4()
    .size_full()
    .child(content.into())
    .into_any_element()
}

#[derive(Clone)]
struct DemoListEntry {
  title: &'static str,
  subtitle: &'static str,
  tag: &'static str,
}

struct DemoListDelegate {
  section_titles: Vec<&'static str>,
  entries: Vec<Vec<DemoListEntry>>,
  filtered_indices: Vec<Vec<usize>>,
  current_page: usize,
  page_size: usize,
  selected: Option<IndexPath>,
  right_clicked: Option<IndexPath>,
  confirmed: Option<IndexPath>,
  loading: bool,
}

impl DemoListDelegate {
  fn new() -> Self {
    let section_titles = vec!["Framework", "Utility", "Design"];
    let entries = vec![
      vec![
        DemoListEntry {
          title: "Renderer",
          subtitle: "High-performance viewport renderer",
          tag: "Core",
        },
        DemoListEntry {
          title: "Scheduler",
          subtitle: "Task orchestration and frame budget",
          tag: "Core",
        },
        DemoListEntry {
          title: "Input Hub",
          subtitle: "Unified keyboard and pointer pipeline",
          tag: "Input",
        },
        DemoListEntry {
          title: "Theme Engine",
          subtitle: "Runtime token and palette switching",
          tag: "Style",
        },
        DemoListEntry {
          title: "Widget Registry",
          subtitle: "Composable widget lifecycle management",
          tag: "UI",
        },
      ],
      vec![
        DemoListEntry {
          title: "Logger",
          subtitle: "Structured event and diagnostics",
          tag: "Observability",
        },
        DemoListEntry {
          title: "Inspector",
          subtitle: "Runtime tree and style inspection",
          tag: "Debug",
        },
        DemoListEntry {
          title: "Clipboard",
          subtitle: "Cross-platform clipboard bridge",
          tag: "Platform",
        },
        DemoListEntry {
          title: "Virtual Scroller",
          subtitle: "Variable-size list virtualization",
          tag: "List",
        },
        DemoListEntry {
          title: "Command Palette",
          subtitle: "Search and action execution",
          tag: "UX",
        },
      ],
      vec![
        DemoListEntry {
          title: "Typography",
          subtitle: "CJK-aware font fallback configuration",
          tag: "Text",
        },
        DemoListEntry {
          title: "Icon Pack",
          subtitle: "Semantic icon naming and rendering",
          tag: "Assets",
        },
        DemoListEntry {
          title: "Spacing",
          subtitle: "Consistent layout rhythm tokens",
          tag: "Layout",
        },
        DemoListEntry {
          title: "Motion",
          subtitle: "Animation timing and transitions",
          tag: "Interaction",
        },
        DemoListEntry {
          title: "Accessibility",
          subtitle: "Focus, contrast and keyboard support",
          tag: "A11y",
        },
      ],
    ];

    let filtered_indices = entries
      .iter()
      .map(|section| (0..section.len()).collect::<Vec<_>>())
      .collect::<Vec<_>>();
    Self {
      section_titles,
      entries,
      filtered_indices,
      current_page: 1,
      page_size: 3,
      selected: None,
      right_clicked: None,
      confirmed: None,
      loading: false,
    }
  }

  fn is_loading(&self) -> bool {
    self.loading
  }

  fn set_loading(&mut self, loading: bool) {
    self.loading = loading;
  }

  fn total_pages(&self) -> usize {
    let max_len = self
      .filtered_indices
      .iter()
      .map(Vec::len)
      .max()
      .unwrap_or(0);
    let page_size = self.page_size.max(1);
    max_len.div_ceil(page_size).max(1)
  }

  fn current_page(&self) -> usize {
    self.current_page
  }

  fn set_current_page(&mut self, page: usize) {
    self.current_page = page.clamp(1, self.total_pages());
  }

  fn visible_bounds(&self, section: usize) -> (usize, usize, usize) {
    let total = self.filtered_indices.get(section).map_or(0, Vec::len);
    let start = (self.current_page.saturating_sub(1)) * self.page_size;
    let start = start.min(total);
    let end = (start + self.page_size).min(total);
    (start, end, total)
  }

  fn selected_summary(&self) -> String {
    self
      .selected
      .map(|ix| format!("{}:{}", ix.section, ix.row))
      .unwrap_or_else(|| "None".to_string())
  }

  fn right_clicked_summary(&self) -> String {
    self
      .right_clicked
      .map(|ix| format!("{}:{}", ix.section, ix.row))
      .unwrap_or_else(|| "None".to_string())
  }

  fn confirmed_summary(&self) -> String {
    self
      .confirmed
      .map(|ix| format!("{}:{}", ix.section, ix.row))
      .unwrap_or_else(|| "None".to_string())
  }
}

impl ListDelegate for DemoListDelegate {
  type Item = ListItem;

  fn perform_search(
    &mut self, query: &str, _window: &mut Window, _cx: &mut Context<ListState<Self>>,
  ) -> Task<()> {
    let query = query.trim().to_lowercase();
    self.filtered_indices = self
      .entries
      .iter()
      .map(|section| {
        section
          .iter()
          .enumerate()
          .filter_map(|(ix, item)| {
            if query.is_empty()
              || item.title.to_lowercase().contains(&query)
              || item.subtitle.to_lowercase().contains(&query)
              || item.tag.to_lowercase().contains(&query)
            {
              Some(ix)
            } else {
              None
            }
          })
          .collect::<Vec<_>>()
      })
      .collect::<Vec<_>>();
    self.current_page = 1;

    Task::ready(())
  }

  fn sections_count(&self, _cx: &App) -> usize {
    self.entries.len()
  }

  fn items_count(&self, section: usize, _cx: &App) -> usize {
    let (start, end, _) = self.visible_bounds(section);
    end.saturating_sub(start)
  }

  fn render_item(
    &mut self, ix: IndexPath, _window: &mut Window, cx: &mut Context<ListState<Self>>,
  ) -> Option<Self::Item> {
    let (start, ..) = self.visible_bounds(ix.section);
    let filtered_ix = *self.filtered_indices.get(ix.section)?.get(start + ix.row)?;
    let item = self.entries.get(ix.section)?.get(filtered_ix)?;
    let title = item.title;
    let subtitle = item.subtitle;
    let tag = item.tag;
    let confirmed = self.confirmed.map(|v| v.eq_row(&ix)).unwrap_or(false);

    Some(
      ListItem::new(("controls-list-item", ix.section * 1000 + ix.row))
        .check_icon(Icon::new(woocraft::IconName::CheckmarkCircle))
        .confirmed(confirmed)
        .child(
          v_flex()
            .gap_0p5()
            .child(div().font_medium().child(title))
            .child(
              div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(subtitle),
            ),
        )
        .suffix(move |_, _| Tag::new().outline().small().child(tag)),
    )
  }

  fn render_section_header(
    &mut self, section: usize, _window: &mut Window, cx: &mut Context<ListState<Self>>,
  ) -> Option<impl IntoElement> {
    let total = self.filtered_indices.get(section).map_or(0, Vec::len);
    // A grouping label sits on a surface step, not on control chrome: the
    // track colour is a recess cut into the page for a control to sit in, and
    // as a full-width band it reads as a lit strip in a dark theme.
    Some(
      h_flex()
        .px_2()
        .py_1()
        .justify_between()
        .bg(cx.theme().tab_bar)
        .border_b_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().child(self.section_titles[section]))
        .child(
          div()
            .text_color(cx.theme().muted_foreground)
            .child(format!("{total} items")),
        ),
    )
  }

  fn render_section_footer(
    &mut self, section: usize, _window: &mut Window, cx: &mut Context<ListState<Self>>,
  ) -> Option<impl IntoElement> {
    let (start, end, total) = self.visible_bounds(section);
    Some(
      h_flex()
        .w_full()
        .px_2()
        .py_1()
        .justify_between()
        .text_color(cx.theme().muted_foreground)
        .child(format!(
          "Page {} · Showing {}-{} / {}",
          self.current_page,
          start + usize::from(total > 0),
          end,
          total
        )),
    )
  }

  fn loading(&self, _cx: &App) -> bool {
    self.loading
  }

  fn set_selected_index(
    &mut self, ix: Option<IndexPath>, _window: &mut Window, _cx: &mut Context<ListState<Self>>,
  ) {
    self.selected = ix;
  }

  fn set_right_clicked_index(
    &mut self, ix: Option<IndexPath>, _window: &mut Window, _cx: &mut Context<ListState<Self>>,
  ) {
    self.right_clicked = ix;
  }

  fn confirm(
    &mut self, _secondary: bool, _window: &mut Window, _cx: &mut Context<ListState<Self>>,
  ) {
    self.confirmed = self.selected;
  }

  fn has_more(&self, _cx: &App) -> bool {
    false
  }

  fn load_more_threshold(&self) -> usize {
    0
  }

  fn load_more(&mut self, _window: &mut Window, _cx: &mut Context<ListState<Self>>) {
    // no-op, this demo uses explicit pagination
  }
}

struct ControlsWindow {
  checked: bool,
  checkbox_group_selected: Vec<SharedString>,
  checkbox_tree_selected: Vec<SharedString>,
  radio_group_selected: Option<SharedString>,
  radio_tree_selected: Option<SharedString>,
  switched: bool,
  slider_state: Entity<SliderState>,
  popover_slider_state: Entity<SliderState>,
  notification_state: Entity<NotificationState>,
  link_clicks: usize,
  button_clicks: usize,
  page: usize,
  color_picker_state: Entity<ColorPickerState>,
  menu_selected: String,
  loading_items: [bool; 3],
  breadcrumb_last: &'static str,
  popover_open: bool,
  button_group_selected: Vec<usize>,
  toggle_checked: bool,
  toggle_group_checks: Vec<bool>,
  input_state1: Entity<InputState>,
  input_state2: Entity<InputState>,
  number_input_state: Entity<InputState>,
  calendar_single_state: Entity<CalendarState>,
  calendar_range_state: Entity<CalendarState>,
  calendar_limited_state: Entity<CalendarState>,
  date_picker_single_state: Entity<DatePickerState>,
  date_picker_range_state: Entity<DatePickerState>,
  date_picker_minimal_state: Entity<DatePickerState>,
  date_picker_disabled_state: Entity<DatePickerState>,
  _time_subscriptions: Vec<Subscription>,
  list_state: Entity<ListState<DemoListDelegate>>,
  list_searchable: bool,
  list_selectable: bool,
  app_menu_bar: Entity<AppMenuBar>,
}

fn nearest_weekday(mut date: Date) -> Date {
  loop {
    let weekday = date.weekday().to_sunday_zero_offset();
    if weekday != 0 && weekday != 6 {
      return date;
    }
    date = date.tomorrow().expect("valid next weekday date");
  }
}

fn month_end(date: Date) -> Date {
  date.last_of_month()
}

impl ControlsWindow {
  fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
    let slider_state = cx.new(|_| {
      SliderState::new()
        .min(0.0)
        .max(100.0)
        .step(5.0)
        .default_value(20.0)
    });
    let popover_slider_state = cx.new(|_| {
      SliderState::new()
        .min(50.0)
        .max(200.0)
        .step(5.0)
        .default_value(100.0)
    });
    let notification_state = cx.new(|_| NotificationState::new().max_items(6));
    let input_state1 = cx.new(|cx| InputState::text_field(cx).placeholder("Search package..."));
    let input_state2 = cx.new(|cx| InputState::text_field(cx).placeholder("Search package..."));
    let number_input_state = cx.new(|cx| InputState::text_field(cx).default_value("10"));
    let list_state = cx.new(|cx| {
      ListState::new(DemoListDelegate::new(), window, cx)
        .searchable(true)
        .selectable(true)
    });
    let app_menu_bar = AppMenuBar::new(cx);
    let color_picker_state = cx.new(|_| ColorPickerState::new());
    let today = ZonedDateTime::now().date();
    let single_date = nearest_weekday(today);
    let range_start = nearest_weekday(today.tomorrow().expect("valid next day"));
    let range_end = nearest_weekday(range_start.checked_add(6.days()).expect("valid range end"));
    let bounded_start = nearest_weekday(today.checked_add(2.days()).expect("valid start"));
    let bounded_end = nearest_weekday(today.checked_add(10.days()).expect("valid end"));
    let limit_min = today.checked_sub(30.days()).expect("valid limit min");
    let limit_max = today.checked_add(120.days()).expect("valid limit max");

    let calendar_single_state = cx.new(|cx| {
      let mut state = CalendarState::new(window, cx);
      state.set_date(single_date, window, cx);
      state
    });
    let calendar_range_state = cx.new(|cx| {
      let mut state = CalendarState::new(window, cx);
      state.set_date((range_start, range_end), window, cx);
      state
    });
    let calendar_limited_state = cx.new(|cx| {
      let mut state = CalendarState::new(window, cx).disabled_matcher(Matcher::custom({
        move |date| {
          let weekday = date.weekday().to_sunday_zero_offset();
          let weekend = weekday == 0 || weekday == 6;
          let outside_window = *date < limit_min || *date > limit_max;
          weekend || outside_window || date.day() == 13
        }
      }));
      state.set_date((bounded_start, bounded_end), window, cx);
      state
    });

    let date_picker_single_state = cx.new(|cx| {
      let mut state = DatePickerState::new(window, cx)
        .date_format("%Y-%m-%d")
        .disabled_matcher(vec![0, 6]);
      state.set_date(single_date, window, cx);
      state
    });
    let date_picker_range_state = cx.new(|cx| {
      let mut state = DatePickerState::range(window, cx)
        .date_format("%Y-%m-%d")
        .number_of_months(2)
        .disabled_matcher(Matcher::custom(move |date| {
          let weekday = date.weekday().to_sunday_zero_offset();
          weekday == 0 || weekday == 6
        }));
      state.set_date((range_start, range_end), window, cx);
      state
    });
    let date_picker_minimal_state = cx.new(|cx| {
      let mut state = DatePickerState::new(window, cx).date_format("%b %d, %Y");
      state.set_date(today, window, cx);
      state
    });
    let date_picker_disabled_state = cx.new(|cx| {
      let mut state = DatePickerState::new(window, cx).date_format("%Y-%m-%d");
      state.set_date(
        today.checked_add(15.days()).expect("valid future date"),
        window,
        cx,
      );
      state
    });

    cx.new(|cx| {
      let time_subscriptions = vec![
        cx.subscribe(
          &calendar_single_state,
          |_: &mut Self, _, _: &CalendarEvent, cx| cx.notify(),
        ),
        cx.subscribe(
          &calendar_range_state,
          |_: &mut Self, _, _: &CalendarEvent, cx| cx.notify(),
        ),
        cx.subscribe(
          &calendar_limited_state,
          |_: &mut Self, _, _: &CalendarEvent, cx| cx.notify(),
        ),
        cx.subscribe(
          &date_picker_single_state,
          |_: &mut Self, _, _: &DatePickerEvent, cx| cx.notify(),
        ),
        cx.subscribe(
          &date_picker_range_state,
          |_: &mut Self, _, _: &DatePickerEvent, cx| cx.notify(),
        ),
        cx.subscribe(
          &date_picker_minimal_state,
          |_: &mut Self, _, _: &DatePickerEvent, cx| cx.notify(),
        ),
        cx.subscribe(
          &date_picker_disabled_state,
          |_: &mut Self, _, _: &DatePickerEvent, cx| cx.notify(),
        ),
        cx.subscribe(
          &color_picker_state,
          |_: &mut Self, _, _: &ColorPickerEvent, cx| cx.notify(),
        ),
      ];

      Self {
        checked: false,
        checkbox_group_selected: vec!["email".into()],
        checkbox_tree_selected: vec!["react".into()],
        radio_group_selected: Some("email".into()),
        radio_tree_selected: Some("react".into()),
        switched: true,
        slider_state,
        popover_slider_state,
        notification_state,
        link_clicks: 0,
        button_clicks: 0,
        page: 1,
        color_picker_state,
        menu_selected: "None".to_string(),
        loading_items: [false; 3],
        breadcrumb_last: "Home",
        popover_open: false,
        button_group_selected: vec![0],
        toggle_checked: false,
        toggle_group_checks: vec![false, true, false],
        input_state1,
        input_state2,
        number_input_state,
        calendar_single_state,
        calendar_range_state,
        calendar_limited_state,
        date_picker_single_state,
        date_picker_range_state,
        date_picker_minimal_state,
        date_picker_disabled_state,
        _time_subscriptions: time_subscriptions,
        list_state,
        list_searchable: true,
        list_selectable: true,
        app_menu_bar,
      }
    })
  }
}

impl Render for ControlsWindow {
  fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    WindowBorder::new()
      .child(
        v_flex()
          .size_full()
          .min_h_0()
          .child(self.render_title_bar())
          .child(
            Scroll::vertical().flex_1().min_h_0().child(
              v_flex()
                .p_6()
                .gap_4()
                .child(self.render_overview(cx))
                .child(self.render_inputs(cx))
                .child(self.render_color_picker(cx))
                .child(Divider::horizontal_dashed().label("newly added capabilities"))
                .child(self.render_avatars())
                .child(self.render_buttons(cx))
                .child(Divider::horizontal_dashed().label("layout & navigation"))
                .child(self.render_resizable(cx))
                .child(self.render_pagination(cx))
                .child(Divider::horizontal_dashed().label("time components"))
                .child(self.render_time_components(cx))
                .child(self.render_summary(cx)),
            ),
          ),
      )
      .child(
        NotificationCenter::new(&self.notification_state)
          .placement(NotificationPlacement::BottomRight),
      )
  }
}

/// Renders one section per helper below so each section keeps its own stack
/// frame; a single `render` body would hold every widget temporary at once and
/// trip `clippy::large_unopt_stack_frames` in debug builds.
impl ControlsWindow {
  fn render_title_bar(&self) -> impl IntoElement {
    TitleBar::new()
      .title("Woocraft Controls Example")
      .app_menu_bar(self.app_menu_bar.clone())
      .title_menu(|menu, _, _| {
        menu
          .item(PopupMenuItem::new("New Workspace"))
          .item(PopupMenuItem::new("Open Project"))
          .separator()
          .item(PopupMenuItem::new("Settings"))
          .separator()
          // The gpui inspector: pick an element in the running app and read its
          // resolved style, bounds and text style. The quickest way to answer
          // "why is this box 1px taller than its neighbour". It only exists in
          // debug builds, so the item does too.
          .when(cfg!(debug_assertions), |menu| {
            menu.item(
              PopupMenuItem::new("Open GPUI Inspector").on_click(|_, window, cx| {
                #[cfg(debug_assertions)]
                window.toggle_inspector(cx);
                #[cfg(not(debug_assertions))]
                let _ = (window, cx);
              }),
            )
          })
      })
      .theme_button(true)
      .language_button(true)
      // Restrict the language menu to the languages this example ships
      // (a subset of woocraft's full coverage); remove the call below
      // to list every language woocraft supports instead.
      .languages([
        "en-us", "zh-hans", "zh-hant", "ja-jp", "ko-kr", "de-de", "fr-fr", "es-es",
      ])
      .zoom_button(true)
  }

  fn render_overview(&self, cx: &mut Context<Self>) -> impl IntoElement {
    let view = cx.entity().clone();
    let menu_refresh = view.clone();
    let menu_pin = view.clone();
    let context_copy = view.clone();
    let context_inspect = view;

    v_flex().gap_4()
    .child(
      div()
        .text_xl()
        .font_semibold()
        .child("Woocraft Controls Preview"),
    )
    .child(
      v_flex()
        .gap_2()
        .child(div().text_sm().child("Icon sources"))
        .child(
          h_flex()
            .items_center()
            .gap_6()
            .child(
              v_flex()
                .gap_1()
                .items_center()
                .child(Icon::new(woocraft::IconName::Apps).size_10())
                .child(div().text_sm().child("Built-in icon")),
            )
            .child(
              v_flex()
                .gap_1()
                .items_center()
                .child(Icon::new("external/star.svg").size_10())
                .child(div().text_sm().child("External path icon")),
            )
            .child(
              v_flex()
                .gap_1()
                .items_center()
                .child(Icon::new("external-star").size_10())
                .child(div().text_sm().child("External alias icon")),
            ),
        ),
    )
    .child(
      v_flex()
        .gap_2()
        .child(div().text_sm().child("Breadcrumb"))
        .child(
          Breadcrumb::new()
            .child(BreadcrumbItem::new("Home").on_click(cx.listener(
              |this, _, _, cx| {
                this.breadcrumb_last = "Home";
                cx.notify();
              },
            )))
            .child(BreadcrumbItem::new("Library").on_click(cx.listener(
              |this, _, _, cx| {
                this.breadcrumb_last = "Library";
                cx.notify();
              },
            )))
            .child(BreadcrumbItem::new("Components").on_click(cx.listener(
              |this, _, _, cx| {
                this.breadcrumb_last = "Components";
                cx.notify();
              },
            )))
            .child(BreadcrumbItem::new("Breadcrumb").disabled(true)),
        )
        .child(Label::new(format!("breadcrumb_last = {}", self.breadcrumb_last))),
    )
    .child(
      v_flex()
        .gap_2()
        .child(div().text_sm().child("Popover"))
        .child(
          h_flex().items_center().gap_3().child(
            Popover::new("demo-popover")
              .on_open_change(cx.listener(|this, open, _, cx| {
                this.popover_open = *open;
                cx.notify();
              }))
              .trigger(
                Button::new("popover-trigger")
                  .label("Open Popover")
                  .with_default(),
              )
              .content({
                let popover_slider_state = self.popover_slider_state.clone();
                move |_, _, cx| {
                  v_flex()
                    .gap_2()
                    .child(div().font_semibold().child("Popover Content"))
                    .child(
                      div()
                        .text_sm()
                        .child("Migrated from deprecated/ui and styled by new theme tokens."),
                    )
                    // A slider inside a popover: the thumb hangs half its width
                    // past the value it sits on, so this is where a clipping
                    // container shows up.
                    .child(
                      h_flex()
                        .items_center()
                        .gap_2()
                        .w(px(240.))
                        .child(Slider::new(&popover_slider_state))
                        .child(
                          div()
                            .flex_shrink_0()
                            .w_10()
                            .child(format!("{:.0}", popover_slider_state.read(cx).value().end())),
                        ),
                    )
                }
              }),
          )
          .child(Label::new(format!("popover_open = {}", self.popover_open))),
        )
        // The same slider reached through a `Button::menu` dropdown, which is how
        // the title bar's zoom control opens. A menu item is a `Button`, so this
        // covers the nesting the popover above does not.
        .child(
          h_flex().items_center().gap_3().child({
            let state = self.popover_slider_state.clone();
            Button::new("menu-slider-trigger")
              .label("Open Menu")
              .with_default()
              .menu(move |menu, _, _| {
                let state = state.clone();
                menu.item(PopupMenuItem::element({
                  let state = state.clone();
                  move |_, cx| {
                    h_flex()
                      .items_center()
                      .gap_2()
                      .w(px(240.))
                      .child(Slider::new(&state))
                      .child(
                        div()
                          .flex_shrink_0()
                          .w_10()
                          .child(format!("{:.0}", state.read(cx).value().end())),
                      )
                  }
                }))
              })
          }),
        ),
    )
    .child(
      v_flex()
        .gap_2()
        .child(div().text_sm().child("Menu"))
        .child(
          h_flex()
            .items_center()
            .gap_3()
            .child(
              Button::new("controls-menu-trigger")
                .label("Open Menu")
                .with_default()
                .menu(move |menu, _, _| {
                  let menu_refresh = menu_refresh.clone();
                  let menu_pin = menu_pin.clone();
                  menu
                    .item(
                      PopupMenuItem::new("Refresh")
                        .icon(woocraft::IconName::ArrowSync)
                        .on_click(move |_, _, cx| {
                          menu_refresh.update(cx, |state, cx| {
                            state.menu_selected = "Refresh".to_string();
                            cx.notify();
                          });
                        }),
                    )
                    .item(
                      PopupMenuItem::new("Pinned")
                        .checked(true)
                        .on_click(move |_, _, cx| {
                          menu_pin.update(cx, |state, cx| {
                            state.menu_selected = "Pinned".to_string();
                            cx.notify();
                          });
                        }),
                    )
                    .item(PopupMenuItem::new("Disabled Item").disabled(true))
                    .separator()
                    .item(PopupMenuItem::link(
                      "Open Project",
                      "https://github.com/Reverier-Xu/woocraft",
                    ))
                }),
            )
            .child(Label::new(format!("menu_selected = {}", self.menu_selected))),
        )
        .child(
          div()
            .w(px(360.))
            .h(px(120.))
            .rounded(cx.theme().radius_container)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().card)
            .text_color(cx.theme().card_foreground)
            .flex()
            .items_center()
            .justify_center()
            .child("Right click this area")
            .menu(move |menu, _, _| {
              let context_copy = context_copy.clone();
              let context_inspect = context_inspect.clone();
              menu
                .item(PopupMenuItem::new("Copy").on_click(move |_, _, cx| {
                  context_copy.update(cx, |state, cx| {
                    state.menu_selected = "Copy".to_string();
                    cx.notify();
                  });
                }))
                .item(PopupMenuItem::new("Inspect").on_click(move |_, _, cx| {
                  context_inspect.update(cx, |state, cx| {
                    state.menu_selected = "Inspect".to_string();
                    cx.notify();
                  });
                }))
            })
            .at_pointer(),
        )
        .child(
          div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(format!("Last selected: {}", self.menu_selected)),
        ),
    )
    .child(
      v_flex()
        .gap_2()
        .child(div().text_sm().child("Tooltip"))
        .child(
          h_flex()
            .items_center()
            .gap_3()
            .child(
              Button::new("tooltip-trigger")
                .label("Hover me")
                .tooltip(|window, cx| {
                  Tooltip::new("Tooltip from woocraft::Tooltip")
                    .key_binding(Some(
                      Kbd::new(gpui::Keystroke::parse("ctrl-k").expect("valid keystroke")),
                    ))
                    .build(window, cx)
                }),
            )
            .child(
              Button::new("tooltip-action-trigger")
                .label("Hover for action")
                .tooltip(|window, cx| {
                  Tooltip::new("Shortcut resolved from action binding")
                    .action(
                      &woocraft::actions::Cancel,
                      Some(woocraft::actions::POPOVER_CONTEXT),
                    )
                    .build(window, cx)
                }),
            )
            .child(div().text_sm().text_color(cx.theme().muted_foreground).child(
              "Move cursor over the button to preview tooltip",
            )),
        ),
    )
    .child(
      v_flex()
        .gap_2()
        .child(div().text_sm().child("Kbd"))
        .child(
          h_flex()
            .items_center()
            .gap_2()
            .child(div().text_sm().child("Shortcut:"))
            .child(Kbd::new(gpui::Keystroke::parse("ctrl-k").expect("valid keystroke")))
            .child(Kbd::new(
              gpui::Keystroke::parse("shift-enter").expect("valid keystroke"),
            )),
        ),
    )
    .child(
      v_flex()
        .gap_2()
        .child(div().text_sm().child("Scroll System"))
        .child(
          Scroll::vertical()
            .h(px(140.))
            .w(px(360.))
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius_container)
            .children((1..=24).map(|i| {
              div()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(cx.theme().border.opacity(0.5))
                .child(format!("Scrollable row #{i}"))
                .into_any_element()
            })),
        ),
    )
    .child(
      div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child("Component and value are bound: the Label below will reflect state in real-time after interaction"),
    )
  }

  fn render_inputs(&self, cx: &mut Context<Self>) -> impl IntoElement {
    let slider_value = self.slider_state.read(cx).value().end();

    v_flex().gap_4().child(
      v_flex()
        .gap_3()
        .child(div().text_sm().child("Inputs (single / number)"))
        .child(
          h_flex().items_center().gap_3().child(
            div()
              .w(px(280.))
              .child(Input::new(&self.input_state1).cleanable(true)),
          ),
        )
        .child(
          h_flex().items_center().gap_3().child(
            div().w(px(220.)).child(
              NumberInput::new(&self.number_input_state)
                .step(0.5)
                .min(0.0)
                .max(99.0),
            ),
          ),
        )
        .child(
          h_flex()
            .items_center()
            .gap_3()
            .child(
              Checkbox::new("demo-checkbox")
                .checked(self.checked)
                .tab_stop(true)
                .tab_index(1)
                .label("Enable")
                .on_click(cx.listener(|this, checked, _, cx| {
                  this.checked = *checked;
                  cx.notify();
                })),
            )
            .child(Label::new(format!("checked = {}", self.checked))),
        )
        .child(
          h_flex()
            .items_center()
            .gap_3()
            .child(
              Checkbox::new("demo-checkbox-indeterminate")
                .indeterminate(true)
                .label("Indeterminate"),
            )
            .child(Label::new("standalone indeterminate state")),
        )
        .child(div().text_sm().child("Checkbox Group"))
        .child(
          CheckboxGroup::new("demo-checkbox-group")
            .horizontal()
            .options([
              CheckboxOption::new("notification", "Notification"),
              CheckboxOption::new("email", "Email"),
              CheckboxOption::new("sms", "SMS"),
              CheckboxOption::new("push", "Push").disabled(true),
            ])
            .selected(self.checkbox_group_selected.clone())
            .on_change(cx.listener(|this, selected: &Vec<SharedString>, _, cx| {
              this.checkbox_group_selected = selected.clone();
              cx.notify();
            })),
        )
        .child(Label::new(format!(
          "checkbox_group = {:?}",
          self.checkbox_group_selected
        )))
        .child(div().text_sm().child("Checkbox Group (tree)"))
        .child(
          div().w(px(360.)).child(
            CheckboxGroup::new("demo-checkbox-tree")
              .option(
                CheckboxOption::new("frontend", "Frontend")
                  .child(CheckboxOption::new("react", "React"))
                  .child(CheckboxOption::new("vue", "Vue")),
              )
              .option(
                CheckboxOption::new("backend", "Backend")
                  .child(CheckboxOption::new("rust", "Rust"))
                  .child(CheckboxOption::new("node", "Node")),
              )
              .selected(self.checkbox_tree_selected.clone())
              .on_change(cx.listener(|this, selected: &Vec<SharedString>, _, cx| {
                this.checkbox_tree_selected = selected.clone();
                cx.notify();
              })),
          ),
        )
        .child(Label::new(format!(
          "checkbox_tree = {:?}",
          self.checkbox_tree_selected
        )))
        .child(
          h_flex()
            .items_center()
            .gap_3()
            .child(
              Radio::new("demo-radio-selected")
                .checked(true)
                .label("Selected"),
            )
            .child(
              Radio::new("demo-radio-unselected")
                .checked(false)
                .label("Unselected"),
            )
            .child(
              Radio::new("demo-radio-disabled")
                .checked(true)
                .disabled(true)
                .label("Disabled"),
            ),
        )
        .child(div().text_sm().child("Radio Group"))
        .child(
          RadioGroup::new("demo-radio-group")
            .horizontal()
            .options([
              RadioOption::new("notification", "Notification"),
              RadioOption::new("email", "Email"),
              RadioOption::new("sms", "SMS"),
              RadioOption::new("push", "Push").disabled(true),
            ])
            .selected(self.radio_group_selected.clone())
            .on_change(cx.listener(|this, selected: &SharedString, _, cx| {
              this.radio_group_selected = Some(selected.clone());
              cx.notify();
            })),
        )
        .child(Label::new(format!(
          "radio_group = {:?}",
          self.radio_group_selected
        )))
        .child(div().text_sm().child("Radio Group (tree)"))
        .child(
          div().w(px(360.)).child(
            RadioGroup::new("demo-radio-tree")
              .option(
                RadioOption::new("frontend", "Frontend")
                  .child(RadioOption::new("react", "React"))
                  .child(RadioOption::new("vue", "Vue")),
              )
              .option(
                RadioOption::new("backend", "Backend")
                  .child(RadioOption::new("rust", "Rust"))
                  .child(RadioOption::new("node", "Node")),
              )
              .selected(self.radio_tree_selected.clone())
              .on_change(cx.listener(|this, selected: &SharedString, _, cx| {
                this.radio_tree_selected = Some(selected.clone());
                cx.notify();
              })),
          ),
        )
        .child(Label::new(format!(
          "radio_tree = {:?}",
          self.radio_tree_selected
        )))
        .child(
          h_flex()
            .items_center()
            .gap_3()
            .child(Slider::new(&self.slider_state))
            .child(Label::new(format!("slider = {:.1}", slider_value))),
        )
        .child(
          h_flex()
            .items_center()
            .gap_3()
            .child(
              Button::new("notify-info")
                .label("Info")
                .on_click(cx.listener(|this, _, window, cx| {
                  this.notification_state.update(cx, |state, cx| {
                    state.push(
                      Notification::new()
                        .with_type(NotificationType::Info)
                        .key("save-draft")
                        .title("Info")
                        .message("Saved draft successfully.")
                        .action("Undo", |_, _| {}),
                      window,
                      cx,
                    );
                  });
                })),
            )
            .child(
              Button::new("notify-success")
                .success()
                .label("Success")
                .on_click(cx.listener(|this, _, window, cx| {
                  this.notification_state.update(cx, |state, cx| {
                    state.push(
                      Notification::success("Build completed").title("Success"),
                      window,
                      cx,
                    );
                  });
                })),
            )
            .child(
              Button::new("notify-warning")
                .label("Warning")
                .on_click(cx.listener(|this, _, window, cx| {
                  this.notification_state.update(cx, |state, cx| {
                    state.push(
                      Notification::warning("Low disk space").title("Warning"),
                      window,
                      cx,
                    );
                  });
                })),
            )
            .child(
              Button::new("notify-error")
                .danger()
                .label("Error")
                .on_click(cx.listener(|this, _, window, cx| {
                  this.notification_state.update(cx, |state, cx| {
                    state.push(
                      Notification::error("Upload failed")
                        .title("Error")
                        .autohide(false),
                      window,
                      cx,
                    );
                  });
                })),
            )
            .child(
              Link::new("demo-link")
                .on_click(cx.listener(|this, _, _, cx| {
                  this.link_clicks += 1;
                  cx.notify();
                }))
                .child("Click me"),
            )
            .child(Label::new(format!("link_clicks = {}", self.link_clicks))),
        )
        .child(Divider::horizontal_dashed().label("basic migrated"))
        .child(
          h_flex()
            .items_center()
            .gap_4()
            .child(
              Badge::new()
                .count(12)
                .child(div().px_2().py_1().child("Inbox")),
            )
            .child(
              Badge::new()
                .dot()
                .child(div().px_2().py_1().child("Status")),
            )
            .child(
              Badge::new()
                .icon(woocraft::IconName::Checkmark)
                .child(div().px_2().py_1().child("Done")),
            )
            .child(Spinner::new())
            .child(Label::new("Loading...")),
        )
        .child(
          h_flex()
            .items_center()
            .gap_4()
            .child(
              Switch::new("demo-switch")
                .checked(self.switched)
                .label("Airplane mode")
                .on_click(cx.listener(|this, checked, _, cx| {
                  this.switched = *checked;
                  cx.notify();
                })),
            )
            .child(Tag::primary().child("Primary"))
            .child(Tag::success().outline().child("Success"))
            .child(Tag::info().child("Info"))
            .child(Tag::warning().rounded_full().child("Rounded Full"))
            .child(
              div().w(px(360.)).child(
                Progress::new()
                  .label("[registry] Indexing packages…")
                  .color(cx.theme().primary)
                  .value(slider_value),
              ),
            )
            .child(
              ProgressCircle::new()
                .value(slider_value)
                .color(cx.theme().primary),
            ),
        ),
    )
  }

  fn render_avatars(&self) -> impl IntoElement {
    v_flex().gap_4().child(
      v_flex()
        .gap_3()
        .child(div().text_sm().child("Avatar"))
        .child(
          h_flex()
            .items_center()
            .gap_4()
            .child(Avatar::new().name("John Doe").small())
            .child(Avatar::new().name("Jane Smith").medium())
            .child(Avatar::new().name("Bob Wilson").large()),
        )
        .child(
          h_flex()
            .items_center()
            .gap_4()
            .child(Avatar::new().name("Alice").small())
            .child(Avatar::new().name("Charlie").medium())
            .child(Avatar::new().name("Eve").large()),
        )
        .child(div().text_sm().child("Avatar · image"))
        .child(
          h_flex()
            .items_center()
            .gap_4()
            .child(
              Avatar::new()
                .name("Ada Lovelace")
                .src("external/ada.jpg")
                .small(),
            )
            .child(
              Avatar::new()
                .name("Grace Hopper")
                .src("external/grace.jpg")
                .medium(),
            )
            .child(
              Avatar::new()
                .name("Katherine Johnson")
                .src("external/katherine.jpg")
                .large(),
            )
            // A path the example's asset source does not serve: the image
            // fails to load and the tile falls back to the initials.
            .child(
              Avatar::new()
                .name("Missing Photo")
                .src("external/missing.jpg")
                .medium(),
            ),
        )
        .child(div().text_sm().child("AvatarGroup"))
        .child(
          h_flex().items_center().gap_4().child(
            AvatarGroup::new()
              .id("avatar-group-photos")
              .child(Avatar::new().name("Ada Lovelace").src("external/ada.jpg"))
              .child(Avatar::new().name("Grace Hopper").src("external/grace.jpg"))
              .child(
                Avatar::new()
                  .name("Katherine Johnson")
                  .src("external/katherine.jpg"),
              )
              .child(Avatar::new())
              .child(Avatar::new().name("David"))
              .medium(),
          ),
        )
        .child(
          h_flex()
            .items_center()
            .gap_4()
            .child(
              AvatarGroup::new()
                .id("avatar-group-small")
                .child(Avatar::new().name("Alice"))
                .child(Avatar::new().name("Bob"))
                .child(Avatar::new())
                .child(Avatar::new().name("David"))
                .small(),
            )
            .child(
              AvatarGroup::new()
                .id("avatar-group-medium")
                .child(Avatar::new().name("Alice"))
                .child(Avatar::new().name("Bob"))
                .child(Avatar::new())
                .child(Avatar::new().name("David"))
                .medium(),
            )
            .child(
              AvatarGroup::new()
                .id("avatar-group-large")
                .child(Avatar::new().name("Alice"))
                .child(Avatar::new().name("Bob"))
                .child(Avatar::new())
                .child(Avatar::new().name("David"))
                .large(),
            ),
        )
        .child(
          h_flex().items_center().gap_4().child(
            AvatarGroup::new()
              .id("avatar-group-ellipsis")
              .child(Avatar::new().name("Alice"))
              .child(Avatar::new().name("Bob"))
              .child(Avatar::new().name("Charlie"))
              .child(Avatar::new().name("David"))
              .child(Avatar::new().name("Eve"))
              .limit(3)
              .ellipsis()
              .medium(),
          ),
        ),
    )
  }

  fn render_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
    let (
      list_selected,
      list_right_clicked,
      list_confirmed,
      list_loading,
      list_page,
      list_total_pages,
    ) = {
      let list_state = self.list_state.read(cx);
      let delegate = list_state.delegate();
      (
        delegate.selected_summary(),
        delegate.right_clicked_summary(),
        delegate.confirmed_summary(),
        delegate.is_loading(),
        delegate.current_page(),
        delegate.total_pages(),
      )
    };

    v_flex().gap_4()
    .child(
      v_flex()
        .gap_3()
        .child(div().text_sm().child("Buttons"))
        .child(
          div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(format!("Last click count: {}", self.button_clicks)),
        )
        .child(div().text_sm().child("Variants"))
        .child(
          h_flex()
            .items_center()
            .gap_3()
            .child(Button::new("btn-default").label("Default").with_default())
            .child(Button::new("btn-down").label("Down").with_default())
            .child(Button::new("btn-link").label("Link").link())
            .child(Button::new("btn-flat").label("Flat").flat())
            .child(
              Button::new("btn-primary")
                .label("Primary")
                .primary()
                .on_click(cx.listener(|this, _, _, cx| {
                  this.button_clicks += 1;
                  cx.notify();
                })),
            )
            .child(Button::new("btn-success").label("Success").success())
            .child(Button::new("btn-warning").label("Warning").warning())
            .child(Button::new("btn-danger").label("Danger").danger())
            .child(Button::new("btn-info").label("Info").info())
            .child(
              Button::new("btn-disabled")
                .label("Disabled")
                .primary()
                .disabled(true),
            ),
        )
        .child(div().text_sm().child("Sizes"))
        .child(
          h_flex()
            .items_end()
            .gap_3()
            .child(Button::new("btn-sm").label("Small").small())
            .child(Button::new("btn-md").label("Medium"))
            .child(Button::new("btn-lg").label("Large").large()),
        )
        .child(div().text_sm().child("States"))
        .child(
          h_flex()
            .items_center()
            .gap_3()
            .child(
              Button::new("btn-outline")
                .label("Outline")
                .with_default()
                .outline(true),
            )
            .child(
              Button::new("btn-selected")
                .label("Selected")
                .with_default()
                .selected(true),
            )
            .child(
              Button::new("btn-loading")
                .label("Loading")
                .primary()
                .loading(true),
            )
            .child(
              Button::new("btn-loading-custom")
                .label("Loading Custom")
                .with_default()
                .loading(true)
                .icon(Icon::new(woocraft::IconName::Search)),
            ),
        )
        .child(div().text_sm().child("Icon"))
        .child(
          h_flex()
            .items_center()
            .gap_3()
            .child(
              Button::new("btn-icon")
                .icon(Icon::new(woocraft::IconName::Settings)),
            )
            .child(
              Button::new("btn-label-icon")
                .icon(Icon::new(woocraft::IconName::SpinnerIos))
                .label("Search"),
            ),
        )
        .child(div().text_sm().child("WidgetGroup (buttons)"))
        .child(
          h_flex()
            .items_center()
            .gap_3()
            .child(
              WidgetGroup::new("demo-widget-group")
                .multiple(true)
                .with_default()
                .child(Button::new("bg-0").label("One").selected(self.button_group_selected.contains(&0)))
                .child(Button::new("bg-1").label("Two").selected(self.button_group_selected.contains(&1)))
                .child(Button::new("bg-2").label("Three").selected(self.button_group_selected.contains(&2)))
                .on_click(cx.listener(|this, selected: &Vec<usize>, _, cx| {
                  this.button_group_selected = selected.clone();
                  cx.notify();
                })),
            )
            .child(Label::new(format!(
              "selected = {:?}",
              self.button_group_selected
            ))),
        )
        .child(div().text_sm().child("WidgetGroup (mixed components)"))
        .child(
          h_flex()
            .items_center()
            .gap_3()
            .child(
              div().w(px(560.)).child(
                WidgetGroup::new("demo-widget-group-mixed")
                  .child(
                      Icon::new(woocraft::IconName::Search)
                  )
                  .child(Input::new(&self.input_state2).cleanable(true))
                  .child(
                    Button::new("wg-run")
                      .icon(Icon::new(woocraft::IconName::Play)))
                  .child(
                    IconLabel::new("wg-status")
                      .icon(Icon::new(woocraft::IconName::Checkmark))
                      .label("Ready"),
                  ),
              ),
            ),
        )
        .child(div().text_sm().child("List (comprehensive)"))
        .child(
          h_flex()
            .items_center()
            .gap_2()
            .child(
              Button::new("list-toggle-search")
                .label(if self.list_searchable {
                  "Search: On"
                } else {
                  "Search: Off"
                })
                .on_click(cx.listener(|this, _, _, cx| {
                  let next = !this.list_searchable;
                  this.list_searchable = next;
                  this.list_state.update(cx, |state, cx| {
                    state.set_searchable(next, cx);
                  });
                })),
            )
            .child(
              Button::new("list-toggle-select")
                .label(if self.list_selectable {
                  "Selectable: On"
                } else {
                  "Selectable: Off"
                })
                .on_click(cx.listener(|this, _, _, cx| {
                  let next = !this.list_selectable;
                  this.list_selectable = next;
                  this.list_state.update(cx, |state, cx| {
                    state.set_selectable(next, cx);
                  });
                })),
            )
            .child(
              Button::new("list-scroll-first")
                .label("Scroll To First")
                .on_click(cx.listener(|this, _, window, cx| {
                  let list_state = this.list_state.clone();
                  cx
                    .spawn_in(window, async move |_, cx| {
                      _ = list_state.update_in(cx, |state, window, cx| {
                        state.scroll_to_item(
                          IndexPath::default(),
                          ScrollStrategy::Top,
                          window,
                          cx,
                        );
                      });
                    })
                    .detach();
                })),
            )
            .child(
              Button::new("list-toggle-loading")
                .label(if list_loading {
                  "Loading: On"
                } else {
                  "Loading: Off"
                })
                .on_click(cx.listener(|this, _, window, cx| {
                  let list_state = this.list_state.clone();
                  cx
                    .spawn_in(window, async move |_, cx| {
                      _ = list_state.update_in(cx, |state, _, cx| {
                        let next = !state.delegate().is_loading();
                        state.delegate_mut().set_loading(next);
                        cx.notify();
                      });
                    })
                    .detach();
                })),
            )
            .child(
              Button::new("list-reset-page")
                .label("Back To Page 1")
                .on_click(cx.listener(|this, _, window, cx| {
                  let list_state = this.list_state.clone();
                  cx
                    .spawn_in(window, async move |_, cx| {
                      _ = list_state.update_in(cx, |state, window, cx| {
                        state.delegate_mut().set_current_page(1);
                        state.scroll_to_item(IndexPath::default(), ScrollStrategy::Top, window, cx);
                        cx.notify();
                      });
                    })
                    .detach();
                })),
            ),
        )
        .child(
          div()
            .h(px(320.))
            .w(px(640.))
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius_container)
            .child(
              List::new(&self.list_state)
                .search_placeholder("Search title, subtitle, or tag")
                .scrollbar_visible(true),
            ),
        )
        .child(
          Pagination::new("controls-list-pagination")
            .current_page(list_page)
            .total_pages(list_total_pages)
            .visible_pages(7)
            .on_click(cx.listener(|this, page, _, cx| {
              this.list_state.update(cx, |state, cx| {
                state.delegate_mut().set_current_page(*page);
                cx.notify();
              });
            })),
        )
        .child(div().text_sm().child("List item loading"))
        .child(
          h_flex()
            .items_center()
            .gap_2()
            .child(
              Button::new("controls-load-item-1")
                .label("Toggle Item 1")
                .small()
                .on_click(cx.listener(|this, _, _, cx| {
                  this.loading_items[0] = !this.loading_items[0];
                  cx.notify();
                })),
            )
            .child(
              Button::new("controls-load-item-2")
                .label("Toggle Item 2")
                .small()
                .on_click(cx.listener(|this, _, _, cx| {
                  this.loading_items[1] = !this.loading_items[1];
                  cx.notify();
                })),
            )
            .child(
              Button::new("controls-load-all")
                .label("Load All")
                .small()
                .on_click(cx.listener(|this, _, _, cx| {
                  this.loading_items = [true; 3];
                  cx.notify();
                })),
            )
            .child(
              Button::new("controls-clear-loading")
                .label("Clear Loading")
                .small()
                .on_click(cx.listener(|this, _, _, cx| {
                  this.loading_items = [false; 3];
                  cx.notify();
                })),
            ),
        )
        .child(
          v_flex().gap_1().children((0..3).map(|ix| {
            let label: &'static str = ["Item 1", "Item 2", "Item 3"][ix];
            ListItem::new(("controls-loading-item", ix))
              .loading(self.loading_items[ix])
              .child(label)
              .menu(move |menu, _, _| {
                menu
                  .item(PopupMenuItem::label(label))
                  .separator()
                  .item(PopupMenuItem::new("Action 1"))
                  .item(PopupMenuItem::new("Action 2"))
              })
              .at_pointer()
          })),
        )
        .child(
          Label::new("List state").secondary(format!(
            "selected={}, right_clicked={}, confirmed={}, loading={}, searchable={}, selectable={}, page={}/{}",
            list_selected,
            list_right_clicked,
            list_confirmed,
            list_loading,
            self.list_searchable,
            self.list_selectable,
            list_page,
            list_total_pages
          )),
        )
    )
  }

  fn render_color_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
    let value = self.color_picker_state.read(cx).value();

    v_flex().gap_3().child(
      v_flex()
        .gap_3()
        .child(div().text_sm().child("ColorPicker (HCT)"))
        .child(
          div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("Supports drag and manual hex input."),
        )
        .child(
          h_flex()
            .items_start()
            .gap_4()
            .child(
              ColorPicker::new(&self.color_picker_state)
                .medium()
                .w(px(320.)),
            )
            .child(
              v_flex()
                .gap_1()
                .child(div().text_sm().child(format!("HEX: {}", value.rgba_hex)))
                .child(div().text_sm().child(format!(
                  "RGBA: r={:.3}, g={:.3}, b={:.3}, a={:.3}",
                  value.rgba.r, value.rgba.g, value.rgba.b, value.rgba.a
                )))
                .child(div().text_sm().child(format!(
                  "HCT: h={:.1}, c={:.1}, tone={:.1}, a={:.3}",
                  value.hct.hue, value.hct.chroma, value.hct.tone, value.hct.alpha
                )))
                .child(div().text_sm().child(format!(
                  "HSLA: h={:.1}, s={:.3}, l={:.3}, a={:.3}",
                  value.hsla.hue, value.hsla.saturation, value.hsla.lightness, value.hsla.alpha
                ))),
            ),
        ),
    )
  }

  fn render_resizable(&self, cx: &mut Context<Self>) -> impl IntoElement {
    v_flex().gap_3().child(
      v_flex()
        .gap_3()
        .child(div().text_sm().child("Resizable"))
        .child(
          div()
            .h(px(320.))
            .w_full()
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius_container)
            .overflow_hidden()
            .child(
              v_resizable("controls-resizable-root")
                .on_resize(|state, _, cx| {
                  println!("resized: {:?}", state.read(cx).sizes());
                })
                .child(
                  h_resizable("controls-resizable-top")
                    .child(
                      resizable_panel()
                        .size(px(180.))
                        .size_range(px(120.)..px(360.))
                        .child(resizable_panel_box("Left (120..360)")),
                    )
                    .child(resizable_panel_box("Center (Grow)"))
                    .child(
                      resizable_panel()
                        .size(px(240.))
                        .size_range(px(160.)..Pixels::MAX)
                        .child(resizable_panel_box("Right (>=160)")),
                    ),
                )
                .child(resizable_panel_box("Middle"))
                .child(
                  resizable_panel()
                    .size(px(80.))
                    .size_range(px(80.)..Pixels::MAX)
                    .child(resizable_panel_box("Bottom (>=80)")),
                ),
            ),
        )
        .child(
          div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("Drag separators between panels to resize."),
        ),
    )
  }

  fn render_pagination(&self, cx: &mut Context<Self>) -> impl IntoElement {
    let total_pages = 18;
    v_flex().gap_3().child(
      v_flex()
        .gap_3()
        .child(div().text_sm().child("Pagination"))
        .child(Label::new("Current Page").secondary(format!("{}/{}", self.page, total_pages)))
        .child(
          div().child(
            Pagination::new("controls-pagination-default")
              .current_page(self.page)
              .total_pages(total_pages)
              .visible_pages(7)
              .on_click(cx.listener(|this, page, _, cx| {
                this.page = *page;
                cx.notify();
              })),
          ),
        )
        .child(div().text_sm().child("Compact"))
        .child(
          div().child(
            Pagination::new("controls-pagination-compact")
              .compact()
              .current_page(self.page)
              .total_pages(total_pages)
              .on_click(cx.listener(|this, page, _, cx| {
                this.page = *page;
                cx.notify();
              })),
          ),
        )
        .child(
          h_flex()
            .gap_3()
            .child(
              Button::new("controls-page-prev")
                .label("Prev")
                .flat()
                .small()
                .on_click(cx.listener(|this, _, _, cx| {
                  this.page = this.page.saturating_sub(1).max(1);
                  cx.notify();
                })),
            )
            .child(
              Button::new("controls-page-next")
                .label("Next")
                .flat()
                .small()
                .on_click(cx.listener(move |this, _, _, cx| {
                  this.page = (this.page + 1).min(total_pages);
                  cx.notify();
                })),
            ),
        ),
    )
  }

  fn render_time_components(&self, cx: &mut Context<Self>) -> impl IntoElement {
    let calendar_single_value = self.calendar_single_state.read(cx).date();
    let calendar_range_value = self.calendar_range_state.read(cx).date();
    let calendar_limited_value = self.calendar_limited_state.read(cx).date();
    let date_picker_single_value = self.date_picker_single_state.read(cx).date();
    let date_picker_range_value = self.date_picker_range_state.read(cx).date();
    let date_picker_minimal_value = self.date_picker_minimal_state.read(cx).date();
    let date_picker_disabled_value = self.date_picker_disabled_state.read(cx).date();
    let today = ZonedDateTime::now().date();
    let month_start = today.first_of_month();
    let range_presets = vec![
      DateRangePreset::single("Today", today),
      DateRangePreset::range(
        "Next 7 Days",
        today,
        today.checked_add(7.days()).expect("valid range end"),
      ),
      DateRangePreset::range("This Month", month_start, month_end(today)),
    ];

    v_flex().gap_4().child(
      v_flex()
        .gap_3()
        .child(
          div()
            .text_sm()
            .font_semibold()
            .child("Calendar (single, range, multi-month, matcher constraints)"),
        )
        .child(
          h_flex()
            .items_start()
            .gap_4()
            .child(
              v_flex()
                .gap_2()
                .child(div().text_sm().child("Single Date"))
                .child(Calendar::new(&self.calendar_single_state))
                .child(Label::new("selected").secondary(calendar_single_value.to_string())),
            )
            .child(
              v_flex()
                .gap_2()
                .child(div().text_sm().child("Range + 2 Months"))
                .child(Calendar::new(&self.calendar_range_state).number_of_months(2))
                .child(Label::new("selected").secondary(calendar_range_value.to_string())),
            ),
        )
        .child(
          v_flex()
            .gap_2()
            .items_start()
            .child(
              div()
                .text_sm()
                .child("Disabled Weekend + Day 13 + Out of 120-Day Window"),
            )
            .child(Calendar::new(&self.calendar_limited_state).number_of_months(2))
            .child(Label::new("selected").secondary(calendar_limited_value.to_string())),
        )
        .child(
          div()
            .text_sm()
            .font_semibold()
            .child("DatePicker (cleanable, range presets, appearance, disabled)"),
        )
        .child(
          h_flex()
            .items_center()
            .gap_3()
            .child(
              div().w(px(230.)).child(
                DatePicker::new(&self.date_picker_single_state)
                  .small()
                  .cleanable(true)
                  .placeholder("Pick a weekday"),
              ),
            )
            .child(
              div().w(px(380.)).child(
                DatePicker::new(&self.date_picker_range_state)
                  .cleanable(true)
                  .number_of_months(2)
                  .presets(range_presets.clone()),
              ),
            ),
        )
        .child(
          h_flex()
            .items_center()
            .gap_3()
            .child(
              div().w(px(260.)).child(
                DatePicker::new(&self.date_picker_minimal_state)
                  .appearance(false)
                  .cleanable(true)
                  .placeholder("Minimal picker"),
              ),
            )
            .child(
              div().w(px(260.)).child(
                DatePicker::new(&self.date_picker_disabled_state)
                  .disabled(true)
                  .placeholder("Disabled picker"),
              ),
            ),
        )
        .child(Label::new("DatePicker state").secondary(format!(
          "single={}, range={}, minimal={}, disabled={}",
          date_picker_single_value,
          date_picker_range_value,
          date_picker_minimal_value,
          date_picker_disabled_value
        ))),
    )
  }

  fn render_summary(&self, cx: &mut Context<Self>) -> impl IntoElement {
    let slider_value = self.slider_state.read(cx).value().end();

    v_flex()
    .child(
      div()
        .border_t_1()
        .border_color(cx.theme().border)
        .pt_3()
        .child(Label::new("Summary").secondary(format!(
          "checked={}, switched={}, slider={:.1}, link_clicks={}, breadcrumb_last={}, popover_open={}, button_group={:?}, toggle={}, toggle_group={:?}",
          self.checked,
          self.switched,
          slider_value,
          self.link_clicks,
          self.breadcrumb_last,
          self.popover_open,
          self.button_group_selected,
          self.toggle_checked,
          self.toggle_group_checks
        ))),
    )
  }
}

/// Teach the gpui inspector how to draw the element states it collects.
///
/// `toggle_inspector` alone only shows an empty panel: the inspector knows
/// nothing about a `Div` until a renderer is registered for it, and the panel
/// itself is drawn by the callback below.
#[cfg(debug_assertions)]
fn setup_inspector_renderer(cx: &mut App) {
  cx.register_inspector_element::<gpui::DivInspectorState, _, _>(|_window, _app| {
    |_id, state, _window, cx| {
      v_flex()
        .gap_1()
        .p_2()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().child("Div"))
        .child(
          div()
            .text_color(cx.theme().muted_foreground)
            .child(format!("bounds: {:?}", state.bounds)),
        )
        .child(
          div()
            .text_color(cx.theme().muted_foreground)
            .child(format!("content_size: {:?}", state.content_size)),
        )
    }
  });

  cx.set_inspector_renderer(Box::new(|inspector, window, cx| {
    let active_element = inspector
      .active_element_id()
      .map(|id| format!("{id:?}"))
      .unwrap_or_else(|| "no element selected".to_string());
    let mode = if inspector.is_picking() {
      "picking"
    } else {
      "locked"
    };
    let inspector_states = inspector.render_inspector_states(window, cx);

    let state_view = if inspector_states.is_empty() {
      div()
        .text_color(cx.theme().muted_foreground)
        .child("Hover any element to inspect its state.")
        .into_any_element()
    } else {
      v_flex()
        .gap_2()
        .children(inspector_states)
        .into_any_element()
    };

    v_flex()
      .size_full()
      .min_w_0()
      .bg(cx.theme().background)
      .text_color(cx.theme().foreground)
      .border_l_1()
      .border_color(cx.theme().border)
      .p_2()
      .gap_2()
      .child(div().font_semibold().child("GPUI Inspector"))
      .child(
        div()
          .text_color(cx.theme().muted_foreground)
          .child(format!("Mode: {}", mode)),
      )
      .child(
        div()
          .text_color(cx.theme().muted_foreground)
          .child("Active element:"),
      )
      .child(div().min_w_0().truncate().child(active_element))
      .child(
        Scroll::vertical()
          .min_w_0()
          .flex_1()
          .min_h_0()
          .child(state_view),
      )
      .into_any_element()
  }));
}

fn main() {
  let assets = woocraft::CombinedSource::new()
    .with(woocraft::Assets)
    .with(support::ExampleAssets);

  gpui_platform::application()
    .with_assets(assets)
    .run(|cx: &mut App| {
      init(cx).expect("failed to initialize woocraft");
      cx.activate(true);
      woocraft::register_icon("external-star", "external/star.svg");
      #[cfg(debug_assertions)]
      setup_inspector_renderer(cx);
      cx.set_menus(vec![
        Menu {
          name: "File".into(),
          disabled: false,
          items: Vec::new(),
        },
        Menu {
          name: "Edit".into(),
          disabled: false,
          items: Vec::new(),
        },
        Menu {
          name: "View".into(),
          disabled: false,
          items: Vec::new(),
        },
      ]);

      cx.spawn(async move |cx| {
        let window = cx
          .open_window(TitleBar::window_options(), ControlsWindow::view)
          .await
          .expect("open controls demo window failed");

        window
          .update(cx, |_, window, _| {
            window.activate_window();
            window.set_window_title("Woocraft Controls Example");
          })
          .expect("update controls demo window failed");
      })
      .detach();
    });
}
