use std::{
  cell::RefCell,
  collections::{BTreeSet, HashSet},
  rc::Rc,
};

use gpui::SharedString;

use crate::IconName;

#[derive(Clone, Debug, Default)]
struct TreeItemState {
  expanded: bool,
  disabled: bool,
  loading: bool,
}

/// A tree item with an id, label and nested children.
#[derive(Clone)]
pub struct TreeItem {
  pub id: SharedString,
  pub label: SharedString,
  pub icon: Option<IconName>,
  pub children: Vec<TreeItem>,
  state: Rc<RefCell<TreeItemState>>,
}

/// A flattened entry used by tree-like renderers.
///
/// The entry's item is a shallow copy: it shares expand/disabled/loading
/// state with the model's item but intentionally carries **no children** —
/// a full copy here would deep-clone a whole subtree per entry on every
/// rebuild. Read the complete item (with children) from the tree's roots
/// instead.
#[derive(Clone)]
pub struct TreeEntry {
  item: TreeItem,
  /// Whether the source item has children (entries never carry them).
  is_folder: bool,
  depth: usize,
}

impl TreeEntry {
  /// The entry's item. Shallow: children are absent, while expanded/
  /// disabled/loading state is shared with the model's item.
  #[inline]
  pub fn item(&self) -> &TreeItem {
    &self.item
  }

  #[inline]
  pub fn depth(&self) -> usize {
    self.depth
  }

  #[inline]
  pub fn is_root(&self) -> bool {
    self.depth == 0
  }

  #[inline]
  pub fn is_folder(&self) -> bool {
    self.is_folder
  }

  #[inline]
  pub fn is_expanded(&self) -> bool {
    self.item.is_expanded()
  }

  #[inline]
  pub fn is_disabled(&self) -> bool {
    self.item.is_disabled()
  }

  #[inline]
  pub fn is_loading(&self) -> bool {
    self.item.is_loading()
  }

  #[inline]
  pub fn icon(&self) -> Option<IconName> {
    self.item.icon
  }

  #[inline]
  pub fn icon_or_default(&self) -> IconName {
    self.item.icon.unwrap_or_else(|| {
      if self.is_folder() {
        if self.is_expanded() {
          IconName::FolderOpen
        } else {
          IconName::Folder
        }
      } else {
        IconName::Document
      }
    })
  }
}

impl TreeItem {
  /// Create a tree item.
  ///
  /// `id` should be globally unique in the tree. `label` is display text.
  pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
    Self {
      id: id.into(),
      label: label.into(),
      icon: None,
      children: Vec::new(),
      state: Rc::new(RefCell::new(TreeItemState::default())),
    }
  }

  pub fn icon(mut self, icon: impl Into<IconName>) -> Self {
    self.icon = Some(icon.into());
    self
  }

  pub fn child(mut self, child: TreeItem) -> Self {
    self.children.push(child);
    self
  }

  pub fn children(mut self, children: impl IntoIterator<Item = TreeItem>) -> Self {
    self.children.extend(children);
    self
  }

  pub fn expanded(self, expanded: bool) -> Self {
    self.state.borrow_mut().expanded = expanded;
    self
  }

  pub fn disabled(self, disabled: bool) -> Self {
    self.state.borrow_mut().disabled = disabled;
    self
  }

  pub fn loading(self, loading: bool) -> Self {
    self.state.borrow_mut().loading = loading;
    self
  }

  #[inline]
  pub fn is_folder(&self) -> bool {
    !self.children.is_empty()
  }

  #[inline]
  pub fn is_disabled(&self) -> bool {
    self.state.borrow().disabled
  }

  #[inline]
  pub fn is_loading(&self) -> bool {
    self.state.borrow().loading
  }

  #[inline]
  pub fn is_expanded(&self) -> bool {
    self.state.borrow().expanded
  }

  /// Copy the whole subtree without sharing mutable state between models.
  fn clone_for_model(&self) -> Self {
    Self {
      id: self.id.clone(),
      label: self.label.clone(),
      icon: self.icon,
      children: self.children.iter().map(Self::clone_for_model).collect(),
      state: Rc::new(self.state.as_ref().clone()),
    }
  }

  /// Shallow copy used for flattened [`TreeEntry`] values: clones scalars,
  /// shares the `Rc`-held state, and drops children so a rebuild stays O(1)
  /// per entry instead of deep-cloning subtrees.
  fn clone_for_entry(&self) -> Self {
    Self {
      id: self.id.clone(),
      label: self.label.clone(),
      icon: self.icon,
      children: Vec::new(),
      state: Rc::clone(&self.state),
    }
  }

  fn find_ancestors(&self, target_id: &SharedString) -> Option<Vec<TreeItem>> {
    if self.id == *target_id {
      return Some(vec![]);
    }

    for child in &self.children {
      if let Some(mut path) = child.find_ancestors(target_id) {
        let mut ancestor = self.clone();
        ancestor.children = Vec::new();
        path.push(ancestor);
        return Some(path);
      }
    }

    None
  }

  /// Collect expanded states from this item and all descendants into a map.
  fn collect_expand_state(&self, states: &mut std::collections::HashMap<SharedString, bool>) {
    if !self.children.is_empty() {
      states.insert(self.id.clone(), self.is_expanded());
    }
    for child in &self.children {
      child.collect_expand_state(states);
    }
  }

  /// Apply expand states from a map (by ID). Items not in the map keep their
  /// current state.
  fn apply_expand_state(&self, states: &std::collections::HashMap<SharedString, bool>) {
    if let Some(&expanded) = states.get(&self.id) {
      self.state.borrow_mut().expanded = expanded;
    }
    for child in &self.children {
      child.apply_expand_state(states);
    }
  }
}

