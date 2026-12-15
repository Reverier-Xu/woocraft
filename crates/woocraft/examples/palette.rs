//! Theme palette inspector.
//!
//! Renders every color derived from the current `ThemeTokens` (light and
//! dark), the raw token values, and the syntax highlight hues. Use it to
//! eyeball palette tweaks before committing them to `ThemeTokens::default`.

use gpui::{
  App, AppContext, Bounds, Context, Entity, Hsla, IntoElement, ParentElement, Render,
  Size as GpuiSize, Styled, Window, WindowBounds, WindowOptions, black, canvas, div, fill, point,
  prelude::FluentBuilder as _, px, relative, size, white,
};
use woocraft::{
  ActiveTheme, Button, Scroll, Selectable, Sizable, StyledExt, SyntaxTokenHues, Theme, ThemeMode,
  TitleBar, WindowBorder, h_flex, v_flex,
};
use woocraft_colors::{Hct, HctSolver, Tone};

struct PaletteWindow;

impl PaletteWindow {
  fn view(_window: &mut Window, cx: &mut App) -> Entity<Self> {
    cx.new(|_| Self)
  }
}

fn hex(color: Hsla) -> String {
  let rgb = color.to_rgb();
  let r = (rgb.r.clamp(0.0, 1.0) * 255.0).round() as u8;
  let g = (rgb.g.clamp(0.0, 1.0) * 255.0).round() as u8;
  let b = (rgb.b.clamp(0.0, 1.0) * 255.0).round() as u8;
  if (color.a - 1.0).abs() < 1e-3 {
    format!("#{r:02X}{g:02X}{b:02X}")
  } else {
    format!("#{r:02X}{g:02X}{b:02X} @ {:.0}%", color.a * 100.0)
  }
}

/// Picks black or white text for readability on `background`.
///
/// The theme reasons in HCT, so this does too: black and white are the ends of
/// the tone scale, and the contrast ratio against the background follows from
/// the background's own tone. No threshold to tune.
fn readable_on(background: Hsla) -> Hsla {
  let tone = woocraft_colors::Hct::from_srgb(
    woocraft_colors::Hsl {
      h: f64::from(background.h) * 360.0,
      s: f64::from(background.s),
      l: f64::from(background.l),
      a: 1.0,
    }
    .to_srgb(),
  )
  .tone();

  let white_ratio = woocraft_colors::Contrast::ratio_of_tones(tone, woocraft_colors::Tone::MAX);
  let black_ratio = woocraft_colors::Contrast::ratio_of_tones(tone, woocraft_colors::Tone::MIN);
  if white_ratio >= black_ratio {
    white()
  } else {
    black()
  }
}

/// One labelled position on the hue bar.
struct HueMark {
  name: &'static str,
  hue: f64,
  /// Whether the palette's chroma is capped for this hue.
  ///
  /// The six semantic roles are what the cap is taken over, so they are the
  /// ones that have to land inside the gamut. The raw wheel roles are painted
  /// at the same chroma without being capped for, so some of them are
  /// gamut-mapped — and the bar is where that becomes visible.
  capped: bool,
}

impl HueMark {
  /// The role as the palette actually builds it.
  fn color(&self, chroma: f64, tone: Tone) -> Hsla {
    color_of(Hct::new(self.hue, chroma, tone))
  }
}

/// One role's label, laid out but not yet rendered.
struct PlacedLabel {
  text: String,
  /// The role's hue as a fraction of the bar's width.
  center: f32,
  /// Whether the text grows to the left of the dot rather than to its right.
  flow_left: bool,
  /// Which of the two staggered rows it was given.
  row: usize,
  color: Hsla,
  capped: bool,
}

/// The width of the strip above the bar that the labels live in.
const HUE_BAR_LABEL_STRIP: f32 = 42.0;

