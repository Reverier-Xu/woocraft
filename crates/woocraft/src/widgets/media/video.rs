//! Software video output.
//!
//! mpv's render API is asked for RGBA frames instead of a GPU context, so video
//! output works on every platform gpui runs on, without an OpenGL/EGL/WGL
//! context of our own and without sharing textures across graphics APIs. Frames
//! are produced on a dedicated thread and handed to the UI through a bounded
//! channel owned by the [`Player`](super::player::Player): a slow or hidden
//! window drops frames instead of growing memory.
//!
//! This is one half of the player's two video transports. Its sibling
//! `gpu.rs` (Linux) renders mpv straight into a gpui composition surface
//! through GL, with no CPU copy; the player negotiates between the two and
//! falls back to this one wherever the GL path cannot run. See
//! `docs/media-gpu.md` for the full map.

use std::{
  ffi::c_void,
  sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, RecvTimeoutError},
  },
  thread,
  time::Duration,
};

use anyhow::{Context as _, Result, anyhow, bail};
use async_channel::Sender;
use libmpv2::Mpv;
use libmpv2_sys as sys;

use super::event::PlayerEvent;

/// Lower bound for one render axis: mpv's software renderer needs a span of at
/// least two pixels per axis to produce a meaningful frame. The view checks
/// against it too, so a collapsed stage sends no request at all instead of one
/// that the output would clamp back up to this minimum.
pub(crate) const MIN_RENDER_SIZE: u32 = 2;
/// Upper bound for one render axis: an 8192 x 8192 RGBA buffer is already
/// 256 MiB, which dwarfs any surface a design-system view is meant to fill.
const MAX_RENDER_SIZE: u32 = 8192;

/// One decoded frame, top-down, 8-bit RGBA.
#[derive(Clone)]
pub struct VideoFrame {
  /// Frame width in pixels.
  pub width: u32,
  /// Frame height in pixels.
  pub height: u32,
  /// `width * height * 4` bytes of RGBA. Shared as an `Arc` so the render
  /// thread hands the buffer off and the UI thread takes it back without
  /// either side copying a full frame per frame.
  pub rgba: Arc<Vec<u8>>,
}

impl std::fmt::Debug for VideoFrame {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("VideoFrame")
      .field("width", &self.width)
      .field("height", &self.height)
      .field("bytes", &self.rgba.len())
      .finish()
  }
}

/// A running software video output.
///
/// Dropping it stops the render thread; the frame channel lives on with the
/// player, which owns it, so a later output can publish to the same pump.
pub struct VideoOutput {
  sizes: mpsc::Sender<(u32, u32)>,
  shutdown: Arc<AtomicBool>,
  thread: Option<thread::JoinHandle<()>>,
}

impl VideoOutput {
  /// Starts producing frames for `mpv`, scaled to `width` x `height` and
  /// published on `frames` — the player's stable frame channel. A fatal
  /// failure on the render thread is reported once through `events`, the
  /// player's own [`PlayerEvent`] channel, so a dead output does not leave
  /// the stage silently empty.
  pub(crate) fn start(
    mpv: Arc<Mpv>, width: u32, height: u32, frames: Sender<Arc<VideoFrame>>,
    events: Sender<PlayerEvent>,
  ) -> Result<Self> {
    let width = width.clamp(MIN_RENDER_SIZE, MAX_RENDER_SIZE);
    let height = height.clamp(MIN_RENDER_SIZE, MAX_RENDER_SIZE);
    let (size_tx, size_rx) = mpsc::channel::<(u32, u32)>();
    let shutdown = Arc::new(AtomicBool::new(false));

    // Player::new is synchronous: wait only for renderer and callback setup,
    // never for a first frame (which in turn needs the caller to load media).
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let thread_shutdown = shutdown.clone();
    let thread = thread::Builder::new()
      .name("woocraft-mpv-video".into())
      .spawn(move || {
        let (wake_tx, wake_rx) = mpsc::sync_channel(1);
        let mut params = [
          param(
            sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
            c"sw".as_ptr().cast_mut().cast(),
          ),
          param(0, std::ptr::null_mut()),
        ];
        // SAFETY: terminated params borrow a static API name. The player
        // joins any GL output first; software needs no graphics binding.
        let context = match unsafe { RenderContext::create(&mpv, &mut params, &wake_tx) } {
          Ok(context) => context,
          Err(error) => {
            let _ = ready_tx.send(Err(error));
            return;
          }
        };
        if ready_tx.send(Ok(())).is_err() {
          return;
        }
        if let Err(error) = render_loop(
          &context,
          (width, height),
          size_rx,
          wake_rx,
          frames,
          thread_shutdown,
        ) {
          tracing::warn!(%error, "woocraft: mpv video output stopped");
          // The player keeps `video` pointing at this output and has no
          // window-less way to learn the thread died, so the stage would
          // stay on its placeholder forever with no report. Report once
          // through the same channel every other player error flows through.
          // Best-effort: the channel is bounded and the UI may already be
          // gone, so this must not block the render thread at teardown.
          let _ = events.try_send(PlayerEvent::Error(format!(
            "the software video output stopped: {error:#}"
          )));
        }
      })
      .map_err(|error| anyhow!("failed to spawn the mpv video thread: {error}"))?;

    // Own the join handle before receiving so startup errors and panics
    // also shut down and join before the caller can start another renderer.
    let output = Self {
      sizes: size_tx,
      shutdown,
      thread: Some(thread),
    };
    ready_rx
      .recv()
      .context("software video thread stopped during startup")??;
    Ok(output)
  }

