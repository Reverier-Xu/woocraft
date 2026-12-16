//! The 2-D sampling plane: which two axes it shows, the bitmap that represents
//! it, and the painting of that bitmap, its axes and its gamut boundaries.

use super::*;

/// Which two axes a plane shows.
///
/// The picker has four sliders; each pair of them spans a plane. Showing one
/// plane at a time keeps the popover readable — three 2-D charts next to four
/// sliders is a wall of colour — while still answering "where am I" for
/// whichever axis the user is currently moving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PlaneKind {
  /// Hue across, chroma up.
  HueChroma,
  /// Hue across, tone up.
  HueTone,
  /// Chroma across, tone up.
  ChromaTone,
}

impl PlaneKind {
  /// The plane to show while `channel` is being dragged.
  ///
  /// It is the plane that holds the dragged axis *fixed* and draws the other
  /// two. Two reasons: it shows where the value sits within the dimensions the
  /// drag is not changing, and — because the bitmap only depends on the fixed
  /// axis — the whole gesture reuses one bitmap instead of rebuilding it on
  /// every move.
  pub(super) fn for_channel(channel: PickerChannel) -> Self {
    match channel {
      PickerChannel::Tone => Self::HueChroma,
      PickerChannel::Chroma => Self::HueTone,
      PickerChannel::Hue => Self::ChromaTone,
      // Alpha has no plane of its own; fall back to the default view.
      PickerChannel::Alpha => Self::HueChroma,
    }
  }

  /// The axis this plane holds constant.
  pub(super) fn fixed_axis(self) -> PlaneAxis {
    match self {
      Self::HueChroma => PlaneAxis::Tone,
      Self::HueTone => PlaneAxis::Chroma,
      Self::ChromaTone => PlaneAxis::Hue,
    }
  }

  /// Axis ranges as `(horizontal, vertical)`.
  fn axes(self) -> ((PlaneAxis, f32), (PlaneAxis, f32)) {
    match self {
      Self::HueChroma => ((PlaneAxis::Hue, HUE_MAX), (PlaneAxis::Chroma, CHROMA_MAX)),
      Self::HueTone => ((PlaneAxis::Hue, HUE_MAX), (PlaneAxis::Tone, TONE_MAX)),
      Self::ChromaTone => ((PlaneAxis::Chroma, CHROMA_MAX), (PlaneAxis::Tone, TONE_MAX)),
    }
  }
}

/// One axis of a plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PlaneAxis {
  Hue,
  Chroma,
  Tone,
}

/// A sampled plane: an RGBA bitmap plus the mask of which pixels are outside
/// each gamut.
///
/// The bitmap exists so the plane costs one draw instead of one per sample.
/// `PlaneResolution` pixels squared is a few hundred thousand conversions when
/// the tone changes and nothing at all on every other frame, whereas painting
/// per sample made a drag stutter.
/// Everything a sampled plane depends on: the value of the axis it holds
/// fixed, and the size it is drawn at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PlaneKey {
  fixed_value: u32,
  width: usize,
  height: usize,
  preview: bool,
}

/// A queued plane sample: what the worker needs to build the bitmap plus the
/// key the result should be stored under.
#[derive(Clone, Copy)]
pub(super) struct PlaneRequest {
  pub(super) kind: PlaneKind,
  pub(super) key: PlaneKey,
  pub(super) current: ColorPickerHct,
  /// Display bitmap size (the plane's stored dimensions).
  pub(super) width: usize,
  pub(super) height: usize,
  /// Size to run the expensive colour sweep at before upsampling.
  pub(super) sample_width: usize,
  pub(super) sample_height: usize,
}

/// Upper bound for one plane axis, in pixels. A plane is a smooth gradient, so
/// sampling beyond this buys nothing visually while a 2×/3× display would turn
/// it into hundreds of thousands of CAM16 inverses. The bitmap is upscaled to
/// the plot by paint.
const MAX_PLANE_SIDE: usize = 256;

