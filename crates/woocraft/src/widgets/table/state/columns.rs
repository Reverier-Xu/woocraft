//! Column groups, width estimation, resizing, sorting and moving.
use super::*;

/// Delegate indices in display order. Both strips preserve delegate order, so
/// a logical column can be located within its strip by binary search.
#[derive(Default)]
pub(super) struct ColumnOrder {
  fixed_enabled: bool,
  pub(super) fixed: Vec<usize>,
  pub(super) scrolled: Vec<usize>,
}

impl ColumnOrder {
  pub(super) fn indices(&self) -> impl DoubleEndedIterator<Item = usize> + Clone {
    self.fixed.iter().chain(&self.scrolled).copied()
  }
}

impl<D> TableState<D>
where
  D: TableDelegate,
{
  pub(super) fn prepare_col_groups(&mut self, cx: &mut Context<Self>) {
    self.rebuild_columns(false, cx);
  }

  pub(super) fn rebuild_columns(&mut self, preserve_runtime: bool, cx: &mut Context<Self>) {
    let old = std::mem::take(&mut self.col_groups);
    let mut by_key = HashMap::new();
    if preserve_runtime {
      by_key.extend(old.iter().map(|group| (group.column.key.clone(), group)));
    }
    let mut needs_measurement = !preserve_runtime || self.pending_auto_detect_col_width;
    self.col_groups = (0..self.delegate.columns_count(cx))
      .map(|col_ix| {
        let mut column = self.delegate.column(col_ix, cx);
        let (width, bounds) = if let Some(previous) = by_key.get(&column.key) {
          if column.sort.is_some() && previous.column.sort.is_some() {
            column.sort = previous.column.sort;
          }
          (previous.width, previous.bounds)
        } else {
          needs_measurement = true;
          let width = if self.options.auto_detect_col_width {
            self
              .manual_col_widths
              .get(&column.key)
              .copied()
              .unwrap_or(column.width)
          } else {
            column.width
          };
          (width, Bounds::default())
        };
        ColGroup {
          width,
          preview_width: None,
          bounds,
          group_name: SharedString::from(format!("resizable-handle:{}", column.key)),
          column,
        }
      })
      .collect();
    // Reattach the preview only if the same column is still resizable.
    if let Some(group) = self.resizing_group(cx) {
      group.preview_width = old
        .iter()
        .find(|previous| previous.column.key == group.column.key)
        .and_then(|previous| previous.preview_width)
        .map(|width| width.clamp(group.column.min_width, group.column.max_width));
    }
    self.pending_auto_detect_col_width = self.options.auto_detect_col_width && needs_measurement;
    self.rebuild_column_order();
    self.remap_columns(&old);
    self.validate_selection(cx);
    cx.notify();
  }

  fn table_text_style(&self, window: &Window) -> TextStyle {
    let mut text_style = window.text_style();
    text_style.font_size = self.options.size.text_size().into();
    text_style
  }

  fn shape_line_for_display(&self, text: &str, window: &Window) -> gpui::ShapedLine {
    let text_style = self.table_text_style(window);
    let font_size = text_style.font_size.to_pixels(window.rem_size());
    let runs = [text_style.to_run(text.len())];

    window
      .text_system()
      .shape_line(text.to_string().into(), font_size, &runs, None)
  }

  fn estimate_column_width(
    &self, col_ix: usize, column: &Column, window: &Window, cx: &App,
  ) -> Pixels {
    let sample_rows = self.delegate.rows_count(cx).min(AUTO_WIDTH_SAMPLE_ROWS);
    let mut max_text_width = self
      .shape_line_for_display(column.name.as_ref(), window)
      .width;

    for row_ix in 0..sample_rows {
      let cell_text = self.delegate.cell_text(row_ix, col_ix, cx);
      max_text_width = max_text_width.max(self.shape_line_for_display(&cell_text, window).width);
    }

    let padding = column
      .paddings
      .as_ref()
      .map(|edges| edges.left + edges.right)
      .unwrap_or_else(|| {
        let default_padding = self.options.size.container_padding();
        rems(default_padding.left.0 + default_padding.right.0).to_pixels(window.rem_size())
      });

    let size = self.options.size;
    let sort_icon_width = if self.sortable && column.sort.is_some() {
      // Icon-only button: its full edge plus the header's inner gap.
      rems(size.component_height().0 + size.component_gap().0).to_pixels(window.rem_size())
    } else {
      px(0.)
    };
    let estimated =
      max_text_width + padding + sort_icon_width + rems(2.).to_pixels(window.rem_size());

    estimated.clamp(column.min_width, column.max_width)
  }

  pub(super) fn apply_auto_detect_col_widths(&mut self, window: &Window, cx: &App) {
    if !self.options.auto_detect_col_width || !self.pending_auto_detect_col_width {
      return;
    }

    for col_ix in 0..self.col_groups.len() {
      let column = self.col_groups[col_ix].column.clone();
      if let Some(width) = self.manual_col_widths.get(&column.key).copied() {
        self.col_groups[col_ix].width = width;
        continue;
      }
      if let Some(width) = column.auto_width {
        self.col_groups[col_ix].width = width;
        continue;
      }
      self.col_groups[col_ix].width = self.estimate_column_width(col_ix, &column, window, cx);
    }

    self.pending_auto_detect_col_width = false;
  }

  fn rebuild_column_order(&mut self) {
    let (fixed, scrolled) = (0..self.col_groups.len()).partition(|&ix| {
      self.col_fixed && self.col_groups[ix].column.fixed == Some(ColumnFixed::Left)
    });
    self.column_order = Rc::new(ColumnOrder {
      fixed_enabled: self.col_fixed,
      fixed,
      scrolled,
    });
  }

  pub(super) fn column_order(&mut self) -> Rc<ColumnOrder> {
    // `col_fixed` is public and can change without a delegate refresh.
    if self.column_order.fixed_enabled != self.col_fixed {
      self.rebuild_column_order();
    }
    self.column_order.clone()
  }

  pub(super) fn page_item_count(&self, window: &Window) -> usize {
    let row_height = self
      .options
      .size
      .table_row_height()
      .to_pixels(window.rem_size());
    let height = self.bounds.size.height;
    let count = (height / row_height).floor() as usize;
    count.saturating_sub(1).max(1)
  }

  /// Resolve the drag against both the projection and the live delegate. Once
  /// canceled, a drag cannot resume if a removed key later reappears.
  pub(super) fn resizing_group(&mut self, cx: &App) -> Option<&mut ColGroup> {
    let key = self.resizing_col.as_ref()?;
    let count = self.col_groups.len();
    if let Some((ix, group)) = self
      .col_groups
      .iter_mut()
      .enumerate()
      .find(|(_, group)| group.column.key == *key)
    {
      if self.col_resizable && group.is_resizable() && self.delegate.columns_count(cx) == count {
        let current = self.delegate.column(ix, cx);
        if current.key == *key && current.resizable {
          return Some(group);
        }
      }
      group.preview_width = None;
    }
    self.resizing_col = None;
    None
  }

  pub(super) fn finish_resize(&mut self, cx: &mut Context<Self>) {
    if self.resizing_col.is_none() {
      return;
    }
    cx.notify();
    let Some(group) = self.resizing_group(cx) else {
      return;
    };
    let changed = group.commit_preview_width();
    let key = group.column.key.clone();
    let width = group.width;
    self.resizing_col = None;
    if !changed {
      return;
    }
    if self.options.auto_detect_col_width {
      self.manual_col_widths.insert(key, width);
    }

    let new_widths = self
      .col_groups
      .iter()
      .map(ColGroup::current_width)
      .collect();
    cx.emit(TableEvent::ColumnWidthsChanged(new_widths));
  }

  pub(super) fn perform_sort(
    &mut self, col_ix: usize, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.sortable {
      return;
    }

    let sort = self.col_groups.get(col_ix).and_then(|g| g.column.sort);
    if sort.is_none() {
      return;
    }

    let sort = sort.unwrap();
    let sort = match sort {
      ColumnSort::Ascending => ColumnSort::Default,
      ColumnSort::Descending => ColumnSort::Ascending,
      ColumnSort::Default => ColumnSort::Descending,
    };

    for (ix, col_group) in self.col_groups.iter_mut().enumerate() {
      if ix == col_ix {
        col_group.column.sort = Some(sort);
      } else if col_group.column.sort.is_some() {
        col_group.column.sort = Some(ColumnSort::Default);
      }
    }

    self.delegate_mut().perform_sort(col_ix, sort, window, cx);

    cx.notify();
  }

  /// Resolve both keys against the current projection for hover and drop. A
  /// cross-strip insertion cannot be expressed by moving a delegate column.
  pub(super) fn column_drop_indices(
    &self, source: &SharedString, target: &SharedString, cx: &App,
  ) -> Option<(usize, usize)> {
    let order = &self.column_order;
    if !self.col_movable
      || self.col_fixed != order.fixed_enabled
      || self.delegate.columns_count(cx) != self.col_groups.len()
    {
      return None;
    }

    let (col_ix, to_ix) = [&order.fixed, &order.scrolled]
      .into_iter()
      .find_map(|strip| {
        let position = |key: &SharedString| {
          strip
            .iter()
            .position(|&ix| self.col_groups[ix].column.key == *key)
        };
        let from = position(source)?;
        let to = position(target)?;
        (from != to && from + 1 != to).then_some((strip[from], strip[to]))
      })?;

    // The delegate may have changed since these headers were rendered.
    for ix in [col_ix, to_ix] {
      let cached = &self.col_groups[ix].column;
      let current = self.delegate.column(ix, cx);
      if !cached.movable
        || !current.movable
        || current.key != cached.key
        || (self.col_fixed && current.fixed != cached.fixed)
      {
        return None;
      }
    }
    Some((col_ix, to_ix))
  }

  pub(super) fn move_column(
    &mut self, source: &SharedString, target: &SharedString, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let Some((col_ix, to_ix)) = self.column_drop_indices(source, target, cx) else {
      return;
    };

    // Both indices refer to the original order. The delegate may reject the
    // move; never apply a second, independent permutation to cached widths.
    self.delegate.move_column(col_ix, to_ix, window, cx);
    self.rebuild_columns(true, cx);
    if self
      .col_groups
      .get(col_ix)
      .is_some_and(|group| group.column.key != *source)
    {
      cx.emit(TableEvent::MoveColumn(col_ix, to_ix));
    }
  }

  /// Returns the shared sizes of the scrolled (non-fixed) columns for the
  /// horizontal virtual list.
  ///
  /// The `Rc` is cached on the state and rebuilt only when some scrolled
  /// column's bounds size changed since the previous frame.
  pub(super) fn scrolled_col_sizes(&mut self, scrolled: &[usize]) -> Rc<Vec<gpui::Size<Pixels>>> {
    let sizes = scrolled.iter().map(|&ix| self.col_groups[ix].bounds.size);
    if let Some(cached) = &self.col_sizes
      && sizes.clone().eq(cached.iter().copied())
    {
      return cached.clone();
    }

    let sizes = Rc::new(sizes.collect::<Vec<_>>());
    self.col_sizes = Some(sizes.clone());
    sizes
  }
}