/// Tree model for flattening, expansion and selection state.
/// Clones have independent item state and visible entries.
#[derive(Default)]
pub struct TreeModel {
  roots: Vec<TreeItem>,
  entries: Vec<TreeEntry>,
  selected_ix: Option<usize>,
  /// Indices of all selected items (used in multi-select mode).
  selected_indices: BTreeSet<usize>,
  /// Whether multi-selection is enabled.
  multi_selectable: bool,
  /// Precomputed parent index for each entry (O(1) lookup).
  parent_indices: Vec<Option<usize>>,
  /// Precomputed subtree end index (exclusive) for each entry.
  subtree_ends: Vec<usize>,
  /// Precomputed next-sibling flag for each entry.
  has_next_sibling_flags: Vec<bool>,
  /// Flat flags for precomputed ancestor guide lines: for entry `ix`, the
  /// slice `ancestor_guide_flags[ranges[ix].0..ranges[ix].1]` is indexed by
  /// ancestor depth (0 = root level) and tells whether the ancestor at that
  /// depth has a next sibling (so the row must render a vertical
  /// continuation line there). The immediate parent is excluded; its line is
  /// replaced by the row's own branch segment.
  ancestor_guide_flags: Vec<bool>,
  /// Start/end offsets of each entry's slice in `ancestor_guide_flags`.
  ancestor_guide_ranges: Vec<(usize, usize)>,
}

impl Clone for TreeModel {
  fn clone(&self) -> Self {
    let mut model = Self {
      roots: self.roots.iter().map(TreeItem::clone_for_model).collect(),
      multi_selectable: self.multi_selectable,
      ..Self::default()
    };
    // Shared TreeItems may have changed expansion since the source was
    // flattened.
    model.rebuild_entries_with_selection(self.selection_ids());
    model
  }
}

impl TreeModel {
  pub fn new() -> Self {
    Self::default()
  }

  pub fn items(mut self, items: impl Into<Vec<TreeItem>>) -> Self {
    self.set_items(items);
    self
  }

  pub fn set_items(&mut self, items: impl Into<Vec<TreeItem>>) {
    self.roots = items.into();
    self.clear_selection();
    self.rebuild_entries();
  }