/// Lower bound used while a channel is being dragged. A full sweep is too slow
/// to follow pointer moves, so the live slice is sampled at a smaller size,
/// bilinearly upsampled to the display size, and then re-sampled at full
/// resolution once the drag ends.
const DRAG_PLANE_SIDE: usize = 96;

/// Caps a requested plane resolution to `max_side` per axis, preserving the
/// aspect ratio by scaling the larger axis down.
pub(super) fn capped_plane_size(width: usize, height: usize, max_side: usize) -> (usize, usize) {
  let (width, height) = (width.max(1), height.max(1));
  let largest = width.max(height);
  if largest <= max_side {
    return (width, height);
  }
  let scale = max_side as f64 / largest as f64;
  (
    ((width as f64 * scale).round().max(1.0)) as usize,
    ((height as f64 * scale).round().max(1.0)) as usize,
  )
}

/// The bitmap resolution for a plane request: `(paint_size, sample_size)`.
///
/// `paint_size` is the capped display resolution and stays stable during a
/// drag. While dragging, `sample_size` is smaller so slices keep arriving; the
/// worker upsamples that slice to `paint_size` with bilinear interpolation,
/// and the drag end re-samples at full `paint_size`.
pub(super) fn plane_sizes(
  width: usize, height: usize, dragging: bool,
) -> ((usize, usize), (usize, usize)) {
  let paint = capped_plane_size(width, height, MAX_PLANE_SIDE);
  if dragging {
    let sample = capped_plane_size(paint.0, paint.1, DRAG_PLANE_SIDE);
    (paint, sample)
  } else {
    (paint, paint)
  }
}

/// The cache key and slot for a plane. The key depends only on the axis the
/// plane holds *fixed* — sweeping a drawn axis reuses the bitmap — plus the
/// display size and whether it is a drag-time preview.
pub(super) fn plane_key(
  kind: PlaneKind, current: &ColorPickerHct, width: usize, height: usize, preview: bool,
) -> (PlaneKey, usize) {
  let fixed_value = match kind.fixed_axis() {
    PlaneAxis::Hue => current.hue,
    PlaneAxis::Chroma => current.chroma,
    PlaneAxis::Tone => current.tone,
  };
  let key = PlaneKey {
    fixed_value: fixed_value.to_bits(),
    width,
    height,
    preview,
  };
  let slot = match kind {
    PlaneKind::HueChroma => 0,
    PlaneKind::HueTone => 1,
    PlaneKind::ChromaTone => 2,
  };
  (key, slot)
}

type ContourPoint = [f32; 2];
type ContourPolyline = Vec<ContourPoint>;

pub(super) struct Plane {
  pub(super) width: usize,
  pub(super) height: usize,
  /// Premultiplied RGBA, row-major, top row first.
  pub(super) rgba: Vec<u8>,
  /// Encoded signed sRGB/Display-P3 gamut fields: `0..=255`, with `128` as the
  /// boundary. Bilinear interpolation preserves the boundary position instead
  /// of quantising it back to the sample grid.
  srgb_gamut: Vec<u8>,
  p3_gamut: Vec<u8>,
  /// Smooth gamut boundary polylines in normalized `0..=1` plane coordinates.
  pub(super) srgb_contours: Vec<ContourPolyline>,
  pub(super) p3_contours: Vec<ContourPolyline>,
}

/// Room the axis labels take out of the plane box, in em.
///
/// The plot is inset by this much on the left and bottom edge, so the sampling
/// and the painting use the same rectangle.
const AXIS_INSET_EM: f32 = 1.5;

