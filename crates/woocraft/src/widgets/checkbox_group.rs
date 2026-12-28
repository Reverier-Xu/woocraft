//! CheckboxGroup component for grouped and nested (tree) multi-selection.
//!
//! CheckboxGroup renders a set of [`Checkbox`] options in a flat list or a
//! nested tree. Selection state is controlled by the caller: the group only
//! owns presentation, and reports user intent through
//! [`CheckboxGroup::on_change`].
//!
//! # Tree semantics
//!
//! Only leaf options hold state. A parent checkbox is fully checked when all
//! of its descendants are checked, and indeterminate when some but not all
//! are. Toggling a parent checks or unchecks only its enabled leaves.
//! The `on_change` payload always lists selected leaf values in tree order.
//!
//! # Example
//! ```no_run
//! use gpui::SharedString;
//! use woocraft::{CheckboxGroup, CheckboxOption};
//!
//! let _ = CheckboxGroup::new("frameworks")
//!   .option(
//!     CheckboxOption::new("frontend", "Frontend")
//!       .child(CheckboxOption::new("react", "React"))
//!       .child(CheckboxOption::new("vue", "Vue")),
//!   )
//!   .option(CheckboxOption::new("cli", "CLI Tools"))
//!   .selected(vec!["react".into()])
//!   .on_change(|selected: &Vec<SharedString>, _window, _cx| {
//!     // Handle new selection.
//!   });
//! ```

use std::rc::Rc;

use gpui::{
  AnyElement, App, Axis, ElementId, IntoElement, ParentElement, RenderOnce, SharedString,
  StyleRefinement, Window, prelude::FluentBuilder as _,
};

use super::selection_tree::{OptionNode, OptionTree, SubtreeSelection, option_group, tree_leaves};
use crate::{Checkbox, Disableable, Sizable, Size, StyledExt};

type CheckboxGroupChangeHandler = Rc<dyn Fn(&Vec<SharedString>, &mut Window, &mut App) + 'static>;

/// A single option (node) in a [`CheckboxGroup`].
///
/// An option without children is a leaf and holds selection state. An option
/// with children is a tree node whose state is derived from its descendants.
#[derive(Clone, Debug)]
pub struct CheckboxOption {
  value: SharedString,
  label: SharedString,
  disabled: bool,
  children: Vec<Self>,
}

impl CheckboxOption {
  /// Create a new option with a value and display label.
  ///
  /// Leaf values must be unique within the group. Branch values identify
  /// branches among their siblings for focus and animation state.
  pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
    Self {
      value: value.into(),
      label: label.into(),
      disabled: false,
      children: Vec::new(),
    }
  }

  /// Disable this option (and, for a node, its subtree).
  pub fn disabled(mut self, disabled: bool) -> Self {
    self.disabled = disabled;
    self
  }

  /// Append a nested child option, making this option a tree node.
  pub fn child(mut self, child: Self) -> Self {
    self.children.push(child);
    self
  }

  /// Append multiple nested child options.
  pub fn children(mut self, children: impl IntoIterator<Item = Self>) -> Self {
    self.children.extend(children);
    self
  }
}

impl OptionNode for CheckboxOption {
  fn value(&self) -> &SharedString {
    &self.value
  }

  fn is_disabled(&self) -> bool {
    self.disabled
  }

  fn child_options(&self) -> &[Self] {
    &self.children
  }
}

/// Apply a toggle of `leaves` to `selected` and return the new selection in
/// tree order (values outside the tree are preserved at the tail).
fn apply_toggle(
  options: &[CheckboxOption], selected: &[SharedString], leaves: &[SharedString], next: bool,
) -> Vec<SharedString> {
  let all_leaves = tree_leaves(options);
  let mut next_selected = Vec::new();
  for leaf in &all_leaves {
    let is_on = if leaves.contains(leaf) {
      next
    } else {
      selected.contains(leaf)
    };
    if is_on {
      next_selected.push(leaf.clone());
    }
  }
  next_selected.extend(
    selected
      .iter()
      .filter(|value| !all_leaves.contains(value))
      .cloned(),
  );
  next_selected
}

