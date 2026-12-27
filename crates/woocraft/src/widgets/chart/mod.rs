use std::sync::Arc;

use gpui::{App, Hsla};

use crate::ActiveTheme as _;

mod area_chart;
mod axes;
mod bar_chart;
mod candlestick_chart;
mod line_chart;
mod pie_chart;

pub use area_chart::AreaChart;
pub use bar_chart::BarChart;
pub use candlestick_chart::CandlestickChart;
pub use line_chart::LineChart;
pub use pie_chart::PieChart;

/// Default series colours, cycling through the theme's series hues.
///
/// Shared by every chart so a multi-series line/area chart and a pie chart
/// paint the same colours for the same series index.
///
/// The series used to be a list of semantic fills, which repeats: `primary` and
/// `blue` were the same hue, so were `success`/`green` and `danger`/`red`, and
/// `accent` sat three CAM16-UCS units from `cyan`. A ten-series chart therefore
/// showed a handful of distinguishable colours and several near twins. (Those
/// first three pairs are now one value each rather than two hues that happen to
/// match.) The hues in [`ThemeTokens::series`] are spaced by measured distance
/// instead, and the first series is the brand colour so a single-series chart
/// still looks like the theme it is drawn in.
///
/// The seven non-brand fills are solved once per palette and shared by
/// `Arc`, because [`ThemeTokens::fill_color_in_mode`] runs the gamut solver on
/// every call and charts resolve a colour per slice/series per frame.
#[inline]
pub(super) fn palette(index: usize, cx: &App) -> Hsla {
  let theme = cx.theme();
  if index == 0 {
    theme.primary
  } else {
    let series = series_palette(theme);
    series[(index - 1) % series.len()]
  }
}

fn series_palette(theme: &crate::Theme) -> Arc<[Hsla; 7]> {
  use crate::base::PaletteCache;
  static SERIES: PaletteCache<Arc<[Hsla; 7]>> = PaletteCache::new();
  SERIES.get_or_build(theme.palette_id(), || {
    Arc::new(theme.tokens().series.map(|hue| theme.color_for_hue(hue)))
  })
}