/// Line box of one label at the system type size, in em.
///
/// GPUI's default `line_height` is the golden ratio times the font size, which
/// is what a plain text element lays out as here.
const LABEL_LINE_EM: f32 = 1.618;
/// Gap inside a slider row, and under the plane's title.
pub(super) const ROW_GAP_EM: f32 = 0.25;
/// Room the slider track reserves on top of its own `Size::track_height`
/// (1.25em), for the border and the thumb overhang.
pub(super) const TRACK_PAD_EM: f32 = 0.5;
/// Total height of a slider track, in em.
const TRACK_EM: f32 = 1.25 + TRACK_PAD_EM;
/// Gap between the four slider rows.
pub(super) const SLIDERS_GAP_EM: f32 = 0.5;

/// Height of the slider column: four rows plus the gaps between them.
const SLIDERS_HEIGHT_EM: f32 = 4.0 * (LABEL_LINE_EM + ROW_GAP_EM + TRACK_EM) + 3.0 * SLIDERS_GAP_EM;

/// Side of the 2-D plane's box, in em.
///
/// Square — the chart plots two equal-weight axes, so an oblong box would
/// distort the shape of the gamut boundary — and sized so the *column* on the
/// right ends level with the sliders on the left. The plane's own title and the
/// gap under it sit above the box, which is why the side is the slider column
/// height minus one label line and one gap. Deriving it here keeps the two
/// columns from drifting apart whenever a slider row changes.
const PLANE_SIDE: Rems = rems(SLIDERS_HEIGHT_EM - LABEL_LINE_EM - ROW_GAP_EM);

/// Tolerance used when deciding whether a sample is inside a gamut.
const GAMUT_SLACK: f64 = 1e-3;

/// Encodes a signed gamut margin (`> 0` inside, `< 0` outside) into the `u8`
/// field the contour extractor works on. The tolerance is folded into the zero
/// point so byte `128` is exactly the boundary the inside test uses.
fn encode_gamut_margin(margin: f64) -> u8 {
  (((margin + GAMUT_SLACK).clamp(-1.0, 1.0) * 0.5 + 0.5) * 255.0).round() as u8
}

/// Distance from a linear RGB triple to its gamut boundary: positive inside,
/// negative outside. Taking the minimum over channels gives a continuous field
/// through the boundary rather than a boolean step.
fn gamut_margin(linear: [f64; 3]) -> f64 {
  linear
    .into_iter()
    .map(|channel| channel.min(1.0 - channel))
    .fold(f64::INFINITY, f64::min)
}

impl Plane {
  /// A fully transparent plane of the given size, used for the first paint
  /// before any slice for the slot has been sampled.
  pub(super) fn empty(width: usize, height: usize) -> Self {
    let (width, height) = (width.max(1), height.max(1));
    Self {
      width,
      height,
      rgba: vec![0u8; width * height * 4],
      srgb_gamut: vec![0u8; width * height],
      p3_gamut: vec![0u8; width * height],
      srgb_contours: Vec::new(),
      p3_contours: Vec::new(),
    }
  }

  /// Builds the vector contour polylines for this plane's gamut fields.
  fn finish(mut self) -> Self {
    self.srgb_contours = gamut_contours(&self.srgb_gamut, self.width, self.height);
    self.p3_contours = gamut_contours(&self.p3_gamut, self.width, self.height);
    self
  }