/// A 0..360° hue bar painted at the theme's solved fill chroma and tone, with
/// every role drawn *at its own hue* and labelled there.
///
/// This is the acceptance tool for palette work, and drawing the roles on the
/// bar rather than in a legend underneath is the point: a hue angle is a
/// position. A legend says a colour exists; the bar says where it sits relative
/// to its neighbours, how much of the wheel it has, and whether it is inside
/// the gamut. CAM16 does not distribute hues evenly — the arc that reads as
/// orange-to-amber is wide and cyan-to-teal is narrow — so where a role lands
/// is not something a list of hex values can show.
///
/// The palette is *allowed* to have dimmed arcs. Its chroma is capped over the
/// six semantic hues rather than over the circle, so the wheel's tightest point
/// sits below the chroma the palette uses and those hues are gamut-mapped. What
/// the bar has to show is that no *capped* role is inside the band: those are
/// the colours a component asks for by name, and a role that came out duller
/// than its neighbours would be the palette lying about itself.
fn hue_bar(tokens: &woocraft::ThemeTokens, is_dark: bool, cx: &App) -> impl IntoElement {
  // The chroma the fills are actually built at, not the requested ceiling: the
  // bar is the acceptance picture for the whole palette, so it has to be drawn
  // with the number the palette used.
  let chroma = tokens.fill_chroma(is_dark);
  let tone = tokens.fill_tone(is_dark);

  // The wheel roles are not separate marks: `red`, `green`, `blue` and `orange`
  // *are* `error`, `success`, `primary` and `warning`, so drawing them again
  // would put two dots on one hue. Their names are listed on the semantic mark.
  let mut marks = [
    ("primary / blue", tokens.primary, true),
    ("info", tokens.info, true),
    ("error / red", tokens.error, true),
    ("warning / orange", tokens.warning, true),
    ("secondary", tokens.secondary, true),
    ("accent", tokens.accent, true),
    ("success / green", tokens.success, true),
  ]
  .map(|(name, hue, capped)| HueMark {
    name,
    hue: f64::from(hue),
    capped,
  });
  marks.sort_by(|a, b| a.hue.total_cmp(&b.hue));

  // Sample the bar once per degree: enough to read the gamut wall as a smooth
  // edge rather than a staircase.
  let samples: Vec<(Hsla, bool)> = (0..360)
    .map(|hue| {
      let requested = Hct::new(f64::from(hue), chroma, tone);
      // Ask the solver what it actually reached rather than reading the chroma
      // back out of the 8-bit color: the round trip carries half a unit of
      // quantisation noise, which is the same size as the signal here.
      let achieved = HctSolver::solve_to_cam(f64::from(hue), chroma, tone.value()).chroma();
      // One unit: a chroma read back from an 8-bit color is noisy by half that.
      let clipped = achieved < chroma - 1.0;
      let mut hsla = color_of(requested);
      // Dim the clipped arcs so the gamut wall is visible at a glance.
      if clipped {
        hsla = hsla.opacity(0.45);
      }
      (hsla, clipped)
    })
    .collect();

  // Where each label goes. The marker dot is the part that has to be exact: it
  // sits on the role's hue, positioned as a fraction of the bar's width so it
  // lands there at any window size. The text flows from the dot toward the
  // *inside* of the bar — rightward for the first two thirds of the wheel,
  // leftward after — so a label near 359° is not clipped by the edge it is
  // anchored to.
  //
  // The collision pass is an estimate, because text metrics need a shaped frame
  // and the bar's width is not known until layout. It is stated as constants
  // and only ever *staggers* a label onto the second row; it never moves one
  // off its hue. `text_xs` is one size for the whole library, so
  // characters-per-pixel is a constant here.
  const LABEL_CHAR_WIDTH: f32 = 4.6;
  const LABEL_GAP: f32 = 8.0;
  const DOT_SIZE: f32 = 5.0;
  // The bar's width in this example's fixed 1100px window, used only to reason
  // about whether two labels overlap — not to place anything.
  const BAR_WIDTH: f32 = 1000.0;

  // Three staggered rows. Several roles sit within a few degrees of each other,
  // so one row cannot hold twelve labels; two rows still leave `cyan` and
  // `primary/blue` touching, because a label that flows leftward claims space
  // *behind* its anchor and a label that flows rightward claims space after it.
  // Each row therefore keeps the spans already claimed in it rather than a
  // running edge.
  const LABEL_ROWS: usize = 3;
  let mut rows: [Vec<(f32, f32)>; LABEL_ROWS] = Default::default();
  let mut placed: Vec<PlacedLabel> = Vec::new();
  for mark in &marks {
    let text = format!("{} {:.0}°", mark.name, mark.hue);
    let text_width = text.chars().count() as f32 * LABEL_CHAR_WIDTH;
    let center = (mark.hue as f32 / 360.0).clamp(0.0, 1.0);
    // Past this point there is more room to the left of the dot than to its
    // right, so the label grows backward.
    let flow_left = center > 0.66;

    let dot_x = center * BAR_WIDTH;
    let (left, right) = if flow_left {
      (
        dot_x - text_width - LABEL_GAP - DOT_SIZE,
        dot_x + DOT_SIZE / 2.0,
      )
    } else {
      (
        dot_x - DOT_SIZE / 2.0,
        dot_x + DOT_SIZE + LABEL_GAP + text_width,
      )
    };

    // First row with room; if neither has room, the one with the least overlap.
    // A dropped label would leave a marker with no name, which is worse than
    // two labels touching — the dot stays centred on the hue either way.
    let overlap = |spans: &[(f32, f32)]| {
      spans
        .iter()
        .map(|(span_left, span_right)| {
          (span_right + LABEL_GAP - left).min(right + LABEL_GAP - *span_left)
        })
        .fold(0.0_f32, f32::max)
    };
    let row = rows
      .iter()
      .position(Vec::is_empty)
      .or_else(|| {
        rows
          .iter()
          .enumerate()
          .min_by(|a, b| overlap(a.1).total_cmp(&overlap(b.1)))
          .map(|(index, _)| index)
      })
      .unwrap_or(0);
    rows[row].push((left, right));
    placed.push(PlacedLabel {
      text,
      center,
      flow_left,
      row,
      color: mark.color(chroma, tone),
      capped: mark.capped,
    });
  }

  let sample_colors = samples.clone();
  let dots: Vec<(f32, Hsla, bool)> = marks
    .iter()
    .map(|mark| {
      (
        (mark.hue as f32 / 360.0).clamp(0.0, 1.0),
        mark.color(chroma, tone),
        mark.capped,
      )
    })
    .collect();

  v_flex()
    .gap_2()
    .child(
      h_flex()
        .gap_2()
        .items_center()
        .child(div().text_sm().font_semibold().child("Hue bar"))
        .child(
          div()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(format!(
              "chroma {:.1} (requested {:.0}) · tone {:.1} · dimmed arcs are outside sRGB; \
               no capped role is",
              chroma,
              tokens.chroma,
              tone.value()
            )),
        ),
    )
    .child(
      div()
        .relative()
        .h(px(HUE_BAR_LABEL_STRIP + 34.0))
        .w_full()
        .rounded(cx.theme().radius)
        .border_1()
        .border_color(cx.theme().border)
        .overflow_hidden()
        // The labels sit above the bar, so the bar's own colours are not covered
        // by text. Each is positioned at its role's fraction of the width.
        // The labels sit above the bar, so the bar's own colours are not covered
        // by text. Each is anchored at its role's fraction of the width.
        .child(
          div()
            .absolute()
            .top(px(4.0))
            .left_0()
            .right_0()
            .h(px(HUE_BAR_LABEL_STRIP))
            .children(placed.into_iter().map(|label| {
              h_flex()
                .absolute()
                // The dot is `DOT_SIZE` wide and has to sit *centred* on the
                // anchor, so whichever edge the label hangs from is pulled back
                // by half a dot.
                .when(label.flow_left, |this| {
                  this
                    .right(relative(1.0 - label.center))
                    .mr(px(-2.5))
                    .flex_row_reverse()
                })
                .when(!label.flow_left, |this| {
                  this.left(relative(label.center)).ml(px(-2.5))
                })
                .top(px(label.row as f32 * 12.0))
                .gap_1()
                .items_center()
                .child(div().size(px(5.0)).rounded_full().bg(label.color))
                .child(
                  div()
                    .text_xs()
                    .whitespace_nowrap()
                    .text_color(if label.capped {
                      cx.theme().foreground
                    } else {
                      cx.theme().muted_foreground
                    })
                    .child(label.text),
                )
            })),
        )
        // The wheel itself, at the palette's solved chroma and tone.
        .child(
          div()
            .absolute()
            .top(px(HUE_BAR_LABEL_STRIP))
            .left_0()
            .right_0()
            .bottom_0()
            .child(
              canvas(
                move |_, _, _| {},
                move |bounds, _, window, _cx| {
                  let width = bounds.size.width / 360.0;
                  for (hue, (color, _)) in sample_colors.iter().enumerate() {
                    let segment = Bounds::new(
                      point(bounds.origin.x + width * hue as f32, bounds.origin.y),
                      size(width.max(px(1.)), bounds.size.height),
                    );
                    window.paint_quad(fill(segment, *color));
                  }

                  // A tick per role, at its own hue: full height for the roles
                  // the chroma is capped for, shorter for the rest. The colour
                  // is the role's own, so a tick that is hard to see against
                  // the bar behind it is a tick that is sitting on a
                  // near-identical hue — which is itself worth knowing.
                  for (fraction, color, capped) in &dots {
                    let x = bounds.origin.x + bounds.size.width * *fraction;
                    let height = if *capped { 1.0 } else { 0.55 };
                    let tick = Bounds::new(
                      point(x - px(0.5), bounds.origin.y),
                      size(px(1.0), bounds.size.height * height),
                    );
                    window.paint_quad(fill(tick, *color));
                  }
                },
              )
              .absolute()
              .size_full(),
            ),
        ),
    )
}

