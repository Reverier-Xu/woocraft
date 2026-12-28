//! GPU video transport (Linux, X11 and Wayland): mpv renders into a gpui
//! composition surface through an EGL/OpenGL context this module owns.
//!
//! Frame path: mpv decodes and composites with its own OpenGL renderer into
//! the default framebuffer (fbo 0) of an EGL window surface created over the
//! composition child window — an X11 child window on X11/XWayland, a
//! desynchronized `wl_surface` subsurface on Wayland. `eglSwapBuffers`
//! presents each frame straight to the compositor; a video pixel never
//! round-trips through the CPU. gpui keeps drawing its scene on the main
//! window surface, with the child surface stacked above gpui's base surface.
//!
//! Ownership and thread model (full map in `docs/media-gpu.md`):
//!
//! * The UI creates the native surface and unbound EGL objects, then sends them
//!   to the render thread. Spawn or bind failure creates no mpv renderer.
//! * Only the render thread binds GL, creates the mpv renderer, registers its
//!   callback, and signals readiness. Its local guard frees the renderer before
//!   GL is released, including on errors and unwinding.
//! * The player joins that thread before detaching the native surface or
//!   starting a replacement renderer on the same mpv core.
//!
//! Platform handles: on X11 the composition surface hands out an `Xcb` handle
//! for the child window, which carries no Xlib `Display*`, so the EGL display
//! side uses `EGL_DEFAULT_DISPLAY` (same server; XIDs are server-global). On
//! Wayland the surface hands out only the child `wl_surface`; the missing
//! `wl_display` comes from gpui's own window through
//! [`raw_window_handle::HasDisplayHandle`], and EGL requires exactly that
//! connection to accept the child surface as a native window.
//!
//! This module is Linux-only: the composition transport is implemented and
//! verified on X11 and Wayland, and no other platform carries this code.

use std::{
  ffi::{CStr, c_char, c_int, c_void},
  num::NonZeroU32,
  sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
  },
  thread::JoinHandle,
};

use anyhow::{Context as _, Result, anyhow, bail};
use glutin::{
  config::{Api as GlApi, ConfigSurfaceTypes, ConfigTemplate},
  context::{
    ContextApi, ContextAttributesBuilder, NotCurrentContext, NotCurrentGlContext as _,
    PossiblyCurrentContext, PossiblyCurrentGlContext as _,
  },
  display::{Display as GlutinDisplay, DisplayApiPreference, GetGlDisplay as _},
  prelude::{GlConfig as _, GlDisplay as _, GlSurface as _},
  surface::{Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface},
};
use gpui::{Bounds, DevicePixels, Window, WindowCompositionSurface};
use libmpv2::Mpv;
use libmpv2_sys as sys;
use raw_window_handle::{HasDisplayHandle as _, RawDisplayHandle, RawWindowHandle};

use super::{video::RenderContext, view::StageLease};

/// Resolves GL entry points for the renderer using its own EGL display.
unsafe extern "C" fn gl_get_proc_address(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
  if ctx.is_null() || name.is_null() {
    return std::ptr::null_mut();
  }
  // SAFETY: render_thread lends its display until after renderer destruction.
  // GlutinDisplay is Sync, and the callback only takes a shared reference.
  let display = unsafe { &*ctx.cast::<GlutinDisplay>() };
  // SAFETY: `name` is a NUL-terminated C string from mpv, and resolving a
  // function pointer by name has no preconditions beyond an initialized
  // display.
  let ptr = unsafe { display.get_proc_address(CStr::from_ptr(name)) };
  ptr as *mut c_void
}