  /// Bilinearly upsamples this plane to `width × height` and builds smoothed
  /// gamut contours.
  ///
  /// Drag-time slices are sampled at a smaller size for responsiveness; this
  /// smooths the colour bitmap and the scalar gamut fields up to the display
  /// resolution so the chart does not look blocky while the gesture is in
  /// flight, and extracts the boundary lines as vector polylines so paint can
  /// stroke them smoothly.
  pub(super) fn resized(self, width: usize, height: usize) -> Self {
    let width = width.max(1);
    let height = height.max(1);
    if (self.width, self.height) == (width, height) {
      return self.finish();
    }

    let x_steps: Vec<(usize, usize, f32)> = (0..width)
      .map(|col| {
        let fx = ((col as f32 + 0.5) * self.width as f32 / width as f32 - 0.5)
          .clamp(0.0, (self.width - 1) as f32);
        let x0 = fx.floor() as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        (x0, x1, fx - x0 as f32)
      })
      .collect();

    let mut rgba = vec![0u8; width * height * 4];
    let mut srgb_gamut = vec![0u8; width * height];
    let mut p3_gamut = vec![0u8; width * height];

    for row in 0..height {
      let fy = ((row as f32 + 0.5) * self.height as f32 / height as f32 - 0.5)
        .clamp(0.0, (self.height - 1) as f32);
      let y0 = fy.floor() as usize;
      let y1 = (y0 + 1).min(self.height - 1);
      let wy = fy - y0 as f32;

      let row0 = y0 * self.width;
      let row1 = y1 * self.width;
      let out_row = row * width;

      for (col, &(x0, x1, wx)) in x_steps.iter().enumerate() {
        let i00 = row0 + x0;
        let i01 = row0 + x1;
        let i10 = row1 + x0;
        let i11 = row1 + x1;
        let out = out_row + col;

        let sample = |values: &[u8], stride: usize, offsets: [usize; 4]| -> u8 {
          let i00 = i00 * stride + offsets[0];
          let i01 = i01 * stride + offsets[1];
          let i10 = i10 * stride + offsets[2];
          let i11 = i11 * stride + offsets[3];
          let top = values[i00] as f32 + (values[i01] as f32 - values[i00] as f32) * wx;
          let bottom = values[i10] as f32 + (values[i11] as f32 - values[i10] as f32) * wx;
          (top + (bottom - top) * wy).round().clamp(0.0, 255.0) as u8
        };

        let out_offset = out * 4;
        rgba[out_offset] = sample(&self.rgba, 4, [0, 0, 0, 0]);
        rgba[out_offset + 1] = sample(&self.rgba, 4, [1, 1, 1, 1]);
        rgba[out_offset + 2] = sample(&self.rgba, 4, [2, 2, 2, 2]);
        rgba[out_offset + 3] = sample(&self.rgba, 4, [3, 3, 3, 3]);

        srgb_gamut[out] = sample(&self.srgb_gamut, 1, [0, 0, 0, 0]);
        p3_gamut[out] = sample(&self.p3_gamut, 1, [0, 0, 0, 0]);
      }
    }

    Self {
      width,
      height,
      rgba,
      srgb_gamut,
      p3_gamut,
      srgb_contours: Vec::new(),
      p3_contours: Vec::new(),
    }
    .finish()
  }