  /// Update tree items while preserving expand/collapse state and selection.
  ///
  /// This is the preferred method for hot-reloading scenarios (e.g.,
  /// lazy-loaded file trees). It:
  /// 1. Transfers expand/collapse state from old items to new items by matching
  ///    item IDs.
  /// 2. Preserves single selection by item ID (remaps the index).
  /// 3. Preserves multi-selection by item IDs (remaps indices).
  ///
  /// Items whose IDs don't exist in the old tree keep whatever expand state
  /// they were constructed with.
  pub fn update_items(&mut self, items: impl Into<Vec<TreeItem>>) {
    // Collect expand states from old tree.
    let mut expand_states = std::collections::HashMap::new();
    for root in &self.roots {
      root.collect_expand_state(&mut expand_states);
    }

    // Replace roots and apply preserved expand states.
    self.roots = items.into();
    for root in &self.roots {
      root.apply_expand_state(&expand_states);
    }
    self.rebuild_entries();
  }

  pub fn entries(&self) -> &[TreeEntry] {
    &self.entries
  }

  pub fn len(&self) -> usize {
    self.entries.len()
  }

  pub fn is_empty(&self) -> bool {
    self.entries.is_empty()
  }

  pub fn entry(&self, ix: usize) -> Option<&TreeEntry> {
    self.entries.get(ix)
  }

  pub fn selected_index(&self) -> Option<usize> {
    self.selected_ix
  }

  pub(crate) fn is_selectable(&self, ix: usize) -> bool {
    self.entry(ix).is_some_and(|entry| !entry.is_disabled())
  }

  /// Resolve a stable item ID against the current visible, enabled rows.
  pub(crate) fn selectable_index_by_id(&self, id: &SharedString) -> Option<usize> {
    self
      .entries
      .iter()
      .position(|entry| &entry.item.id == id)
      .filter(|&ix| self.is_selectable(ix))
  }

  /// Replace the selection, ignoring disabled or out-of-bounds indices.
  pub fn set_selected_index(&mut self, ix: Option<usize>) {
    if let Some(ix) = ix {
      self.select_only(ix);
    } else {
      self.clear_selection();
    }
  }

  pub fn set_selected_item(&mut self, item: Option<&TreeItem>) {
    let Some(item) = item else {
      self.clear_selection();
      return;
    };
    let index = |entry: &TreeEntry| entry.item.id == item.id;
    if let Some(ix) = self.entries.iter().position(index) {
      self.select_only(ix);
    } else {
      self.expand_ancestors(item.id.clone());
      self.set_selected_index(self.entries.iter().position(index));
    }
  }

  /// The selected entry's item. Shallow like all flattened entries: it
  /// carries no children — see [`TreeEntry::item`].
  pub fn selected_item(&self) -> Option<&TreeItem> {
    self
      .selected_ix
      .and_then(|ix| self.entries.get(ix).map(|entry| &entry.item))
  }

  pub fn selected_entry(&self) -> Option<&TreeEntry> {
    self.selected_ix.and_then(|ix| self.entries.get(ix))
  }

  // -- Multi-selection -------------------------------------------------------

  /// Whether multi-selection mode is enabled.
  pub fn multi_selectable(&self) -> bool {
    self.multi_selectable
  }

  /// Changing selection mode clears the old selection.
  pub fn set_multi_selectable(&mut self, enabled: bool) {
    if self.multi_selectable != enabled {
      self.multi_selectable = enabled;
      self.clear_selection();
    }
  }

  /// Returns all selected indices (sorted).
  pub fn selected_indices(&self) -> &BTreeSet<usize> {
    &self.selected_indices
  }

  /// Returns whether the given index is selected (multi-select).
  pub fn is_selected(&self, ix: usize) -> bool {
    if self.multi_selectable {
      self.selected_indices.contains(&ix)
    } else {
      self.selected_ix == Some(ix)
    }
  }

  /// Select exactly one index, replacing any multi-selection.
  pub fn select_only(&mut self, ix: usize) {
    if !self.is_selectable(ix) {
      return;
    }
    self.selected_indices.clear();
    if self.multi_selectable {
      self.selected_indices.insert(ix);
    }
    self.selected_ix = Some(ix);
  }