/// The theme's `Hsla` for an HCT color.
fn color_of(color: Hct) -> Hsla {
  let hsl = color.hsl();
  Hsla {
    h: hsl.h as f32 / 360.0,
    s: hsl.s as f32,
    l: hsl.l as f32,
    a: 1.0,
  }
}

/// One swatch card: filled block with the color name and hex value.
fn swatch(name: &'static str, color: Hsla, cx: &App) -> impl IntoElement {
  let label_color = readable_on(color.opacity(1.0));
  v_flex()
    .w(px(168.0))
    .gap_0()
    .rounded(cx.theme().radius)
    .border_1()
    .border_color(cx.theme().border)
    .overflow_hidden()
    .child(
      v_flex()
        .h(px(64.0))
        .w_full()
        .justify_end()
        .p_1()
        // Clip the fill to the card's rounded corners; `overflow_hidden`
        // alone lets the paint poke past the top corners.
        .rounded_t(cx.theme().radius)
        .bg(color)
        .child(
          div()
            .text_xs()
            .text_color(label_color)
            .child(name.to_string()),
        ),
    )
    .child(
      div()
        .px_2()
        .py_1()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(hex(color)),
    )
}

fn section(title: &'static str, colors: Vec<(&'static str, Hsla)>, cx: &App) -> impl IntoElement {
  v_flex()
    .gap_2()
    .child(
      div()
        .text_sm()
        .font_semibold()
        .text_color(cx.theme().foreground)
        .child(title.to_string()),
    )
    .child(
      h_flex().flex_wrap().gap_2().children(
        colors
          .into_iter()
          .map(|(name, color)| swatch(name, color, cx)),
      ),
    )
}