// ## Colour and HDR (platform limitation, documented on purpose)
//
// The surface this module renders into is an **8-bit SDR** EGL window: glutin
// offers no way to select an RGB10 config through its API, and neither EGL's
// `EGL_EXT_gl_colorspace_bt2020_pq` nor Wayland's colour-management image
// description reaches a `wl_subsurface` that gpui created for us. mpv still
// reports the source correctly (`Using hardware decoding (nvdec-copy)`,
// `VO: [libmpv] 3840x2160 p010` on a UHD BluRay remux — identical decoder to
// a standalone `mpv` run), but the renderer tone maps into the 8-bit target,
// so the picture on an HDR display stays SDR.
//
// This is deliberately not worked around: doing so needs a 10-bit config and
// a colour-managed surface, which means either patching glutin/EGL directly
// or teaching gpui's composition tree to carry colour metadata. Both are
// outside a video component's remit, and neither is portable. The panel's
// presentation row reports the outcome ("HDR → tone mapped to 8-bit SDR
// surface") instead of implying HDR works because the source is HDR.
//
// The lower GPU load than standalone `mpv` follows from the same design: a
// standalone run uses `gpu-next` (libplacebo) on a 4K 10-bit swapchain with
// HDR tone mapping, while this module renders mpv's simpler GL output into a
// surface the size of the stage, in 8-bit.

/// One `mpv_render_param` entry, like the helper in [`super::video`].
fn param(type_: sys::mpv_render_param_type, data: *mut c_void) -> sys::mpv_render_param {
  sys::mpv_render_param { type_, data }
}

