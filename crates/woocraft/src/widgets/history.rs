use std::{
  fmt::Debug,
  time::{Duration, Instant},
};

/// A HistoryItem represents a single change in the history.
/// It must implement Clone and PartialEq to be used in the History.
pub trait HistoryItem: Clone + PartialEq {
  fn version(&self) -> usize;
  fn set_version(&mut self, version: usize);
}

/// The History is used to keep track of changes to a model and to allow undo
/// and redo operations.
///
/// This is now used in Input for undo/redo operations. You can also use this in
/// your own models to keep track of changes, for example to track the tab
/// history for prev/next features.
///
/// ## Use cases
///
/// - Undo/redo operations in Input
/// - Tracking tab history for prev/next features
#[derive(Debug)]
pub struct History<I: HistoryItem> {
  undos: Vec<I>,
  redos: Vec<I>,
  last_changed_at: Instant,
  version: usize,
  pub(crate) ignore: bool,
  max_undos: usize,
  group_interval: Option<Duration>,
  grouping: bool,
  unique: bool,
}

impl<I> Default for History<I>
where
  I: HistoryItem,
{
  fn default() -> Self {
    Self::new()
  }
}

impl<I> History<I>
where
  I: HistoryItem,
{
  pub fn new() -> Self {
    Self {
      undos: Default::default(),
      redos: Default::default(),
      ignore: false,
      last_changed_at: Instant::now(),
      version: 0,
      max_undos: 1000,
      group_interval: None,
      grouping: false,
      unique: false,
    }
  }

  /// Set the maximum number of undo steps to keep, defaults to 1000.
  pub fn max_undos(mut self, max_undos: usize) -> Self {
    self.max_undos = max_undos;
    self
  }

  /// Set the history to be unique, defaults to false.
  /// If set to true, the history will only keep unique changes.
  pub fn unique(mut self) -> Self {
    self.unique = true;
    self
  }

  /// Set the interval in milliseconds to group changes, defaults to None.
  pub fn group_interval(mut self, group_interval: Duration) -> Self {
    self.group_interval = Some(group_interval);
    self
  }

  /// Start grouping changes, this will prevent the version from being
  /// incremented until `end_grouping` is called.
  pub fn start_grouping(&mut self) {
    self.grouping = true;
  }

  /// End grouping changes, this will allow the version to be incremented again.
  pub fn end_grouping(&mut self) {
    self.grouping = false;
  }

  /// Increment the version number if the last change was made more than
  /// `GROUP_INTERVAL` milliseconds ago.
  fn inc_version(&mut self) -> usize {
    let t = Instant::now();
    if !self.grouping && Some(self.last_changed_at.elapsed()) > self.group_interval {
      self.version += 1;
    }

    self.last_changed_at = t;
    self.version
  }

  /// Get the current version number.
  pub fn version(&self) -> usize {
    self.version
  }

  /// Push a new change to the history.
  pub fn push(&mut self, item: I) {
    let version = self.inc_version();

    // A new change starts a fresh branch: any pending redos are stale and must
    // not be replayed after this edit.
    self.redos.clear();

    // A zero undo budget means nothing is ever kept, so avoid `remove(0)` on
    // an empty stack.
    if self.max_undos == 0 {
      return;
    }

    if self.undos.len() >= self.max_undos {
      self.undos.remove(0);
    }

    if self.unique {
      self.undos.retain(|c| *c != item);
    }

    let mut item = item;
    item.set_version(version);
    self.undos.push(item);
  }

  /// Get the undo stack.
  pub fn undos(&self) -> &Vec<I> {
    &self.undos
  }

  /// Get the redo stack.
  pub fn redos(&self) -> &Vec<I> {
    &self.redos
  }

  /// Clear the undo and redo stacks.
  pub fn clear(&mut self) {
    self.undos.clear();
    self.redos.clear();
  }

  /// Undo the last change and return the changes that were undone.
  pub fn undo(&mut self) -> Option<Vec<I>> {
    let first_change = self.undos.pop()?;
    let version = first_change.version();
    let mut changes = vec![first_change.clone()];
    // Versions are pushed in non-decreasing order (and `retain` in `push`
    // preserves that), so all entries sharing a version are contiguous at the
    // top of the stack: pop while the top entry still matches instead of
    // rescanning the whole stack per popped entry.
    while self.undos.last().is_some_and(|c| c.version() == version) {
      changes.push(self.undos.pop().unwrap());
    }

    self.redos.extend(changes.clone());
    Some(changes)
  }

  /// Redo the last undone change and return the changes that were redone.
  pub fn redo(&mut self) -> Option<Vec<I>> {
    let first_change = self.redos.pop()?;
    let version = first_change.version();
    let mut changes = vec![first_change.clone()];
    // See `undo`: same-version entries are contiguous at the top.
    while self.redos.last().is_some_and(|c| c.version() == version) {
      changes.push(self.redos.pop().unwrap());
    }
    self.undos.extend(changes.clone());
    Some(changes)
  }
}