  /// Focus a selected item without discarding the rest of a context selection.
  pub(crate) fn select_for_context_menu(&mut self, ix: usize) {
    if self.is_selected(ix) && self.is_selectable(ix) {
      self.selected_ix = Some(ix);
    } else {
      self.select_only(ix);
    }
  }

  /// Toggle an index in the multi-selection set.
  pub fn toggle_selected(&mut self, ix: usize) {
    if !self.multi_selectable || !self.is_selectable(ix) {
      return;
    }
    if self.selected_indices.remove(&ix) {
      if self.selected_ix == Some(ix) {
        self.selected_ix = self.selected_indices.last().copied();
      }
    } else {
      self.selected_indices.insert(ix);
      self.selected_ix = Some(ix);
    }
  }

  /// Select a contiguous range from the current primary selection to `ix`.
  pub fn select_range_to(&mut self, ix: usize) {
    if !self.multi_selectable || !self.is_selectable(ix) {
      return;
    }
    let anchor = self.selected_ix.unwrap_or(0);
    let (start, end) = if anchor <= ix {
      (anchor, ix)
    } else {
      (ix, anchor)
    };
    for i in start..=end {
      if self.is_selectable(i) {
        self.selected_indices.insert(i);
      }
    }
    self.selected_ix = Some(ix);
  }

  /// Clear all selections (both single and multi).
  pub fn clear_selection(&mut self) {
    self.selected_ix = None;
    self.selected_indices.clear();
  }

  /// Return selected items in multi-select mode. Shallow like all flattened
  /// entries: they carry no children — see [`TreeEntry::item`].
  pub fn selected_items(&self) -> Vec<&TreeItem> {
    self
      .selected_indices
      .iter()
      .filter_map(|&ix| self.entries.get(ix).map(|e| &e.item))
      .collect()
  }

  // -- Expand / Collapse ----------------------------------------------------

  /// Returns the precomputed parent index for an entry (O(1)).
  pub fn parent_index(&self, ix: usize) -> Option<usize> {
    self.parent_indices.get(ix).copied().flatten()
  }

  /// Returns the precomputed subtree end index (exclusive) for an entry (O(1)).
  pub fn subtree_end(&self, ix: usize) -> usize {
    self
      .subtree_ends
      .get(ix)
      .copied()
      .unwrap_or(self.entries.len())
  }

  /// Returns whether an entry has a next sibling (O(1)).
  pub fn has_next_sibling(&self, ix: usize) -> bool {
    self
      .has_next_sibling_flags
      .get(ix)
      .copied()
      .unwrap_or(false)
  }

  /// Returns the precomputed ancestor guide-line flags for an entry,
  /// indexed by ancestor depth (index 0 = ancestor at depth 0). `true`
  /// means the row renders a vertical continuation line at that depth.
  /// Empty when the entry has no ancestors above its parent.
  pub fn ancestor_guides(&self, ix: usize) -> &[bool] {
    let Some(&(start, end)) = self.ancestor_guide_ranges.get(ix) else {
      return &[];
    };
    self.ancestor_guide_flags.get(start..end).unwrap_or(&[])
  }

  pub fn toggle_expand(&mut self, ix: usize) {
    let Some(entry) = self.entries.get_mut(ix) else {
      return;
    };
    if entry.is_disabled() || !entry.is_folder() || entry.is_loading() {
      return;
    }

    let expanded = entry.item.is_expanded();
    entry.item.state.borrow_mut().expanded = !expanded;
    self.rebuild_entries();
  }

  fn expand_ancestors(&mut self, target_id: SharedString) {
    let mut ancestors = Vec::new();
    for item in &self.roots {
      if let Some(found_ancestors) = item.find_ancestors(&target_id) {
        ancestors = found_ancestors;
        break;
      }
    }

    if ancestors.is_empty() {
      return;
    }

    for ancestor in ancestors {
      ancestor.state.borrow_mut().expanded = true;
    }
    self.rebuild_entries();
  }