  /// Samples the plane at the picker's current position.
  ///
  /// `current` fills the axes this plane does not show, so the bitmap is a
  /// slice through the actual colour space rather than through some fixed
  /// origin.
  pub(super) fn sample(
    kind: PlaneKind, current: ColorPickerHct, width: usize, height: usize,
  ) -> Self {
    let ((x_axis, x_max), (y_axis, y_max)) = kind.axes();
    let (width, height) = (width.max(1), height.max(1));
    let conditions = ViewingConditions::default();

    let mut rgba = vec![0u8; width * height * 4];
    let mut srgb_gamut = vec![0u8; width * height];
    let mut p3_gamut = vec![0u8; width * height];

    for row in 0..height {
      // Row 0 is the top of the bitmap, which is the *maximum* of the vertical
      // axis.
      let y_value = (1.0 - (row as f64 + 0.5) / height as f64) * f64::from(y_max);
      for col in 0..width {
        let x_value = (col as f64 + 0.5) / width as f64 * f64::from(x_max);

        // Start from the fixed axis only: the two drawn axes are overwritten
        // below, so seeding them from `current` would make the bitmap depend on
        // values it does not show.
        let (mut hue, mut chroma, mut tone) = match kind.fixed_axis() {
          PlaneAxis::Hue => (f64::from(current.hue), 0.0, 0.0),
          PlaneAxis::Chroma => (0.0, f64::from(current.chroma), 0.0),
          PlaneAxis::Tone => (0.0, 0.0, f64::from(current.tone)),
        };
        match x_axis {
          PlaneAxis::Hue => hue = x_value,
          PlaneAxis::Chroma => chroma = x_value,
          PlaneAxis::Tone => tone = x_value,
        }
        match y_axis {
          PlaneAxis::Hue => hue = y_value,
          PlaneAxis::Chroma => chroma = y_value,
          PlaneAxis::Tone => tone = y_value,
        }

        // One CAM16 inverse, no HCT solve: the solve finds the nearest
        // *displayable* colour, which is the one thing this view must not do —
        // it has to show what was asked for, and separately whether that was
        // displayable.
        let xyz = Cam16::xyz_from_hct(tone, chroma, hue, &conditions);
        let linear = woocraft_colors::linear_srgb(xyz);
        let srgb_margin = gamut_margin(linear);
        let inside = srgb_margin >= -GAMUT_SLACK;
        let p3_margin = gamut_margin(woocraft_colors::linear_p3(xyz));

        let index = row * width + col;
        srgb_gamut[index] = encode_gamut_margin(srgb_margin);
        p3_gamut[index] = encode_gamut_margin(p3_margin);

        // Outside sRGB the sample is drawn clamped and dimmed, so the shape of
        // what the display cannot show is visible rather than blank.
        let alpha = if inside { 255u8 } else { 90 };
        let offset = index * 4;
        rgba[offset] = to_byte(delinearize(linear[0]));
        rgba[offset + 1] = to_byte(delinearize(linear[1]));
        rgba[offset + 2] = to_byte(delinearize(linear[2]));
        rgba[offset + 3] = alpha;
      }
    }

    Self {
      width,
      height,
      rgba,
      srgb_gamut,
      p3_gamut,
      srgb_contours: Vec::new(),
      p3_contours: Vec::new(),
    }
  }
}

/// Extracts iso-contour polylines of a scalar gamut field using marching
/// squares, so the boundary is drawn as an anti-aliased vector stroke instead
/// of a staircase of cells.
fn gamut_contours(field: &[u8], width: usize, height: usize) -> Vec<ContourPolyline> {
  if width < 2 || height < 2 || field.len() < width * height {
    return Vec::new();
  }

  const INSIDE: u8 = 128;
  const THRESHOLD: f32 = 127.5;
  let scale_x = 1.0 / width as f32;
  let scale_y = 1.0 / height as f32;
  let crossing =
    |a: u8, b: u8| -> f32 { ((THRESHOLD - a as f32) / (b as f32 - a as f32)).clamp(0.0, 1.0) };

  let mut segments: Vec<(ContourPoint, ContourPoint)> = Vec::new();
  for row in 0..height - 1 {
    for col in 0..width - 1 {
      let top_left = field[row * width + col];
      let top_right = field[row * width + col + 1];
      let bottom_left = field[(row + 1) * width + col];
      let bottom_right = field[(row + 1) * width + col + 1];

      let inside_tl = top_left >= INSIDE;
      let inside_tr = top_right >= INSIDE;
      let inside_bl = bottom_left >= INSIDE;
      let inside_br = bottom_right >= INSIDE;
      if inside_tl == inside_tr && inside_tr == inside_br && inside_br == inside_bl {
        continue;
      }

      let fx = col as f32 + 0.5;
      let fy = row as f32 + 0.5;
      let mut points = [[0.0f32; 2]; 4];
      let mut count = 0usize;
      if inside_tl != inside_tr {
        points[count] = [(fx + crossing(top_left, top_right)) * scale_x, fy * scale_y];
        count += 1;
      }
      if inside_tr != inside_br {
        points[count] = [
          (fx + 1.0) * scale_x,
          (fy + crossing(top_right, bottom_right)) * scale_y,
        ];
        count += 1;
      }
      if inside_bl != inside_br {
        points[count] = [
          (fx + crossing(bottom_left, bottom_right)) * scale_x,
          (fy + 1.0) * scale_y,
        ];
        count += 1;
      }
      if inside_tl != inside_bl {
        points[count] = [
          fx * scale_x,
          (fy + crossing(top_left, bottom_left)) * scale_y,
        ];
        count += 1;
      }

      match count {
        2 => segments.push((points[0], points[1])),
        4 => {
          let index = u8::from(inside_tl)
            | (u8::from(inside_tr) << 1)
            | (u8::from(inside_bl) << 2)
            | (u8::from(inside_br) << 3);
          let center_inside =
            top_left as u16 + top_right as u16 + bottom_left as u16 + bottom_right as u16 >= 510;
          let around_tl_br = (index == 6 && center_inside) || (index == 9 && !center_inside);
          if around_tl_br {
            segments.push((points[3], points[0]));
            segments.push((points[1], points[2]));
          } else {
            segments.push((points[0], points[1]));
            segments.push((points[2], points[3]));
          }
        }
        _ => {}
      }
    }
  }

  trace_contours(segments)
}