#[derive(IntoElement)]
/// Group of checkboxes with flat or nested (tree) layout.
///
/// CheckboxGroup is a controlled component: it renders `selected` and reports
/// changes through [`CheckboxGroup::on_change`]. In a tree, toggling a parent
/// toggles only enabled leaves. Only selected leaf values are reported, in
/// tree order.
pub struct CheckboxGroup {
  name: SharedString,
  style: StyleRefinement,
  options: Vec<CheckboxOption>,
  selected: Vec<SharedString>,
  layout: Axis,
  disabled: bool,
  size: Size,
  on_change: Option<CheckboxGroupChangeHandler>,
}

impl CheckboxGroup {
  /// Create a new group with the given name.
  ///
  /// The name must be unique within the window; it namespaces the focus IDs
  /// of the rendered checkboxes.
  pub fn new(name: impl Into<SharedString>) -> Self {
    Self {
      name: name.into(),
      style: StyleRefinement::default(),
      options: Vec::new(),
      selected: Vec::new(),
      layout: Axis::Vertical,
      disabled: false,
      size: Size::default(),
      on_change: None,
    }
  }

  /// Append an option to the group.
  pub fn option(mut self, option: CheckboxOption) -> Self {
    self.options.push(option);
    self
  }

  /// Append multiple options to the group.
  pub fn options(mut self, options: impl IntoIterator<Item = CheckboxOption>) -> Self {
    self.options.extend(options);
    self
  }

  /// Set the selected leaf values (default: empty).
  pub fn selected(mut self, selected: Vec<SharedString>) -> Self {
    self.selected = selected;
    self
  }

  /// Set the top-level layout axis (default: vertical). Nested tree levels
  /// are always vertical.
  pub fn layout(mut self, layout: Axis) -> Self {
    self.layout = layout;
    self
  }

  /// Lay the top-level options out horizontally.
  pub fn horizontal(self) -> Self {
    self.layout(Axis::Horizontal)
  }

  /// Attach a change handler.
  ///
  /// The handler receives the new selection (leaf values in tree order) after
  /// the user toggles any checkbox in the group.
  pub fn on_change(
    mut self, handler: impl Fn(&Vec<SharedString>, &mut Window, &mut App) + 'static,
  ) -> Self {
    self.on_change = Some(Rc::new(handler));
    self
  }

  fn render_option(
    &self, option: &CheckboxOption, id: ElementId, enabled: &[SharedString],
  ) -> AnyElement {
    let selection = SubtreeSelection::of(option, &self.selected);
    let disabled = enabled.is_empty();

    Checkbox::new(id)
      .checked(selection.all_selected())
      .indeterminate(selection.some_selected())
      .disabled(disabled)
      .with_size(self.size)
      .label(option.label.clone())
      .when_some(
        self.on_change.clone().filter(|_| !disabled),
        |checkbox, on_change| {
          let options = self.options.clone();
          let selected = self.selected.clone();
          // A disabled unchecked leaf can keep the parent indeterminate
          // even when every actionable leaf is already selected.
          let leaves = enabled.to_vec();
          let next = !leaves.iter().all(|value| selected.contains(value));
          checkbox.on_click(move |_, window, cx| {
            let next_selected = apply_toggle(&options, &selected, &leaves, next);
            on_change(&next_selected, window, cx);
          })
        },
      )
      .into_any_element()
  }
}

impl_disableable!(CheckboxGroup);
impl_sizable!(CheckboxGroup);
impl_styled!(CheckboxGroup);

impl RenderOnce for CheckboxGroup {
  fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
    let tree = OptionTree::new(self.name.clone(), self.size, cx);
    option_group(self.layout, self.size)
      .children(
        tree.render(&self.options, self.disabled, |option, id, enabled| {
          self.render_option(option, id, enabled)
        }),
      )
      .refine_style(&self.style)
  }
}