  fn selection_ids(&self) -> (Option<SharedString>, HashSet<SharedString>) {
    // Even expanding one folder can shift every following flattened index.
    let primary = self.selected_item().map(|item| item.id.clone());
    let selected: HashSet<_> = self
      .selected_indices
      .iter()
      .filter_map(|&ix| self.entry(ix).map(|entry| entry.item.id.clone()))
      .collect();
    (primary, selected)
  }

  fn rebuild_entries(&mut self) {
    self.rebuild_entries_with_selection(self.selection_ids());
  }

  fn rebuild_entries_with_selection(
    &mut self, (primary, selected): (Option<SharedString>, HashSet<SharedString>),
  ) {
    self.clear_selection();
    self.entries.clear();
    for root in &self.roots {
      Self::add_entry(&mut self.entries, root, 0);
    }

    self.parent_indices = vec![None; self.entries.len()];
    self.subtree_ends = vec![0; self.entries.len()];
    self.has_next_sibling_flags = vec![false; self.entries.len()];
    self.compute_structural_cache();

    if primary.is_none() && selected.is_empty() {
      return;
    }
    for (ix, entry) in self.entries.iter().enumerate() {
      if !self.is_selectable(ix) {
        continue;
      }
      if primary.as_ref() == Some(&entry.item.id) {
        self.selected_ix = Some(ix);
      }
      if selected.contains(&entry.item.id) {
        self.selected_indices.insert(ix);
      }
    }
    if self.selected_ix.is_none() {
      self.selected_ix = self.selected_indices.last().copied();
    }
  }

  fn compute_structural_cache(&mut self) {
    self.ancestor_guide_flags.clear();
    self.ancestor_guide_ranges.clear();
    let n = self.entries.len();
    if n == 0 {
      return;
    }

    let mut stack: Vec<usize> = Vec::new();

    for i in 0..n {
      let depth = self.entries[i].depth;

      while let Some(&top) = stack.last()
        && self.entries[top].depth >= depth
      {
        self.subtree_ends[stack.pop().unwrap()] = i;
      }

      if let Some(&parent) = stack.last() {
        self.parent_indices[i] = Some(parent);
      }

      stack.push(i);
    }

    while let Some(idx) = stack.pop() {
      self.subtree_ends[idx] = n;
    }

    for i in 0..n {
      let end = self.subtree_ends[i];
      self.has_next_sibling_flags[i] = end < n && self.entries[end].depth == self.entries[i].depth;
    }

    // Precompute ancestor continuation-guide flags so the renderer can map
    // rows to lines without walking the parent chain every frame.
    for i in 0..n {
      let start = self.ancestor_guide_flags.len();
      // Continuation lines start above the immediate parent (which gets a
      // branch segment instead): collect ancestors from depth - 2 up to 0.
      let mut cursor = self.parent_indices[i].and_then(|p| self.parent_indices[p]);
      while let Some(parent_ix) = cursor {
        let guide = self.has_next_sibling(parent_ix);
        self.ancestor_guide_flags.push(guide);
        cursor = self.parent_indices[parent_ix];
      }
      // Collected deepest-first; restore ascending depth order so the slice
      // can be indexed by ancestor depth.
      self.ancestor_guide_flags[start..].reverse();
      self
        .ancestor_guide_ranges
        .push((start, self.ancestor_guide_flags.len()));
    }
  }

  /// Pushes `item` and its expanded descendants into `entries`.
  ///
  /// Takes the entry list as a separate parameter and the item by reference
  /// so [`TreeModel::rebuild_entries`] can walk `self.roots` in place.
  /// Entries receive shallow copies ([`TreeItem::clone_for_entry`]): a full
  /// clone here cost O(subtree) per visible entry per rebuild.
  fn add_entry(entries: &mut Vec<TreeEntry>, item: &TreeItem, depth: usize) {
    entries.push(TreeEntry {
      item: item.clone_for_entry(),
      is_folder: !item.children.is_empty(),
      depth,
    });

    if item.is_expanded() {
      for child in &item.children {
        Self::add_entry(entries, child, depth + 1);
      }
    }
  }
}