/// Joins marching-squares segments into continuous polylines so the stroke has
/// clean joins and caps.
fn trace_contours(segments: Vec<(ContourPoint, ContourPoint)>) -> Vec<ContourPolyline> {
  use std::collections::HashMap;

  fn key(point: &ContourPoint) -> (u32, u32) {
    (point[0].to_bits(), point[1].to_bits())
  }

  let mut adjacency: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
  for (index, (a, b)) in segments.iter().enumerate() {
    adjacency.entry(key(a)).or_default().push(index);
    adjacency.entry(key(b)).or_default().push(index);
  }

  let mut used = vec![false; segments.len()];
  let mut lines = Vec::new();
  for start in 0..segments.len() {
    if used[start] {
      continue;
    }
    used[start] = true;
    let mut chain = vec![segments[start].0, segments[start].1];

    loop {
      let tail = *chain.last().unwrap();
      let Some(next) = adjacency
        .get(&key(&tail))
        .and_then(|indices| indices.iter().find(|&&i| !used[i]).copied())
      else {
        break;
      };
      used[next] = true;
      let (a, b) = segments[next];
      let next_point = if key(&a) == key(&tail) { b } else { a };
      chain.push(next_point);
      if key(&next_point) == key(&chain[0]) {
        break;
      }
    }

    loop {
      let head = chain[0];
      let Some(previous) = adjacency
        .get(&key(&head))
        .and_then(|indices| indices.iter().find(|&&i| !used[i]).copied())
      else {
        break;
      };
      used[previous] = true;
      let (a, b) = segments[previous];
      let previous_point = if key(&b) == key(&head) { a } else { b };
      chain.insert(0, previous_point);
      if key(&previous_point) == key(chain.last().unwrap()) {
        break;
      }
    }

    lines.push(chain);
  }
  lines
}

/// Strokes the gamut boundary polylines over the plane bitmap.
fn paint_gamut_contours(
  contours: &[ContourPolyline], color: Hsla, plot: Bounds<Pixels>, window: &mut Window,
) {
  if contours.is_empty() {
    return;
  }
  let mut builder = PathBuilder::stroke(px(1.0));
  for line in contours {
    let Some(first) = line.first() else {
      continue;
    };
    builder.move_to(point(
      plot.origin.x + plot.size.width * first[0],
      plot.origin.y + plot.size.height * first[1],
    ));
    for coord in &line[1..] {
      builder.line_to(point(
        plot.origin.x + plot.size.width * coord[0],
        plot.origin.y + plot.size.height * coord[1],
      ));
    }
  }
  match builder.build() {
    Ok(path) => window.paint_path(path, color),
    Err(error) => {
      tracing::warn!(%error, "woocraft: failed to build the color picker gamut contour");
    }
  }
}