  pub(crate) fn is_running(&self) -> bool {
    self
      .thread
      .as_ref()
      .is_some_and(|thread| !thread.is_finished())
  }

  /// Requests a new render size, clamped per axis. Requests are coalesced on
  /// the render thread, so a burst of them allocates at most one buffer.
  ///
  /// A failed send means the render thread has already stopped and there is
  /// nobody left to resize for; the request is dropped rather than warned
  /// about on every paint of a player that is being torn down.
  pub(crate) fn request_size(&self, width: u32, height: u32) {
    let _ = self.sizes.send((
      width.clamp(MIN_RENDER_SIZE, MAX_RENDER_SIZE),
      height.clamp(MIN_RENDER_SIZE, MAX_RENDER_SIZE),
    ));
  }
}

impl Drop for VideoOutput {
  fn drop(&mut self) {
    self.shutdown.store(true, Ordering::SeqCst);
    if let Some(thread) = self.thread.take() {
      let _ = thread.join();
    }
  }
}

/// Thread-local owner for either backend. Keep both the core and the callback
/// target borrowed until free has stopped mpv's callbacks, even on unwind.
pub(super) struct RenderContext<'a> {
  pub(super) raw: *mut sys::mpv_render_context,
  _core: &'a Mpv,
  _wake: &'a mpsc::SyncSender<()>,
}

impl<'a> RenderContext<'a> {
  /// # Safety
  /// Supply a terminated mpv parameter list with valid backend data. No other
  /// renderer may exist on this core. For GL, keep the same context current
  /// and the procedure resolver valid from this call through the guard's drop.
  pub(super) unsafe fn create(
    mpv: &'a Mpv, params: &mut [sys::mpv_render_param], wake: &'a mpsc::SyncSender<()>,
  ) -> Result<Self> {
    let mut raw = std::ptr::null_mut();
    // SAFETY: the caller establishes the backend and parameter invariants;
    // the out pointer is writable and mpv is borrowed for the guard's life.
    let status =
      unsafe { sys::mpv_render_context_create(&mut raw, mpv.ctx.as_ptr(), params.as_mut_ptr()) };
    if status < 0 || raw.is_null() {
      bail!("mpv_render_context_create failed: {status}");
    }
    let context = Self {
      raw,
      _core: mpv,
      _wake: wake,
    };
    // SAFETY: create succeeded, and even the immediate callback observes a
    // live, shared SyncSender. The borrow prevents moving it until free.
    unsafe {
      sys::mpv_render_context_set_update_callback(
        raw,
        Some(wake_callback),
        std::ptr::from_ref(wake).cast_mut().cast(),
      )
    };
    Ok(context)
  }
}

impl Drop for RenderContext<'_> {
  fn drop(&mut self) {
    // SAFETY: unique successful create, freed once on the render thread,
    // before the callback target, core and any current GL binding go away.
    unsafe { sys::mpv_render_context_free(self.raw) };
  }
}

