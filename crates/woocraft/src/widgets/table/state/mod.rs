//! [`TableState`]: selection, columns, scrolling and rendering behind the [`Table`] component.
use std::{collections::HashMap, ops::Range, rc::Rc};

use gpui::{
  App, AppContext, Axis, Bounds, ClickEvent, Context, Div, DragMoveEvent, EventEmitter,
  FocusHandle, Focusable, InteractiveElement, IntoElement, IsZero as _, ListSizingBehavior,
  MouseButton, MouseDownEvent, ParentElement, Pixels, Point, Render, ScrollEvent, ScrollStrategy,
  SharedString, Stateful, StatefulInteractiveElement as _, Styled, TextStyle,
  UniformListScrollHandle, Window, div, prelude::FluentBuilder, px, rems, uniform_list,
};

use super::*;
use crate::{
  ActiveTheme, Button, ButtonVariants as _, ElementExt, Icon, IconName, MenuExt as _, PopupMenu,
  Scrollbar, Selectable, Sizable, StyleSized as _, StyledExt, TableThemeExt,
  VirtualListScrollHandle,
  actions::{
    Cancel, SelectDown, SelectFirst, SelectLast, SelectNextColumn, SelectPageDown, SelectPageUp,
    SelectPrevColumn, SelectUp,
  },
  h_flex, v_flex,
};

const AUTO_WIDTH_SAMPLE_ROWS: usize = 3;

pub(crate) type TableBlankContextMenuBuilder<D> =
  Rc<dyn Fn(PopupMenu, &mut Window, &mut Context<TableState<D>>) -> PopupMenu>;

/// The sole active selection, independent of any pending context menu.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum SelectionTarget {
  Row(usize),
  Col(usize),
  Cell(usize, usize),
}

/// The Table event.
#[derive(Clone)]
pub enum TableEvent {
  /// Single click or move to selected row.
  SelectRow(usize),
  /// Double click on the row.
  DoubleClickedRow(usize),
  /// Selected column.
  SelectColumn(usize),
  /// A cell has been selected (clicked or navigated to via keyboard).
  ///
  /// The first `usize` is the row index, the second is the column index.
  SelectCell(usize, usize),
  /// A cell has been double-clicked in cell selection mode.
  ///
  /// The first `usize` is the row index, the second is the column index.
  DoubleClickedCell(usize, usize),
  /// The column widths have changed.
  ///
  /// The `Vec<Pixels>` contains the new widths of all columns.
  ColumnWidthsChanged(Vec<Pixels>),
  /// A column has been moved before the target. Both indices are pre-move.
  MoveColumn(usize, usize),
  /// A row has been right-clicked.
  ///
  /// Contains the row index, or `None` if right-clicked on an empty area.
  RightClickedRow(Option<usize>),
  /// A cell has been right-clicked in cell selection mode.
  ///
  /// The first `usize` is the row index, the second is the column index. The
  /// right-clicked cell becomes the primary selection before the context menu
  /// opens.
  RightClickedCell(usize, usize),
  /// The selection has been cleared.
  ClearSelection,
}

/// The visible range of the rows and columns.
#[derive(Debug, Default)]
pub struct TableVisibleRange {
  /// The visible range of the rows.
  rows: Range<usize>,
  /// The visible range of the columns.
  cols: Range<usize>,
}

impl TableVisibleRange {
  /// Returns the visible range of the rows.
  pub fn rows(&self) -> &Range<usize> {
    &self.rows
  }

  /// Returns positions in the scrolling strip, excluding fixed columns.
  pub fn cols(&self) -> &Range<usize> {
    &self.cols
  }
}

/// The state for [`Table`].
///
/// # Selection Modes
///
/// - **Row**: select entire rows (default)
/// - **Column**: select entire columns
/// - **Cell**: select individual cells
///
/// ## Cell Selection
///
/// When `cell_selectable` is enabled, users can click cells to select them,
/// right-click them (the cell is selected before the context menu opens),
/// double-click them, and navigate between them with the keyboard (arrow keys,
/// Home, End, PageUp, PageDown, Tab). A row selector column appears on the left
/// for selecting entire rows.
///
/// # Events
///
/// Cell selection emits [`TableEvent::SelectCell`],
/// [`TableEvent::DoubleClickedCell`] and [`TableEvent::RightClickedCell`].
///
/// # Example
///
/// ```no_run
/// use woocraft::TableEvent;
///
/// fn handle_event(event: &TableEvent) {
///   match event {
///     TableEvent::SelectCell(row_ix, col_ix) => {
///       println!("Selected cell: ({}, {})", row_ix, col_ix);
///     }
///     TableEvent::DoubleClickedCell(row_ix, col_ix) => {
///       println!("Double-clicked cell: ({}, {})", row_ix, col_ix);
///     }
///     _ => {}
///   }
/// }
/// ```
pub struct TableState<D: TableDelegate> {
  focus_handle: FocusHandle,
  delegate: D,
  pub(crate) options: TableOptions,
  /// The bounds of the table container.
  bounds: Bounds<Pixels>,
  /// The bounds of the fixed head cols.
  fixed_head_cols_bounds: Bounds<Pixels>,

  col_groups: Vec<ColGroup>,
  column_order: Rc<columns::ColumnOrder>,

  /// Whether the table can loop selection, default is true.
  ///
  /// When the prev/next selection is out of the table bounds, the selection
  /// loops to the other side.
  pub loop_selection: bool,
  /// Whether the table can select column.
  pub col_selectable: bool,
  /// Whether the table can select row.
  pub row_selectable: bool,
  /// Whether the table can select a cell, default is false.
  ///
  /// When enabled, individual cells are clickable, a row selector column
  /// appears on the left, keyboard navigation works at the cell level, and
  /// right-click and double-click events are emitted for cells.
  pub cell_selectable: bool,
  /// Whether the table can sort.
  pub sortable: bool,
  /// Whether the table can resize columns.
  pub col_resizable: bool,
  /// Whether the table can move columns.
  pub col_movable: bool,
  /// Enable/disable fixed columns feature.
  pub col_fixed: bool,

  pub vertical_scroll_handle: UniformListScrollHandle,
  pub horizontal_scroll_handle: VirtualListScrollHandle,

  selection: Option<SelectionTarget>,
  right_clicked_row: Option<usize>,
  right_clicked_cell: Option<(usize, usize)>,
  right_clicked_blank: bool,
  pub(crate) blank_context_menu_builder: Option<TableBlankContextMenuBuilder<D>>,

  /// The stable key of the column being resized.
  resizing_col: Option<SharedString>,
  pending_auto_detect_col_width: bool,
  manual_col_widths: HashMap<SharedString, Pixels>,

  /// The visible range of the rows and columns.
  visible_range: TableVisibleRange,

  /// Cached sizes of the scrolled (non-fixed) columns, shared with the
  /// horizontal virtual list. Rebuilt only when a column size changed, see
  /// [`Self::scrolled_col_sizes`].
  col_sizes: Option<Rc<Vec<gpui::Size<Pixels>>>>,
  /// The rows count seen on the last render pass, used to detect shrinking
  /// data for the one-shot scroll clamp.
  last_rows_count: usize,
  load_more: crate::widgets::LoadMore,
}

mod actions;
mod columns;
mod config;
mod mouse;
mod render;
mod scroll;
mod selection;

impl<D> Focusable for TableState<D>
where
  D: TableDelegate,
{
  fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
    self.focus_handle.clone()
  }
}
impl<D> EventEmitter<TableEvent> for TableState<D> where D: TableDelegate {}
