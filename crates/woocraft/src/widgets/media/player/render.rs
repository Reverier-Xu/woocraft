//! Frame → gpui image conversion for the software stage.

use super::*;

/// Converts a decoded frame into the gpui image the software stage paints.
///
/// The frame's `Arc<[u8]>` buffer is recovered in place (`Arc::try_unwrap`)
/// rather than copied: the render thread already dropped its reference, so the
/// UI thread is the sole owner and `image::RgbaImage::from_raw` adopts the same
/// allocation. The copy fallback exists only for the impossible case of a
/// second frame reference surviving to this point.
pub(super) fn render_image(frame: Arc<VideoFrame>) -> Arc<RenderImage> {
  let (width, height, rgba) = match Arc::try_unwrap(frame) {
    Ok(VideoFrame {
      width,
      height,
      rgba,
    }) => (
      width,
      height,
      Arc::try_unwrap(rgba).unwrap_or_else(|shared| shared.to_vec()),
    ),
    Err(shared) => (shared.width, shared.height, shared.rgba.to_vec()),
  };
  let buffer =
    image::RgbaImage::from_raw(width, height, rgba).unwrap_or_else(|| image::RgbaImage::new(1, 1));
  Arc::new(RenderImage::new([image::Frame::new(buffer)]))
}