fn syntax_sections(theme: &Theme) -> Vec<(&'static str, Vec<(&'static str, Hsla)>)> {
  let s: SyntaxTokenHues = theme.tokens().syntax;
  let c = |hue: f32| theme.color_for_hue(hue);
  vec![(
    "Syntax Hues",
    vec![
      ("attribute", c(s.attribute)),
      ("boolean", c(s.boolean)),
      ("comment", c(s.comment)),
      ("comment_doc", c(s.comment_doc)),
      ("constant", c(s.constant)),
      ("constructor", c(s.constructor)),
      ("embedded", c(s.embedded)),
      ("emphasis", c(s.emphasis)),
      ("emphasis_strong", c(s.emphasis_strong)),
      ("enum", c(s.enum_)),
      ("function", c(s.function)),
      ("hint", c(s.hint)),
      ("keyword", c(s.keyword)),
      ("label", c(s.label)),
      ("link_text", c(s.link_text)),
      ("link_uri", c(s.link_uri)),
      ("number", c(s.number)),
      ("operator", c(s.operator)),
      ("predictive", c(s.predictive)),
      ("preproc", c(s.preproc)),
      ("primary", c(s.primary)),
      ("property", c(s.property)),
      ("punctuation", c(s.punctuation)),
      ("punctuation_bracket", c(s.punctuation_bracket)),
      ("punctuation_delimiter", c(s.punctuation_delimiter)),
      ("punctuation_list_marker", c(s.punctuation_list_marker)),
      ("punctuation_special", c(s.punctuation_special)),
      ("string", c(s.string)),
      ("string_escape", c(s.string_escape)),
      ("string_regex", c(s.string_regex)),
      ("string_special", c(s.string_special)),
      ("string_special_symbol", c(s.string_special_symbol)),
      ("tag", c(s.tag)),
      ("tag_doctype", c(s.tag_doctype)),
      ("text_literal", c(s.text_literal)),
      ("title", c(s.title)),
      ("type", c(s.type_)),
      ("variable", c(s.variable)),
      ("variable_special", c(s.variable_special)),
      ("variant", c(s.variant)),
    ],
  )]
}

