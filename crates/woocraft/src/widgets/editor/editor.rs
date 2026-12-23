use std::rc::Rc;

use gpui::{
  AnyElement, App, Context, DefiniteLength, Entity, Focusable, InteractiveElement, IntoElement,
  MouseButton, ParentElement as _, RenderOnce, StyleRefinement, Styled, Window, div,
  prelude::FluentBuilder as _, relative,
};

use super::state::{CONTEXT, Copy, Cut, InputState, Paste, SelectAll};
use crate::{
  ActiveTheme, IconName, MenuExt, PopupMenu, Sizable, Size, StyleSized as _, StyledExt, t, v_flex,
};

type ContextMenuBuilder =
  Rc<dyn Fn(PopupMenu, &Entity<InputState>, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

/// Editor element bind to an [`InputState`].
#[derive(IntoElement)]
pub struct Editor {
  state: Entity<InputState>,
  style: StyleRefinement,
  size: Size,
  prefix: Option<AnyElement>,
  height: Option<DefiniteLength>,
  appearance: bool,
  disabled: bool,
  bordered: bool,
  focus_bordered: bool,
  tab_index: isize,
  selected: bool,
  context_menu_enabled: bool,
  default_context_menu: bool,
  context_menu_builder: Option<ContextMenuBuilder>,
}

impl_sizable!(Editor);
impl_disableable!(Editor);

impl_selectable!(Editor);

impl Editor {
  /// Create a new [`Editor`] element bind to the [`InputState`].
  pub fn new(state: &Entity<InputState>) -> Self {
    Self {
      state: state.clone(),
      size: Size::default(),
      style: StyleRefinement::default(),
      prefix: None,
      height: None,
      appearance: true,
      disabled: false,
      bordered: true,
      focus_bordered: true,
      tab_index: 0,
      selected: false,
      context_menu_enabled: true,
      default_context_menu: true,
      context_menu_builder: None,
    }
  }

  pub fn prefix(mut self, prefix: impl IntoElement) -> Self {
    self.prefix = Some(prefix.into_any_element());
    self
  }

  /// Set full height of the editor.
  pub fn h_full(mut self) -> Self {
    self.height = Some(relative(1.));
    self
  }

  /// Set height of the editor.
  pub fn h(mut self, height: impl Into<DefiniteLength>) -> Self {
    self.height = Some(height.into());
    self
  }

  /// Set the appearance of the editor, if false the editor will no border,
  /// background.
  pub fn appearance(mut self, appearance: bool) -> Self {
    self.appearance = appearance;
    self
  }

  /// Set the bordered for the editor, default: true
  pub fn bordered(mut self, bordered: bool) -> Self {
    self.bordered = bordered;
    self
  }

  /// Set focus border for the editor, default is true.
  pub fn focus_bordered(mut self, bordered: bool) -> Self {
    self.focus_bordered = bordered;
    self
  }

  /// Set the tab index for the editor, default is 0.
  pub fn tab_index(mut self, index: isize) -> Self {
    self.tab_index = index;
    self
  }

  /// Enable or disable context menu support.
  pub fn context_menu_enabled(mut self, enabled: bool) -> Self {
    self.context_menu_enabled = enabled;
    self
  }

  /// Enable or disable default context menu items.
  ///
  /// Default items: Cut, Copy, Paste, Select All.
  pub fn default_context_menu(mut self, enabled: bool) -> Self {
    self.default_context_menu = enabled;
    self
  }

  /// Extend context menu items using an external builder.
  pub fn context_menu(
    mut self,
    builder: impl Fn(PopupMenu, &Entity<InputState>, &mut Window, &mut Context<PopupMenu>) -> PopupMenu
    + 'static,
  ) -> Self {
    self.context_menu_builder = Some(Rc::new(builder));
    self
  }

  /// The kernel's own chrome: the search panel above the text.
  ///
  /// Call it after `refine_style`, so the panel inherits the refined style.
  fn render_editor(input_state: &Entity<InputState>, state: &InputState) -> impl IntoElement {
    v_flex()
      .size_full()
      .children(state.search_panel.clone())
      .child(div().flex_1().min_h_0().child(input_state.clone()))
  }

  /// Register the text-editing actions of the kernel on an element.
  ///
  /// Both the code editor and the single-line input are the same text kernel
  /// with different chrome, so they share one action table: a chord means the
  /// same thing in either, and there is one place to change it.
  pub(crate) fn bind_text_actions<T: InteractiveElement + gpui::prelude::FluentBuilder>(
    this: T, state: &Entity<InputState>, snapshot: &InputState, window: &mut Window,
  ) -> T {
    this
      .when(!snapshot.disabled, |this| {
        this.on_action(window.listener_for(state, InputState::escape))
      })
      .when(!snapshot.disabled && !snapshot.read_only, |this| {
        this
          .on_action(window.listener_for(state, InputState::backspace))
          .on_action(window.listener_for(state, InputState::delete))
          .on_action(window.listener_for(state, InputState::delete_to_beginning_of_line))
          .on_action(window.listener_for(state, InputState::delete_to_end_of_line))
          .on_action(window.listener_for(state, InputState::delete_previous_word))
          .on_action(window.listener_for(state, InputState::delete_next_word))
          .on_action(window.listener_for(state, InputState::enter))
          .on_action(window.listener_for(state, InputState::paste))
          .on_action(window.listener_for(state, InputState::cut))
          .on_action(window.listener_for(state, InputState::undo))
          .on_action(window.listener_for(state, InputState::redo))
          .when(snapshot.multi_line, |this| {
            this
              .on_action(window.listener_for(state, InputState::indent_inline))
              .on_action(window.listener_for(state, InputState::outdent_inline))
              .on_action(window.listener_for(state, InputState::indent_block))
              .on_action(window.listener_for(state, InputState::outdent_block))
          })
          // Code actions, go-to-definition and the search panel are editor
          // features: a single-line field has no language server and no room
          // for a panel, and registering them there let the chords open an
          // empty menu.
          .when(snapshot.multi_line, |this| {
            this
              .on_action(window.listener_for(state, InputState::on_action_toggle_code_actions))
              .on_action(window.listener_for(state, InputState::on_action_search))
          })
      })
      .on_action(window.listener_for(state, InputState::left))
      .on_action(window.listener_for(state, InputState::right))
      .on_action(window.listener_for(state, InputState::select_left))
      .on_action(window.listener_for(state, InputState::select_right))
      .when(snapshot.multi_line, |this| {
        this
          .on_action(window.listener_for(state, InputState::up))
          .on_action(window.listener_for(state, InputState::down))
          .on_action(window.listener_for(state, InputState::select_up))
          .on_action(window.listener_for(state, InputState::select_down))
          .on_action(window.listener_for(state, InputState::page_up))
          .on_action(window.listener_for(state, InputState::page_down))
          .on_action(window.listener_for(state, InputState::on_action_go_to_definition))
      })
      .on_action(window.listener_for(state, InputState::select_all))
      .on_action(window.listener_for(state, InputState::select_to_start_of_line))
      .on_action(window.listener_for(state, InputState::select_to_end_of_line))
      .on_action(window.listener_for(state, InputState::select_to_previous_word))
      .on_action(window.listener_for(state, InputState::select_to_next_word))
      .on_action(window.listener_for(state, InputState::home))
      .on_action(window.listener_for(state, InputState::end))
      .on_action(window.listener_for(state, InputState::move_to_start))
      .on_action(window.listener_for(state, InputState::move_to_end))
      .on_action(window.listener_for(state, InputState::move_to_previous_word))
      .on_action(window.listener_for(state, InputState::move_to_next_word))
      .on_action(window.listener_for(state, InputState::select_to_start))
      .on_action(window.listener_for(state, InputState::select_to_end))
      .on_action(window.listener_for(state, InputState::show_character_palette))
      .on_action(window.listener_for(state, InputState::copy))
      // Soft wrap is a line-layout choice; a single-line field never wraps.
      // A view that depends on line alignment (the split diff) locks it off.
      .when(snapshot.multi_line && snapshot.soft_wrap_toggle, |this| {
        this.on_action(window.listener_for(state, InputState::on_action_toggle_soft_wrap))
      })
      .on_key_down(window.listener_for(state, InputState::on_key_down))
      .on_mouse_down(
        MouseButton::Left,
        window.listener_for(state, InputState::on_mouse_down),
      )
      .on_mouse_down(
        MouseButton::Right,
        window.listener_for(state, InputState::on_mouse_down),
      )
      .on_mouse_up(
        MouseButton::Left,
        window.listener_for(state, InputState::on_mouse_up),
      )
      .on_mouse_up(
        MouseButton::Right,
        window.listener_for(state, InputState::on_mouse_up),
      )
      .on_mouse_move(window.listener_for(state, InputState::on_mouse_move))
      .on_scroll(window.listener_for(state, InputState::on_scroll))
  }
}

impl_styled!(Editor);

impl RenderOnce for Editor {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    // Write the runtime-updatable fields only when they changed: calling
    // `update` (which notifies the entity) every frame invalidates the
    // retained-render dependency and forces a repaint for no visible change.
    let needs_update = {
      let state = self.state.read(cx);
      state.disabled != self.disabled || state.size != self.size
    };
    if needs_update {
      self.state.update(cx, |state, _| {
        state.disabled = self.disabled;
        state.size = self.size;
      });
    }

    let state = self.state.read(cx);
    let focused = state.focus_handle.is_focused(window) && !state.disabled;
    let gap_x = self.size.component_gap();

    let bg = if state.disabled {
      crate::disabled_surface(cx.theme())
    } else if state.language.is_some() {
      cx.theme().editor_background
    } else {
      cx.theme().background
    };

    let prefix = self.prefix;

    let input = div()
      .id(("input", self.state.entity_id()))
      .flex()
      .key_context(CONTEXT)
      .track_focus(&state.focus_handle.clone())
      .tab_index(self.tab_index)
      .map(|this| Self::bind_text_actions(this, &self.state, state, window))
      .size_full()
      .line_height(self.size.text_line_height())
      .component_h(self.size)
      .text_size(self.size.text_size())
      .cursor_text()
      .items_center()
      .h_auto()
      .when_some(self.height, |this, height| this.h(height))
      .when(self.appearance, |this| {
        this
          .bg(bg)
          .rounded(self.size.component_radius())
          .when(self.bordered, |this| {
            this
              .border_color(cx.theme().input)
              .border(self.size.component_border())
              .when(focused && self.focus_bordered, |this| {
                this.border_color(cx.theme().focus_ring)
              })
          })
      })
      .items_center()
      .gap(gap_x)
      .refine_style(&self.style)
      .children(prefix)
      .map(|this| this.child(Self::render_editor(&self.state, state)));

    if !self.context_menu_enabled {
      return input.into_any_element();
    }

    let input_state = self.state.clone();
    let default_context_menu = self.default_context_menu;
    let context_menu_builder = self.context_menu_builder.clone();

    input
      .menu(move |menu, window, cx| {
        let (is_writable, has_selection, has_paste, focus_handle, suppress_editor_menu) = {
          let state = input_state.read(cx);
          let suppress_editor_menu = state
            .search_panel
            .as_ref()
            .is_some_and(|panel| panel.focus_handle(cx).contains_focused(window, cx));
          (
            !state.disabled && !state.read_only,
            !state.selected_range.is_empty(),
            !state.disabled && !state.read_only && cx.read_from_clipboard().is_some(),
            state.focus_handle.clone(),
            suppress_editor_menu,
          )
        };

        let mut menu = menu.with_size(self.size).action_context(focus_handle);

        if suppress_editor_menu {
          return menu;
        }

        input_state.update(cx, |state, _| {
          state.shared_context_menu_open = true;
        });

        if default_context_menu {
          menu = menu
            .menu_with_icon_and_disabled(
              t!("editor.context_menu.cut"),
              IconName::Cut,
              Box::new(Cut),
              !(is_writable && has_selection),
            )
            .menu_with_icon_and_disabled(
              t!("editor.context_menu.copy"),
              IconName::Copy,
              Box::new(Copy),
              !has_selection,
            )
            .menu_with_icon_and_disabled(
              t!("editor.context_menu.paste"),
              IconName::ClipboardPaste,
              Box::new(Paste),
              !has_paste,
            )
            .separator()
            .menu_with_icon(
              t!("editor.context_menu.select_all"),
              IconName::SelectAllOn,
              Box::new(SelectAll),
            );
        }

        if let Some(builder) = context_menu_builder.as_ref() {
          menu = builder(menu, &input_state, window, cx);
        }

        menu = {
          let state = input_state.read(cx);
          state.extend_context_menu_from_backend(menu, &input_state, window)
        };

        menu
      })
      .at_pointer()
      .into_any_element()
  }
}