/// The target surface size in device pixels, shared between the threads: the
/// UI thread replaces it on resize and nudges `wake`; the render thread reads
/// it between frames.
///
/// A poisoned lock can only come from a panic while holding it for one
/// statement, and the value stays readable afterwards; recovering it beats
/// freezing video over a bug elsewhere.
fn shared_size(size: &Mutex<(u32, u32)>) -> (u32, u32) {
  *size.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Everything the render thread owns exclusively once started.
struct RenderThreadArgs {
  context: NotCurrentContext,
  surface: Surface<WindowSurface>,
  mpv: Arc<Mpv>,
  unthrottled_swap: bool,
  initial_size: (u32, u32),
  /// See [`shared_size`]; the size the EGL surface is resized to.
  size: Arc<Mutex<(u32, u32)>>,
  wake: mpsc::Receiver<()>,
  wake_tx: mpsc::SyncSender<()>,
  redraw: Arc<AtomicBool>,
  shutdown: Arc<AtomicBool>,
}

/// Declared before the mpv guard so even errors and unwinding free the
/// renderer first, then unbind GL, then destroy the EGL objects.
struct CurrentGlContext(PossiblyCurrentContext);

impl Drop for CurrentGlContext {
  fn drop(&mut self) {
    if let Err(error) = self.0.make_not_current_in_place() {
      tracing::warn!(%error, "woocraft: releasing the video GL context failed");
    }
  }
}

/// Only this thread ever binds the EGL context. The callback borrows the
/// display and wake sender, so create the renderer last and drop it first.
fn render_thread(args: RenderThreadArgs, status: &async_channel::Sender<Result<()>>) -> Result<()> {
  let binding = CurrentGlContext(
    args
      .context
      .make_current(&args.surface)
      .context("making the EGL context current on the render thread failed")?,
  );
  let context = &binding.0;
  if args.unthrottled_swap {
    args
      .surface
      .set_swap_interval(context, SwapInterval::DontWait)
      .context("set_swap_interval(DontWait) failed")?;
  }
  let display = context.display();
  let mut init_params = sys::mpv_opengl_init_params {
    get_proc_address: Some(gl_get_proc_address),
    get_proc_address_ctx: std::ptr::from_ref(&display).cast_mut().cast(),
  };
  let mut params = [
    param(
      sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
      c"opengl".as_ptr().cast_mut().cast(),
    ),
    param(
      sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
      std::ptr::from_mut(&mut init_params).cast(),
    ),
    param(0, std::ptr::null_mut()),
  ];
  // SAFETY: params is terminated and borrows live init data for create. GL
  // remains current for the entire lifetime of this thread-local renderer,
  // including Drop on errors. `display` outlives even the last GL lookup.
  // Player joins any previous renderer before attaching another to this core.
  let renderer = unsafe { RenderContext::create(&args.mpv, &mut params, &args.wake_tx) }?;
  if status.try_send(Ok(())).is_err() {
    return Ok(());
  }

  let mut rendered: u64 = 0;
  let mut size = args.initial_size;

  while let Ok(()) = args.wake.recv() {
    if args.shutdown.load(Ordering::SeqCst) {
      break;
    }

    let mut force_render = args.redraw.swap(false, Ordering::Acquire);
    let target = shared_size(&args.size);
    if target != size {
      size = target;
      // SAFETY: the context is current on this thread, which is what
      // `Surface::resize` requires. On Wayland this moves the `wl_egl_window`
      // to the new size; on X11 the child window's geometry is the platform
      // attachment's business (`set_bounds`), and this is a no-op.
      args.surface.resize(
        context,
        NonZeroU32::new(size.0.max(1)).unwrap_or(NonZeroU32::MIN),
        NonZeroU32::new(size.1.max(1)).unwrap_or(NonZeroU32::MIN),
      );
      force_render = true;
    }

    // SAFETY: only this thread uses the live renderer and its original GL
    // context remains current throughout the loop.
    let flags = unsafe { sys::mpv_render_context_update(renderer.raw) };
    let frame_flag = sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME as u64;
    if flags & frame_flag == 0 && !force_render {
      continue;
    }

    // fbo = 0 is the default framebuffer — this EGL window surface's
    // drawable; FLIP_Y = 1 because EGL window surfaces use GL bottom-up
    // coordinates.
    let mut fbo = sys::mpv_opengl_fbo {
      fbo: 0,
      w: size.0 as c_int,
      h: size.1 as c_int,
      internal_format: 0,
    };
    let mut flip: c_int = 1;
    let mut params = [
      param(
        sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_FBO,
        (&mut fbo as *mut sys::mpv_opengl_fbo).cast(),
      ),
      param(
        sys::mpv_render_param_type_MPV_RENDER_PARAM_FLIP_Y,
        (&mut flip as *mut c_int).cast(),
      ),
      param(0, std::ptr::null_mut()),
    ];
    // SAFETY: as above — the context is current here, and the params
    // reference the stack structures above, which outlive this call.
    let status = unsafe { sys::mpv_render_context_render(renderer.raw, params.as_mut_ptr()) };
    if status < 0 {
      bail!("mpv_render_context_render failed: {status}");
    }
    args
      .surface
      .swap_buffers(context)
      .context("presenting the video frame failed")?;
    // SAFETY: as above — current context, render thread. Reported after the
    // swap succeeded: mpv documents this as "a frame was flipped".
    unsafe { sys::mpv_render_context_report_swap(renderer.raw) };
    rendered += 1;
    tracing::trace!(rendered, "woocraft: presented a video frame through GL");
  }

  tracing::debug!(rendered, "woocraft: video render thread stopped");
  Ok(())
}

/// A running GPU video pipeline for one window: the composition surface plus
/// the render thread that presents into it.
pub(crate) struct CompositionVideo {
  /// Only this window's tree knows the surface ID.
  pub(super) window: gpui::AnyWindowHandle,
  /// The mounted stage's lease, or `None` for an explicit host attachment.
  pub(super) lease: Option<StageLease>,
  visible: bool,
  /// Keeps the platform attachment — the X11 child window or the Wayland
  /// subsurface — alive. Presenting must stop (the render thread must be
  /// joined) before this drops; the platform docs for the attachment require
  /// exactly that.
  surface: WindowCompositionSurface,
  /// The EGL display, held for lifetime only. glutin requires it to outlive
  /// every context and surface created from it — the render thread owns those
  /// — so this display stays until [`Self::stop`] has joined that thread.
  _display: GlutinDisplay,
  ready: bool,
  size: Arc<Mutex<(u32, u32)>>,
  wake_tx: mpsc::SyncSender<()>,
  redraw: Arc<AtomicBool>,
  shutdown: Arc<AtomicBool>,
  thread: Option<JoinHandle<()>>,
  /// The last bounds applied to the composition surface, in device pixels.
  bounds: Bounds<DevicePixels>,
}

impl CompositionVideo {
  /// Starts the pipeline; `status` reports readiness and any terminal error.
  ///
  /// `bounds` is the surface's placement in device pixels (the caller has the
  /// window's scale factor; every later update arrives pre-converted too).
  ///
  /// On failure every object created so far is released, and the composition
  /// surface is removed from the window before returning the error.
  pub(super) fn attach(
    mpv: &Arc<Mpv>, window: &mut Window, bounds: Bounds<DevicePixels>, lease: Option<StageLease>,
    visible: bool, status: async_channel::Sender<Result<()>>,
  ) -> Result<Self> {
    // --- composition surface ------------------------------------------------
    // `enable_window_composition` is a capability check plus a controller;
    // calling it again later (detach, re-attach) is by design.
    let native = {
      let composition = window
        .enable_window_composition()
        .context("enable_window_composition failed")?;
      composition
        .create_native_surface()
        .context("create_native_surface failed")?
    };
    match Self::build(mpv, window, &native, bounds, lease, visible, status) {
      Ok(video) => Ok(video),
      Err(error) => {
        // The tree keeps the platform attachment alive as long as it is
        // registered, so remove the surface we just created before failing.
        if let Ok(composition) = window.enable_window_composition()
          && let Err(remove_error) = composition.remove_surface(native.id())
        {
          tracing::warn!(
            %remove_error,
            "woocraft: removing the composition surface of a failed video setup failed"
          );
        }
        drop(native);
        Err(error)
      }
    }
  }

  /// The second half of [`Self::attach`], run with the native surface created
  /// and the window free for its own handles.
  fn build(
    mpv: &Arc<Mpv>, window: &mut Window, native: &WindowCompositionSurface,
    bounds: Bounds<DevicePixels>, lease: Option<StageLease>, visible: bool,
    status: async_channel::Sender<Result<()>>,
  ) -> Result<Self> {
    // Clamp every axis to one device pixel: an EGL window surface needs a
    // nonzero drawable, and a collapsed stage is invisible either way.
    let bounds = Bounds {
      origin: bounds.origin,
      size: gpui::Size::new(
        DevicePixels(bounds.size.width.0.max(1)),
        DevicePixels(bounds.size.height.0.max(1)),
      ),
    };
    let attachment = native
      .platform_surface()
      .context("the composition surface has no platform attachment")?;
    attachment
      .set_bounds(bounds)
      .context("set_bounds on the composition surface failed")?;
    attachment
      .set_visible(visible)
      .context("set_visible on the composition surface failed")?;

    let (width, height) = (bounds.size.width.0 as u32, bounds.size.height.0 as u32);

    let handle = attachment
      .platform_handle()
      .context("platform_handle on the composition surface failed")?;
    let raw = handle
      .downcast::<RawWindowHandle>()
      .map_err(|_| anyhow!("platform_handle did not return a RawWindowHandle"))?;

    // `unthrottled_swap` marks the EGL surface that must not wait for
    // compositor frame callbacks on swap. On Wayland, Mesa's `eglSwapBuffers`
    // blocks at interval 1 until a frame callback arrives on the subsurface —
    // which never comes while gpui's paint loop is stalled, because the
    // desynchronized subsurface's first present happens exactly then. Interval
    // 0 queues the commit instead; see `docs/media-gpu.md`.
    let (window_handle, display_handle, unthrottled_swap) = match *raw {
      RawWindowHandle::Xcb(handle) => {
        // The Xcb window handle carries no Xlib `Display*`; use the default
        // X11 display (same server, and XIDs are server-global).
        (
          RawWindowHandle::Xcb(handle),
          RawDisplayHandle::Xlib(raw_window_handle::XlibDisplayHandle::new(None, 0)),
          false,
        )
      }
      RawWindowHandle::Wayland(surface_handle) => {
        // The child surface handle carries no `wl_display`; gpui's own window
        // hands out the `wl_display` of its connection, and EGL needs exactly
        // that display to accept the child surface as a native window.
        let raw_display = window
          .display_handle()
          .context("window.display_handle failed")?
          .as_raw();
        let RawDisplayHandle::Wayland(display_handle) = raw_display else {
          bail!("Wayland window handle but a non-Wayland display handle");
        };
        (
          RawWindowHandle::Wayland(surface_handle),
          RawDisplayHandle::Wayland(display_handle),
          true,
        )
      }
      other => bail!("unsupported platform handle for the composition surface: {other:?}"),
    };

    // --- EGL display / config / context / surface ----------------------------
    // SAFETY: on X11 the display handle is `EGL_DEFAULT_DISPLAY`, which EGL
    // resolves itself. On Wayland both handles point into live gpui objects
    // — the `wl_display` of gpui's still-open connection, which is
    // connection-global and stays valid for any surface on it, and the
    // gpui-owned child `wl_surface`, which the player keeps alive by
    // holding the composition surface handle until after the render thread
    // is joined (see [`CompositionVideo::stop`] and the drop order below).
    let display = unsafe { GlutinDisplay::new(display_handle, DisplayApiPreference::Egl) }
      .context("glutin EGL display creation failed")?;

    let template = ConfigTemplate::default();
    // SAFETY: display creation succeeded, so EGL is initialized for it.
    let config = unsafe { display.find_configs(template) }
      .context("no EGL configs found")?
      .find(|config| {
        config.api().contains(GlApi::OPENGL)
          && config
            .config_surface_types()
            .contains(ConfigSurfaceTypes::WINDOW)
      })
      .ok_or_else(|| anyhow!("no EGL config with OpenGL + window support"))?;

    let context_attributes = ContextAttributesBuilder::new()
      .with_context_api(ContextApi::OpenGl(None))
      .build(Some(window_handle));
    // SAFETY: the config matches the display and the window handle is the
    // composition child window created above.
    let context = unsafe { display.create_context(&config, &context_attributes) }
      .context("EGL context creation failed")?;

    let surface_attributes = SurfaceAttributesBuilder::<WindowSurface>::new().build(
      window_handle,
      NonZeroU32::new(width).context("video surface width is zero")?,
      NonZeroU32::new(height).context("video surface height is zero")?,
    );
    // SAFETY: as above — config and window handle are valid.
    let surface = unsafe { display.create_window_surface(&config, &surface_attributes) }
      .context("EGL window surface creation failed")?;

    let (wake_tx, wake_rx) = mpsc::sync_channel(1);
    let size = Arc::new(Mutex::new((width, height)));
    let redraw = Arc::new(AtomicBool::new(false));
    let shutdown = Arc::new(AtomicBool::new(false));
    let args = RenderThreadArgs {
      context,
      surface,
      mpv: mpv.clone(),
      unthrottled_swap,
      initial_size: (width, height),
      size: size.clone(),
      wake: wake_rx,
      wake_tx: wake_tx.clone(),
      redraw: redraw.clone(),
      shutdown: shutdown.clone(),
    };
    let thread = std::thread::Builder::new()
      .name("woocraft-mpv-video-gl".into())
      .spawn(move || {
        if let Err(error) = render_thread(args, &status) {
          // Both possible messages fit even if the UI has not run yet.
          let _ = status.try_send(Err(error));
        }
      })
      .context("failed to spawn the video render thread")?;

    Ok(Self {
      window: window.window_handle(),
      lease,
      visible,
      surface: native.clone(),
      _display: display,
      ready: false,
      size,
      wake_tx,
      redraw,
      shutdown,
      thread: Some(thread),
      bounds,
    })
  }

  /// Thread IDs distinguish queued notifications from a previous attachment.
  pub(crate) fn thread_id(&self) -> Option<std::thread::ThreadId> {
    self.thread.as_ref().map(|thread| thread.thread().id())
  }

  pub(crate) fn mark_ready(&mut self) {
    self.ready = true;
  }

  pub(crate) fn is_ready(&self) -> bool {
    self.ready
      && self
        .thread
        .as_ref()
        .is_some_and(|thread| !thread.is_finished())
  }

  /// The composition-tree identity of this surface.
  pub(crate) fn id(&self) -> gpui::CompositionSurfaceId {
    self.surface.id()
  }

  /// Keep the render context alive for playlist changes even when the
  /// current entry has no picture. Remapping can lose a paused frame.
  pub(crate) fn update(&mut self, bounds: Bounds<DevicePixels>, visible: bool) -> Result<()> {
    if visible {
      self.update_bounds(bounds)?;
    }
    if self.visible != visible {
      self.surface.platform_surface()?.set_visible(visible)?;
      self.visible = visible;
      if visible {
        self.redraw.store(true, Ordering::Release);
        let _ = self.wake_tx.try_send(());
      }
    }
    Ok(())
  }

  /// Moves the composition surface to new device-pixel `bounds` and asks the
  /// render thread to resize the EGL window with it. A no-op for unchanged
  /// bounds, so steady-state paints cost nothing.
  fn update_bounds(&mut self, bounds: Bounds<DevicePixels>) -> Result<()> {
    if self.thread.as_ref().is_none_or(JoinHandle::is_finished) {
      bail!("the composition render thread stopped");
    }
    // Keep every axis at one device pixel: an EGL window surface needs a
    // nonzero drawable, and a collapsed stage is invisible either way.
    let bounds = Bounds {
      origin: bounds.origin,
      size: gpui::Size::new(
        DevicePixels(bounds.size.width.0.max(1)),
        DevicePixels(bounds.size.height.0.max(1)),
      ),
    };
    if bounds == self.bounds {
      return Ok(());
    }
    self.bounds = bounds;
    self
      .surface
      .platform_surface()
      .context("the composition surface has no platform attachment")?
      .set_bounds(bounds)
      .context("set_bounds on the composition surface failed")?;
    *self
      .size
      .lock()
      .unwrap_or_else(|poisoned| poisoned.into_inner()) =
      (bounds.size.width.0 as u32, bounds.size.height.0 as u32);
    // Wake the render thread so the EGL surface resize and the paused-frame
    // re-render happen promptly rather than at the next mpv callback.
    let _ = self.wake_tx.try_send(());
    Ok(())
  }

  /// Stops the render thread. This joins it, which frees the mpv render
  /// context and releases the GL context inside the thread — after which the
  /// EGL surface, context and display can be destroyed safely. Idempotent.
  fn stop(&mut self) {
    self.shutdown.store(true, Ordering::SeqCst);
    // Release a `recv` blocked on the next mpv frame. The channel holds at
    // most one nudge, and any earlier one serves the same purpose.
    let _ = self.wake_tx.try_send(());
    if let Some(thread) = self.thread.take()
      && thread.join().is_err()
    {
      tracing::warn!("woocraft: the video render thread panicked");
    }
  }

  /// Hides the platform surface without destroying it, for the detach path
  /// that has no window to unregister it with. Harmless if already hidden.
  fn hide(&self) {
    if let Ok(attachment) = self.surface.platform_surface()
      && let Err(error) = attachment.set_visible(false)
    {
      tracing::warn!(%error, "woocraft: hiding the video composition surface failed");
    }
  }
}

impl Drop for CompositionVideo {
  fn drop(&mut self) {
    // Join the render thread before the fields below drop: the EGL surface
    // and context live inside that thread, the EGL display is declared after
    // `surface` and drops after it, and presenting must stop before the
    // platform attachment (the child window / subsurface) can go away.
    self.stop();
    self.hide();
  }
}
