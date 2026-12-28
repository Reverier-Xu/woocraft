//! Private option-tree helpers shared by [`CheckboxGroup`](crate::CheckboxGroup)
//! and [`RadioGroup`](crate::RadioGroup).
//!
//! Both groups render the same tree of options and derive each node's
//! presentation from the leaves it contains. Traversal, state derivation,
//! focus-id assignment and nested layout live here so the groups only differ in
//! the leaf widget they render and the payload they report.

use std::sync::Arc;

use gpui::{
  AnyElement, App, Axis, Div, ElementId, IntoElement, ParentElement, SharedString, Styled,
};

use crate::{ActiveTheme, Size, h_flex, v_flex};

/// A node of an option tree, implemented by
/// [`CheckboxOption`](crate::CheckboxOption) and
/// [`RadioOption`](crate::RadioOption).
pub(super) trait OptionNode {
  /// The option's stable value.
  fn value(&self) -> &SharedString;

  /// Whether this node disables its entire subtree.
  fn is_disabled(&self) -> bool;

  /// The nested child options; empty for a leaf.
  fn child_options(&self) -> &[Self]
  where
    Self: Sized;
}

/// How the leaves of an option subtree relate to the current selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SubtreeSelection {
  /// No leaf of the subtree is selected.
  None,
  /// Some, but not all, leaves of the subtree are selected.
  Partial,
  /// Every leaf of the subtree is selected.
  All,
}

impl SubtreeSelection {
  /// Derive the selection state of `option`'s subtree.
  ///
  /// Only leaves hold state, so a node derives its state from its descendants.
  pub(super) fn of<N: OptionNode>(option: &N, selected: &[SharedString]) -> Self {
    let (leaves, selected_leaves) = count_selected_leaves(option, selected);
    if selected_leaves == 0 {
      Self::None
    } else if selected_leaves == leaves {
      Self::All
    } else {
      Self::Partial
    }
  }

  /// Whether a checkbox node shows as fully checked.
  pub(super) fn all_selected(self) -> bool {
    matches!(self, Self::All)
  }

  /// Whether a checkbox node shows as indeterminate.
  pub(super) fn some_selected(self) -> bool {
    matches!(self, Self::Partial)
  }

  /// Whether a radio node shows as checked, i.e. the selected leaf lies
  /// anywhere in its subtree.
  pub(super) fn any_selected(self) -> bool {
    !matches!(self, Self::None)
  }
}

/// Count the leaves of `option`'s subtree and how many of them are selected.
fn count_selected_leaves<N: OptionNode>(option: &N, selected: &[SharedString]) -> (usize, usize) {
  if option.child_options().is_empty() {
    return (1, usize::from(selected.contains(option.value())));
  }
  let mut leaves = 0;
  let mut selected_leaves = 0;
  for child in option.child_options() {
    let (child_leaves, child_selected_leaves) = count_selected_leaves(child, selected);
    leaves += child_leaves;
    selected_leaves += child_selected_leaves;
  }
  (leaves, selected_leaves)
}

/// Collect every leaf, including disabled ones, for ordered selection output.
pub(super) fn tree_leaves<N: OptionNode>(options: &[N]) -> Vec<SharedString> {
  let mut leaves = Vec::new();
  for option in options {
    if option.child_options().is_empty() {
      leaves.push(option.value().clone());
    } else {
      leaves.extend(tree_leaves(option.child_options()));
    }
  }
  leaves
}

/// Leaf identity is group-wide; branch identity follows the path of branch
/// values. Neither depends on the position of a node among its siblings.
pub(super) struct OptionTree<'a> {
  leaf_root: Arc<ElementId>,
  branch_root: Arc<ElementId>,
  size: Size,
  cx: &'a App,
}

impl<'a> OptionTree<'a> {
  pub(super) fn new(name: SharedString, size: Size, cx: &'a App) -> Self {
    let group = Arc::new(ElementId::Name(name));
    Self {
      leaf_root: Arc::new(ElementId::NamedChild(group.clone(), "leaves".into())),
      branch_root: Arc::new(ElementId::NamedChild(group, "branches".into())),
      size,
      cx,
    }
  }

  /// Each node receives only its actionable leaves, in tree order. The node
  /// itself still includes all leaves for deriving the displayed selection.
  pub(super) fn render<N: OptionNode>(
    &self, options: &[N], disabled: bool,
    render_node: impl Fn(&N, ElementId, &[SharedString]) -> AnyElement,
  ) -> Vec<AnyElement> {
    self.render_level(
      options,
      &self.branch_root,
      disabled,
      &mut Vec::new(),
      &render_node,
    )
  }

  fn render_level<N: OptionNode>(
    &self, options: &[N], parent: &Arc<ElementId>, parent_disabled: bool,
    enabled: &mut Vec<SharedString>,
    render_node: &impl Fn(&N, ElementId, &[SharedString]) -> AnyElement,
  ) -> Vec<AnyElement> {
    options
      .iter()
      .map(|option| {
        let disabled = parent_disabled || option.is_disabled();
        let start = enabled.len();
        if option.child_options().is_empty() {
          if !disabled {
            enabled.push(option.value().clone());
          }
          let id = ElementId::NamedChild(self.leaf_root.clone(), option.value().clone());
          return render_node(option, id, &enabled[start..]);
        }

        let id = ElementId::NamedChild(parent.clone(), option.value().clone());
        let children = self.render_level(
          option.child_options(),
          &Arc::new(id.clone()),
          disabled,
          enabled,
          render_node,
        );
        let node = render_node(option, id, &enabled[start..]);
        layout_branch(self.size, self.cx, node, children)
      })
      .collect()
  }
}

pub(super) fn option_group(layout: Axis, size: Size) -> Div {
  match layout {
    Axis::Vertical => v_flex(),
    Axis::Horizontal => h_flex().flex_wrap(),
  }
  .gap(size.em(0.75))
}

/// Nest a branch's children behind an indent guide.
fn layout_branch(size: Size, cx: &App, node: AnyElement, children: Vec<AnyElement>) -> AnyElement {
  v_flex()
    .gap(size.component_gap())
    .child(node)
    .child(
      v_flex()
        .gap(size.component_gap())
        .pl(size.em(1.))
        .ml(size.em(0.25))
        .border_l(size.em(0.125))
        .border_color(cx.theme().border)
        .children(children),
    )
    .into_any_element()
}