/// A clamped `0..=1` channel as an 8-bit value.
fn to_byte(value: f64) -> u8 {
  (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The sRGB transfer function, for turning linear channels back into display
/// values. Clamped, because the plane paints clamped colours.
fn delinearize(linear: f64) -> f64 {
  let value = linear.clamp(0.0, 1.0);
  if value <= 0.003_130_8 {
    value * 12.92
  } else {
    1.055 * value.powf(1.0 / 2.4) - 0.055
  }
}

/// The plot rectangle inside a plane box: the box minus the axis labels.
///
/// Sampling and painting both go through this, so the bitmap cannot end up a
/// pixel off the area it is drawn into.
fn plot_size(bounds: gpui::Size<Pixels>, window: &Window) -> gpui::Size<Pixels> {
  let inset = rems(AXIS_INSET_EM).to_pixels(window.rem_size());
  gpui::size(
    (bounds.width - inset).max(px(1.)),
    (bounds.height - inset).max(px(1.)),
  )
}

/// Paints the hue/chroma plane, its axes and both gamut boundaries.
fn paint_plane(
  plane: &Plane, kind: PlaneKind, current: ColorPickerHct, tier: Size, bounds: Bounds<Pixels>,
  window: &mut Window, cx: &mut App,
) {
  let rem_size = window.rem_size();
  // Room for the axis labels, which are at the system's single type size. The
  // sampler goes through the same helper, so the bitmap is sampled at exactly
  // the size it is painted.
  let axis_inset = rems(AXIS_INSET_EM).to_pixels(rem_size);
  let plot = Bounds::new(
    point(bounds.origin.x + axis_inset, bounds.origin.y),
    plot_size(bounds.size, window),
  );

  // One textured quad for the whole plane. gpui's `RenderImage` wants BGRA, and
  // the bitmap is built RGBA, so the swap happens here rather than in the
  // sampler.
  let mut bgra = plane.rgba.clone();
  for pixel in bgra.as_chunks_mut::<4>().0 {
    pixel.swap(0, 2);
  }
  let buffer = image::RgbaImage::from_raw(plane.width as u32, plane.height as u32, bgra)
    .expect("plane bitmap is width * height * 4 bytes");
  let image = std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(buffer)]));
  window
    .paint_image(plot, plot, gpui::Corners::default(), image, 0, false)
    .ok();

  // Gamut boundaries: vector contours extracted from the interpolated scalar
  // gamut fields, stroked over the bitmap so the lines stay smooth at any
  // display scale.
  let srgb_color = cx.theme().foreground.opacity(crate::opacity::QUIET);
  let p3_color = cx.theme().info.opacity(crate::opacity::QUIET);
  paint_gamut_contours(&plane.srgb_contours, srgb_color, plot, window);
  paint_gamut_contours(&plane.p3_contours, p3_color, plot, window);

  // Axes.
  let axis = cx.theme().border;
  window.paint_quad(fill(
    Bounds::new(
      point(plot.origin.x, plot.bottom()),
      size(plot.size.width, px(1.)),
    ),
    axis,
  ));
  window.paint_quad(fill(
    Bounds::new(plot.origin, size(px(1.), plot.size.height)),
    axis,
  ));

  // Current position.
  let ((x_axis, x_max), (y_axis, y_max)) = kind.axes();
  let marker_x = plot.origin.x + plot.size.width * (axis_value(x_axis, current) / x_max);
  let marker_y = plot.bottom() - plot.size.height * (axis_value(y_axis, current) / y_max);
  let ring = Bounds::new(
    point(marker_x - px(4.), marker_y - px(4.)),
    size(px(8.), px(8.)),
  );
  window.paint_quad(
    fill(ring, Hsla::transparent_black())
      .border_widths(px(2.))
      .border_color(cx.theme().foreground),
  );

  // Axis labels use the same size as every other label in the system; the room
  // they need is taken out of the plot instead of out of the type scale.
  let mut text_style = window.text_style();
  text_style.color = cx.theme().muted_foreground;
  text_style.font_size = tier.text_size().into();
  let font_size = text_style.font_size.to_pixels(rem_size);
  let draw_label = |window: &mut Window, text: &str, at: Point<Pixels>, cx: &mut App| {
    let runs = [text_style.to_run(text.len())];
    let shaped = window
      .text_system()
      .shape_line(text.to_string().into(), font_size, &runs, None);
    shaped
      .paint(at, font_size, TextAlign::Left, None, window, cx)
      .ok();
  };

  draw_label(
    window,
    &axis_label(x_axis, 0.0),
    point(plot.origin.x, plot.bottom() + px(1.)),
    cx,
  );
  draw_label(
    window,
    &axis_label(x_axis, x_max),
    point(plot.right() - px(28.), plot.bottom() + px(1.)),
    cx,
  );
  draw_label(
    window,
    axis_name(y_axis),
    point(plot.origin.x - axis_inset + px(1.), plot.origin.y),
    cx,
  );
  draw_label(
    window,
    &axis_label(y_axis, y_max),
    point(plot.origin.x - axis_inset + px(1.), plot.origin.y - px(6.)),
    cx,
  );
}