fn render_loop(
  context: &RenderContext<'_>, (mut width, mut height): (u32, u32),
  sizes: mpsc::Receiver<(u32, u32)>, wake_rx: mpsc::Receiver<()>, frames: Sender<Arc<VideoFrame>>,
  shutdown: Arc<AtomicBool>,
) -> Result<()> {
  let mut stride_bytes = width as usize * 4;

  // The pixel buffer belongs to this thread alone: size requests only ever
  // change `width` and `height` here, between renders, so every render call
  // sees a stride and a pointer that match the buffer it writes into.
  let mut buffer = vec![0u8; stride_bytes * height as usize];
  // Set when the size changed: one render without a new decoded frame, so a
  // resize is visible even while playback is paused.
  let mut force_render = false;
  // Consecutive render failures since the last success (or since the
  // first one): a persistent failure logs once, not per frame, and is
  // summarised on recovery or when the output stops below.
  let mut render_failures: u64 = 0;
  while !shutdown.load(Ordering::SeqCst) {
    match wake_rx.recv_timeout(Duration::from_millis(50)) {
      Ok(()) | Err(RecvTimeoutError::Timeout) => {}
      Err(RecvTimeoutError::Disconnected) => break,
    }

    // Keep only the newest queued size: a resize that overtakes an older
    // request must not allocate a buffer it would immediately replace.
    let mut requested = None;
    while let Ok(size) = sizes.try_recv() {
      requested = Some(size);
    }
    if let Some((new_width, new_height)) = requested.filter(|size| *size != (width, height)) {
      (width, height) = (new_width, new_height);
      stride_bytes = width as usize * 4;
      buffer = vec![0u8; stride_bytes * height as usize];
      force_render = true;
    }

    // SAFETY: only this thread calls the live software renderer.
    let flags = unsafe { sys::mpv_render_context_update(context.raw) };
    if flags & sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME as u64 == 0 && !force_render {
      continue;
    }
    force_render = false;

    // mpv documents this parameter as `int[2]`, not int64.
    let mut size: [i32; 2] = [width as i32, height as i32];
    // render.h requires four-byte alignment for rgb0. Vec<u8> itself
    // promises only byte alignment, even if most allocators give more.
    if !buffer.as_ptr().addr().is_multiple_of(4) {
      bail!("unaligned software video buffer");
    }
    let mut params = [
      param(
        sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
        size.as_mut_ptr().cast(),
      ),
      param(
        sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
        c"rgb0".as_ptr().cast_mut().cast(),
      ),
      param(
        sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
        std::ptr::from_mut(&mut stride_bytes).cast(),
      ),
      param(
        sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
        buffer.as_mut_ptr().cast(),
      ),
      param(0, std::ptr::null_mut()),
    ];

    // SAFETY: the thread owns this live renderer. The terminated params
    // reference int[2], a static C string, size_t stride, and an aligned,
    // exclusively writable buffer of stride * height bytes for this call.
    let status = unsafe { sys::mpv_render_context_render(context.raw, params.as_mut_ptr()) };
    if status < 0 {
      if render_failures == 0 {
        tracing::warn!(status, "woocraft: mpv_render_context_render failed");
      }
      render_failures += 1;
      continue;
    }
    if render_failures > 0 {
      tracing::warn!(
        render_failures,
        "woocraft: software video rendering recovered after failed renders"
      );
      render_failures = 0;
    }
    // "rgb0" leaves the fourth byte of every pixel unused.
    for pixel in buffer.as_chunks_mut::<4>().0 {
      pixel[3] = 255;
    }

    // A window that is not drawing must not stall playback: drop the frame.
    // The freshly rendered buffer is moved into the frame's `Arc` (no copy)
    // and a replacement buffer is allocated for the next render, so the UI
    // thread can later recover the very same allocation via
    // `Arc::try_unwrap` — one buffer allocation per frame, never a second
    // full-frame copy.
    let frame = VideoFrame {
      width,
      height,
      rgba: Arc::new(std::mem::replace(
        &mut buffer,
        vec![0u8; stride_bytes * height as usize],
      )),
    };
    let _ = frames.try_send(Arc::new(frame));
  }

  if render_failures > 0 {
    tracing::warn!(
      render_failures,
      "woocraft: software video rendering was still failing when the output stopped"
    );
  }
  Ok(())
}

fn param(type_: sys::mpv_render_param_type, data: *mut c_void) -> sys::mpv_render_param {
  sys::mpv_render_param { type_, data }
}

unsafe extern "C" fn wake_callback(ctx: *mut c_void) {
  if ctx.is_null() {
    return;
  }
  // SAFETY: RenderContext borrows this SyncSender through renderer free.
  // The callback may run on mpv threads; never call mpv or wait here.
  let sender = unsafe { &*(ctx as *const mpsc::SyncSender<()>) };
  // A disconnected channel means the render thread has exited; a full one
  // means a nudge is already queued — dropping this one is correct.
  let _ = sender.try_send(());
}