impl Render for PaletteWindow {
  fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let theme = cx.theme();
    let colors = theme.colors();
    let tokens = theme.tokens();
    let is_dark = theme.is_dark();

    let sections = vec![
      (
        "Surface",
        vec![
          ("background", colors.background),
          ("foreground", colors.foreground),
          ("card", colors.card),
          ("card_foreground", colors.card_foreground),
          ("popover", colors.popover),
          ("popover_foreground", colors.popover_foreground),
          ("muted_foreground", colors.muted_foreground),
          ("accent", colors.accent),
          ("accent_foreground", colors.accent_foreground),
        ],
      ),
      (
        "Interactive",
        vec![
          ("primary", colors.primary),
          ("primary_foreground", colors.primary_foreground),
          ("secondary", colors.secondary),
          ("secondary_hover", colors.secondary_hover),
          ("secondary_foreground", colors.secondary_foreground),
          ("border", colors.border),
          ("input", colors.input),
          ("info_foreground", colors.info_foreground),
          ("selection", colors.selection),
          ("caret", colors.caret),
        ],
      ),
      (
        "Semantic",
        vec![
          ("success", colors.success),
          ("success_foreground", colors.success_foreground),
          ("warning", colors.warning),
          ("warning_foreground", colors.warning_foreground),
          ("danger", colors.danger),
          ("danger_foreground", colors.danger_foreground),
          ("info", colors.info),
          ("info_foreground", colors.info_foreground),
          ("red", colors.red),
          ("red_foreground", colors.red_foreground),
          ("green", colors.green),
          ("green_foreground", colors.green_foreground),
          ("blue", colors.blue),
          ("blue_foreground", colors.blue_foreground),
          ("orange", colors.orange),
          ("orange_foreground", colors.orange_foreground),
        ],
      ),
      (
        "Editor",
        vec![
          ("editor_background", colors.editor_background),
          ("editor_foreground", colors.editor_foreground),
          ("editor_active_line", colors.editor_active_line),
          ("editor_line_number", colors.editor_line_number),
          (
            "editor_active_line_number",
            colors.editor_active_line_number,
          ),
          ("editor_invisible", colors.editor_invisible),
        ],
      ),
      (
        "Tabs & Bars",
        vec![
          ("tab_bar", colors.tab_bar),
          ("tab_bar_segmented", colors.tab_bar_segmented),
          ("tab_foreground", colors.tab_foreground),
          ("tab_active", colors.tab_active),
          ("tab_active_foreground", colors.tab_active_foreground),
          ("title_bar", colors.title_bar),
          ("tiles", colors.tiles),
          ("drag_border", colors.drag_border),
          ("drop_target", colors.drop_target),
        ],
      ),
      (
        "Scrollbar",
        vec![
          ("scrollbar", colors.scrollbar),
          ("scrollbar", colors.scrollbar),
        ],
      ),
    ]
    .into_iter()
    .chain(syntax_sections(theme))
    .collect::<Vec<_>>();