/// The current value of one plane axis.
fn axis_value(axis: PlaneAxis, current: ColorPickerHct) -> f32 {
  match axis {
    PlaneAxis::Hue => current.hue,
    PlaneAxis::Chroma => current.chroma,
    PlaneAxis::Tone => current.tone,
  }
}

/// The short name of an axis, for the vertical label.
fn axis_name(axis: PlaneAxis) -> &'static str {
  match axis {
    PlaneAxis::Hue => "H",
    PlaneAxis::Chroma => "C",
    PlaneAxis::Tone => "T",
  }
}

/// A tick label for one end of an axis.
fn axis_label(axis: PlaneAxis, value: f32) -> String {
  match axis {
    PlaneAxis::Hue => format!("{value:.0}°"),
    _ => format!("{value:.0}"),
  }
}

pub(super) fn render_plane(
  state: &Entity<ColorPickerState>, current: ColorPickerHct, kind: PlaneKind, size: Size,
  cx: &mut App,
) -> impl IntoElement {
  let label = cx.theme().muted_foreground;
  let title = match kind {
    PlaneKind::HueChroma => "color_picker.plane_hc",
    PlaneKind::HueTone => "color_picker.plane_ht",
    PlaneKind::ChromaTone => "color_picker.plane_ct",
  };

  let state_for_prepaint = state.clone();
  v_flex()
    .flex_none()
    .gap(rems(ROW_GAP_EM))
    .child(
      div()
        .text_size(size.text_size())
        .text_color(label)
        .child(t!(title)),
    )
    // Square: the plane is a chart of two equal-weight axes, so an oblong box
    // would distort the shape of the gamut boundary. The side is fixed rather
    // than derived from the column, because the popover's height follows the
    // four slider rows and stretching to it is what made the chart a sliver.
    .child(
      div()
        .size(PLANE_SIDE)
        .relative()
        .rounded(cx.theme().radius)
        .overflow_hidden()
        .border_1()
        .border_color(cx.theme().border)
        .child(
          canvas(
            move |bounds, window, cx| {
              // Sample at the plot's device resolution: the bitmap then maps
              // 1:1 onto the pixels that are painted, so the gamut boundary is
              // as sharp as the display allows instead of a fixed bitmap
              // stretched to the box.
              let plot = plot_size(bounds.size, window);
              let scale = f64::from(window.scale_factor());
              let width = (f64::from(plot.width) * scale).ceil().max(1.0) as usize;
              let height = (f64::from(plot.height) * scale).ceil().max(1.0) as usize;
              state_for_prepaint
                .update(cx, |state, cx| state.request_plane(kind, width, height, cx))
            },
            move |bounds, plane, window, cx| {
              paint_plane(&plane, kind, current, size, bounds, window, cx);
            },
          )
          .absolute()
          .size_full(),
        ),
    )
}