    WindowBorder::new().child(
      v_flex()
        .size_full()
        .min_h_0()
        .child(
          TitleBar::new()
            .title("Woocraft Theme Palette")
            .zoom_button(true),
        )
        .child(
          Scroll::vertical().flex_1().min_h_0().child(
            v_flex()
              .p_6()
              .gap_6()
              .child(
                h_flex()
                  .items_center()
                  .justify_between()
                  .child(div().text_xl().font_semibold().child("Theme Palette"))
                  .child(
                    h_flex()
                      .gap_2()
                      .child(
                        Button::new("theme-light")
                          .label("Light")
                          .selected(!is_dark)
                          .small()
                          .on_click(|_, _, cx| Theme::set_mode(ThemeMode::Light, cx)),
                      )
                      .child(
                        Button::new("theme-dark")
                          .label("Dark")
                          .selected(is_dark)
                          .small()
                          .on_click(|_, _, cx| Theme::set_mode(ThemeMode::Dark, cx)),
                      ),
                  ),
              )
              .child(
                div()
                  .text_xs()
                  .text_color(cx.theme().muted_foreground)
                  .child(format!(
                    "tokens: primary={}° accent={}° secondary={}° chroma={} (solved l/d {:.1}/{:.1}) \
                   bg tone(l/d)={}/{} surface chroma={} \
                   | hues: error={}° warning={}° success={}° info={}°",
                    tokens.primary,
                    tokens.accent,
                    tokens.secondary,
                    tokens.chroma,
                    tokens.fill_chroma(false),
                    tokens.fill_chroma(true),
                    tokens.light_bg_tone,
                    tokens.dark_bg_tone,
                    tokens.surface_chroma,
                    tokens.error,
                    tokens.warning,
                    tokens.success,
                    tokens.info,
                  )),
              )
              .child(hue_bar(tokens, is_dark, cx))
              .children(
                sections
                  .into_iter()
                  .map(|(title, colors)| section(title, colors, cx)),
              ),
          ),
        ),
    )
  }
}

fn main() {
  gpui_platform::application()
    .with_assets(woocraft::Assets)
    .run(|cx: &mut App| {
      woocraft::init(cx).expect("failed to initialize woocraft");
      cx.activate(true);

      let bounds = Bounds::centered(None, GpuiSize::new(px(1100.), px(760.)), cx);
      cx.spawn(async move |cx| {
        let window = cx
          .open_window(
            WindowOptions {
              window_bounds: Some(WindowBounds::Windowed(bounds)),
              titlebar: Some(TitleBar::title_bar_options()),
              #[cfg(target_os = "linux")]
              window_background: gpui::WindowBackgroundAppearance::Transparent,
              #[cfg(target_os = "linux")]
              window_decorations: Some(gpui::WindowDecorations::Client),
              ..Default::default()
            },
            PaletteWindow::view,
          )
          .await
          .expect("open palette window failed");

        window
          .update(cx, |_, window, _| {
            window.activate_window();
            window.set_window_title("Woocraft Theme Palette");
          })
          .expect("update palette window failed");
      })
      .detach();
    });
}
