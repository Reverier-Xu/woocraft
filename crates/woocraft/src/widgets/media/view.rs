//! One player view for both audio and video: a container with slots.
//!
//! The view owns exactly two defaults — the stage (the player's video frames,
//! or the track title/artist placeholder) and the standard transport bar
//! ([`PlayerTransport`]) — and leaves everything else to the host through
//! [`PlayerView::stage`], [`PlayerView::transport`] and
//! [`PlayerView::controls`]. The standard controls ([`PlayerTransport`],
//! [`PlayerTrackMenu`], [`PlayerPlaylist`]) render without this view at all.

use std::sync::Arc;

use gpui::{
  AnyElement, App, AppContext as _, Bounds, Context, Corners, Element, ElementId, Entity,
  GlobalElementId, InspectorElementId, IntoElement, LayoutId, ParentElement as _, Pixels, Render,
  RenderImage, Style, Styled as _, Subscription, Window, div, prelude::FluentBuilder as _,
  relative,
};

use super::{
  event::PlayerEvent,
  player::{Player, VideoTransport, renders_stage_change},
  snapshot::PlayerSnapshot,
  transport::PlayerTransport,
  video::MIN_RENDER_SIZE,
};
use crate::{
  ActiveTheme as _, Icon, IconLabel, IconName, Sizable, Size, StyleSized, Theme, h_flex, t, v_flex,
};

/// What a [`PlayerView`] slot builds: an element from a fresh
/// [`PlayerSnapshot`]. The snapshot owns the player's render inputs, so slot
/// closures never have to capture or borrow the player entity across `cx`.
type PlayerSlot = Box<dyn Fn(&PlayerSnapshot, &mut Window, &mut App) -> AnyElement>;

/// Rendering of a [`Player`]: the stage plus the transport bar, both
/// replaceable.
///
/// The same view serves an audio player and a video player: the stage shows the
/// player's video frames when it produces them and falls back to the track's
/// title and artist when it does not. `PlayerOptions::video(false)` therefore
/// only changes what the player decodes, not which component renders it.
///
/// On the composition transport, the first default stage to paint owns the
/// player's single native surface until the stage leaves the render tree,
/// even if the host keeps the view entity alive. Other views can still
/// render controls; use software output to show the same video twice.
///
/// One [`Size`] tier threads through everything the view renders itself and
/// into the default transport, so `.small()` yields a fully small player.
pub struct PlayerView {
  player: Entity<Player>,
  transport: Entity<PlayerTransport>,
  stage_slot: Option<PlayerSlot>,
  transport_slot: Option<PlayerSlot>,
  controls_slots: Vec<PlayerSlot>,
  show_stage: bool,
  transparent_stage: bool,
  size: Size,
  _subscriptions: Vec<Subscription>,
}

impl PlayerView {
  /// Builds a view bound to `player`: the default stage and the standard
  /// [`PlayerTransport`] bar, nothing else.
  pub fn new(player: &Entity<Player>, cx: &mut Context<Self>) -> Self {
    Self::with_transport(player, cx, |transport| transport)
  }

  /// Builds a view like [`Self::new`], but lets `config` adjust the default
  /// transport bar before it is created — hiding controls
  /// ([`PlayerTransport::control`]), rewiring their actions
  /// ([`PlayerTransport::on_control`]), replacing the settings menu
  /// ([`PlayerTransport::settings_menu`]) or either side of the second row
  /// ([`PlayerTransport::leading`], [`PlayerTransport::trailing`]):
  ///
  /// ```no_run
  /// use gpui::AppContext as _;
  /// use woocraft::{
  ///   Player, PlayerOptions, PlayerView, TransportControl, gpui::TestAppContext,
  /// };
  ///
  /// let app = TestAppContext::single();
  /// app.update(|cx| {
  ///   let player = cx.new(|cx| Player::new(cx, PlayerOptions::default()).expect("media"));
  ///   let view = cx.new(|cx| {
  ///     PlayerView::with_transport(&player, cx, |transport| {
  ///       transport
  ///         .hide_control(TransportControl::Fullscreen)
  ///         .on_control(TransportControl::Settings, |_, _, _cx| {
  ///           // Handle settings.
  ///         })
  ///     })
  ///   });
  /// });
  /// ```
  ///
  /// [`Self::transport`] replaces the bar outright instead, keeping no
  /// built-in control.
  pub fn with_transport(
    player: &Entity<Player>, cx: &mut Context<Self>,
    config: impl FnOnce(PlayerTransport) -> PlayerTransport + 'static,
  ) -> Self {
    let transport = cx.new(|cx| config(PlayerTransport::new(player, cx)));
    // Any player report re-renders the view, so slot content (a custom stage,
    // custom controls) follows position ticks and track changes without each
    // host wiring its own subscription. Transport-only reports (position,
    // pause, volume, …) are excluded: they reach the transport through its own
    // subscription, so re-rendering the view for them would rebuild the stage
    // and any playlist/track controls every frame for nothing.
    let subscriptions = vec![
      cx.subscribe(player, |_: &mut Self, _, event: &PlayerEvent, cx| {
        if renders_stage_change(event) {
          cx.notify();
        }
      }),
    ];

    Self {
      player: player.clone(),
      transport,
      stage_slot: None,
      transport_slot: None,
      controls_slots: Vec::new(),
      show_stage: player.read(cx).video_enabled(),
      transparent_stage: false,
      size: Size::default(),
      _subscriptions: subscriptions,
    }
  }

  /// Hides the stage — the default one or a custom one — for a compact
  /// transport-only bar.
  pub fn compact(mut self) -> Self {
    self.show_stage = false;
    self
  }

  /// Removes the default video stage's background fill.
  ///
  /// The default stage paints [`track_color`](crate::track_color) behind the
  /// picture, which gives letterboxed video a recessed tone. A host that wants
  /// the view's own background (or a transparent window surface) to show
  /// through those bars calls this; the transport and controls are unaffected.
  pub fn transparent_stage(mut self) -> Self {
    self.transparent_stage = true;
    self
  }

  /// Replaces the stage — the area above the transport that shows the video
  /// frames, or the track placeholder when there are none — with a
  /// caller-built element. The closure receives a fresh [`PlayerSnapshot`]
  /// every render. [`Self::compact`] still hides the stage, custom or not.
  pub fn stage(
    mut self, f: impl Fn(&PlayerSnapshot, &mut Window, &mut App) -> AnyElement + 'static,
  ) -> Self {
    self.stage_slot = Some(Box::new(f));
    self
  }

  /// Replaces the built-in transport bar entirely; none of the default bar
  /// remains. Hosts composing their own bar usually start from a standalone
  /// [`PlayerTransport`] plus their own controls.
  pub fn transport(
    mut self, f: impl Fn(&PlayerSnapshot, &mut Window, &mut App) -> AnyElement + 'static,
  ) -> Self {
    self.transport_slot = Some(Box::new(f));
    self
  }

  /// Appends caller-provided controls below the transport, keeping the
  /// transport itself. Repeated calls append in order. This is the slot the
  /// standalone [`crate::PlayerTrackMenu`] or [`crate::PlayerPlaylist`] go
  /// into; the view itself never renders those on its own.
  pub fn controls(
    mut self, f: impl Fn(&PlayerSnapshot, &mut Window, &mut App) -> AnyElement + 'static,
  ) -> Self {
    self.controls_slots.push(Box::new(f));
    self
  }

  /// The player this view renders.
  pub fn player(&self) -> &Entity<Player> {
    &self.player
  }

  /// The default transport bar this view renders. [`Self::with_transport`]
  /// configures it up front; this handle reaches the same entity afterwards.
  pub fn transport_bar(&self) -> &Entity<PlayerTransport> {
    &self.transport
  }
}

impl_sizable!(PlayerView);

impl Render for PlayerView {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let snapshot = PlayerSnapshot::new(&self.player, cx);
    // Only the stage's background fill is needed up front; `cx.theme()` is
    // re-borrowed where `default_stage` needs the full theme, so the whole
    // [`Theme`] is not cloned per render.
    let background = cx.theme().background;
    let size = self.size;

    let stage = self.show_stage.then(|| {
      if let Some(build) = self.stage_slot.as_ref() {
        build(&snapshot, window, cx)
      } else {
        default_stage(&snapshot, &self.player, cx, size, self.transparent_stage)
      }
    });

    let transport = if let Some(build) = self.transport_slot.as_ref() {
      build(&snapshot, window, cx)
    } else {
      // Thread the view's tier into the default bar only when it changed, so a
      // steady-state render does not notify the transport (and everything that
      // observes it) every frame.
      if self.transport.read(cx).size() != size {
        self
          .transport
          .update(cx, |transport, _| transport.set_size(size));
      }
      self.transport.clone().into_any_element()
    };

    let controls = self
      .controls_slots
      .iter()
      .map(|build| build(&snapshot, window, cx))
      .collect::<Vec<_>>();

    v_flex()
      .size_full()
      .bg(background)
      .children(stage)
      .child(transport)
      .children(controls)
  }
}

/// The default stage: the player's current video frame when it produces one,
/// else the track's title and artist. [`PlayerView::stage`] replaces this.
///
/// The placeholder threads the view's tier through its container metrics,
/// icon and labels; the video surface itself is unsized — it letterboxes
/// whatever the player renders into the space it is given.
fn default_stage(
  snapshot: &PlayerSnapshot, player: &Entity<Player>, cx: &Context<PlayerView>, size: Size,
  transparent_stage: bool,
) -> AnyElement {
  let theme = cx.theme();
  let transport = player.read(cx).video_transport();
  let view = cx.entity_id();
  // Keep hosting GL behind the placeholder, including after a change of
  // owner. The next enqueue needs a live render context even for audio.
  if player.read(cx).file_loaded() && !snapshot.has_video {
    let placeholder = if transparent_stage {
      div().size_full()
    } else {
      placeholder_stage(snapshot, player, theme, size)
    };
    return placeholder
      .relative()
      .when(transport == VideoTransport::Composition, |stage| {
        stage.child(VideoStage::new(view, player.clone(), None, false))
      })
      .into_any_element();
  }

  match transport {
    VideoTransport::Composition => video_stage_container(theme, transparent_stage)
      .child(VideoStage::new(view, player.clone(), None, true))
      .into_any_element(),
    VideoTransport::Software => {
      if let Some(image) = snapshot.frame() {
        video_stage_container(theme, transparent_stage)
          .child(VideoStage::new(
            view,
            player.clone(),
            Some(image.clone()),
            true,
          ))
          .into_any_element()
      } else {
        placeholder_stage(snapshot, player, theme, size).into_any_element()
      }
    }
  }
}

/// The box the video surface lives in, shared by both transports.
fn video_stage_container(theme: &Theme, transparent: bool) -> gpui::Div {
  div()
    .w_full()
    .flex_1()
    .relative()
    .overflow_hidden()
    .when(!transparent, |this| this.bg(crate::track_color(theme)))
}

/// The track placeholder: icon plus title and artist, for players without a
/// picture to show.
fn placeholder_stage(
  snapshot: &PlayerSnapshot, player: &Entity<Player>, theme: &Theme, size: Size,
) -> gpui::Div {
  let id = player.entity_id().as_u64();
  h_flex()
    .w_full()
    .items_center()
    .container_size(size)
    .container_gap(size)
    .child(
      Icon::new(if snapshot.has_video {
        IconName::Filmstrip
      } else {
        IconName::MusicNote2
      })
      .with_size(size),
    )
    .child(
      v_flex()
        .min_w_0()
        .flex_1()
        .container_gap_y(size)
        .child(
          IconLabel::new(("player-stage-title", id))
            .with_size(size)
            .label(
              snapshot
                .title
                .clone()
                .unwrap_or_else(|| t!("media.nothing_playing").to_string()),
            ),
        )
        // The artist reads as secondary information: muted colour at the
        // same tier, never a smaller font.
        .when_some(snapshot.artist.clone(), |this, artist| {
          this.child(
            IconLabel::new(("player-stage-artist", id))
              .with_size(size)
              .label(artist)
              .text_color(theme.muted_foreground),
          )
        }),
    )
}

/// A view can move to a new element path without leaving its window. The
/// view identifies the owner, while the mount identifies its current lease.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct StageLease {
  pub(super) view: gpui::EntityId,
  mount: gpui::EntityId,
}

/// The video surface: the player's current frame letterboxed into bounds, or
/// — for the composition transport — the host that keeps a GL surface
/// attached at this element's bounds and paints nothing.
///
/// This is an element rather than a plain `canvas` because painting video
/// needs bookkeeping that survives a frame: gpui keeps every painted image in
/// the window's sprite atlas until it is removed explicitly, and every decoded
/// frame is a new [`RenderImage`] with a fresh id. The element state therefore
/// remembers the image it painted last and frees it from the atlas once a
/// newer frame replaces it, so playing video grows the atlas by at most the
/// frame currently on screen.
struct VideoStage {
  view: gpui::EntityId,
  visible: bool,
  player: Entity<Player>,
  /// The frame to paint on the software transport; `None` for the
  /// composition host, which paints nothing.
  image: Option<Arc<RenderImage>>,
}

impl VideoStage {
  fn new(
    view: gpui::EntityId, player: Entity<Player>, image: Option<Arc<RenderImage>>, visible: bool,
  ) -> Self {
    Self {
      view,
      visible,
      player,
      image,
    }
  }
}

/// Per-stage bookkeeping that outlives a single frame.
#[derive(Default)]
struct VideoStageState {
  /// The image the sprite atlas currently holds for this stage.
  painted: Option<Arc<RenderImage>>,
  /// The last render size requested from the player, in device pixels, or
  /// `None` while the stage has never been large enough to render at.
  requested_size: Option<(u32, u32)>,
}

impl Element for VideoStage {
  type RequestLayoutState = Style;
  type PrepaintState = ();

  fn id(&self) -> Option<ElementId> {
    Some(("video-stage", self.view.as_u64()).into())
  }

  fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
    None
  }

  fn request_layout(
    &mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window,
    cx: &mut App,
  ) -> (LayoutId, Style) {
    let mut style = Style::default();
    if !self.visible {
      style.position = gpui::Position::Absolute;
    }
    style.size.width = relative(1.).into();
    style.size.height = relative(1.).into();
    (window.request_layout(style.clone(), [], cx), style)
  }

  fn prepaint(
    &mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>,
    _: &mut Style, _: &mut Window, _: &mut App,
  ) {
  }

  fn paint(
    &mut self, global_id: Option<&GlobalElementId>, _: Option<&InspectorElementId>,
    bounds: Bounds<Pixels>, style: &mut Style, _: &mut (), window: &mut Window, cx: &mut App,
  ) {
    // The transport decides what this stage is: a passive host for the GL
    // surface, or the gpui-image painter of the software frames.
    #[cfg(target_os = "linux")]
    if self.player.read(cx).video_transport() == VideoTransport::Composition {
      // Only the painted stage holds the lease, not the (possibly retained)
      // view. Its ID is unique to this mount, including across windows.
      let key = ("composition-surface", self.player.entity_id().as_u64());
      let lease = window.use_keyed_state(key, cx, |_, cx| {
        let player = self.player.downgrade();
        cx.on_release(move |lease: &mut StageLease, cx| {
          let _ = player.update(cx, |player, cx| player.release_stage_surface(*lease, cx));
        })
        .detach();
        StageLease {
          view: self.view,
          mount: cx.entity_id(),
        }
      });
      let lease = *lease.read(cx);
      // The live attachment owns the bounds cache. A previous paint at the
      // same geometry says nothing about who owns the output now.
      self.player.update(cx, |player, _| {
        if let Err(error) = player.attach_surface(window, bounds, Some(lease), self.visible) {
          tracing::warn!(%error, "woocraft: attaching the video surface failed");
        }
      });
      return;
    }
    self.paint_image(global_id, bounds, style, window, cx);
  }
}

impl VideoStage {
  /// The software stage: paints the player's current frame, letterboxed into
  /// bounds, and keeps the atlas and render size in step with it.
  fn paint_image(
    &mut self, global_id: Option<&GlobalElementId>, bounds: Bounds<Pixels>, style: &mut Style,
    window: &mut Window, cx: &mut App,
  ) {
    let stage_size = device_size(bounds, window.scale_factor());
    // `None` while the stage is below the minimum render span: a collapsed
    // stage must not have its request clamped up to a 2x2 render.
    let request = render_size(stage_size);
    let (replaced, resized) = match global_id {
      Some(global_id) => {
        window.with_element_state(global_id, |state: Option<VideoStageState>, _| {
          let mut state = state.unwrap_or_default();
          // `Arc::ptr_eq` leaves the painted image alone while the player has
          // not produced a newer frame, so repaints resize, hover or otherwise
          // free nothing.
          let replaced = state.painted.take_if(|painted| {
            !self
              .image
              .as_ref()
              .is_some_and(|image| Arc::ptr_eq(painted, image))
          });
          state.painted = self.image.clone();
          // Requests only exist for renderable sizes, and the last one is
          // kept otherwise, so a stage that collapses and re-expands to the
          // same size does not re-request it.
          let resized = request.is_some() && state.requested_size != request;
          if resized {
            state.requested_size = request;
          }
          ((replaced, resized), state)
        })
      }
      // Without an id there is no state slot for the bookkeeping: paint the
      // frame as-is and skip the atlas free and the resize request rather
      // than panicking mid-paint. `VideoStage::new` always assigns an id, so
      // this arm only guards foreign embedding.
      None => (None, false),
    };

    // Free the previous frame before painting the next one: during an upscale
    // this releases the atlas space the new frame is about to need.
    if let Some(previous) = replaced
      && let Err(error) = window.drop_image(previous)
    {
      tracing::warn!(%error, "woocraft: failed to free the previous video frame");
    }
    // The render size follows the stage, so decoded frames match the view
    // instead of staying at `PlayerOptions::video_size`. Sending only on
    // change keeps the request off the steady-state paint path, and the send
    // merely queues a channel write — it cannot invalidate this frame.
    if let Some(size) = request.filter(|_| resized) {
      self.player.read(cx).set_video_size(size);
    }

    // No image to paint (the stage was built as a composition host and the
    // transport fell back between render and paint): leave the stage empty;
    // the next render builds it from the frames that follow.
    let Some(image) = self.image.clone() else {
      return;
    };
    style.paint(bounds, window, cx, |window, _| {
      let image_size = image.size(0);
      let fit = contain(
        bounds,
        i32::from(image_size.width) as f32,
        i32::from(image_size.height) as f32,
      );
      if let Err(error) = window.paint_image(fit, fit, Corners::default(), image.clone(), 0, false)
      {
        tracing::warn!(%error, "woocraft: failed to paint the video frame");
      }
    });
  }
}

/// The stage bounds in device pixels: the resolution frames are rendered at.
fn device_size(bounds: Bounds<Pixels>, scale_factor: f32) -> (u32, u32) {
  let width: f32 = bounds.size.width.into();
  let height: f32 = bounds.size.height.into();
  (
    (width * scale_factor).round().max(0.0) as u32,
    (height * scale_factor).round().max(0.0) as u32,
  )
}

/// The render size to request for a stage of `size` device pixels.
///
/// `None` when either axis is below the video output's minimum render span:
/// the output clamps requests up to that minimum, so a collapsed stage asking
/// for (0, 0) would force a 2x2 render. Such a stage sends no request at all
/// and the last valid size stays in effect on the render thread.
fn render_size(size: (u32, u32)) -> Option<(u32, u32)> {
  (size.0 >= MIN_RENDER_SIZE && size.1 >= MIN_RENDER_SIZE).then_some(size)
}

/// Largest rect with the image's aspect ratio that fits inside `bounds`.
fn contain(bounds: Bounds<Pixels>, image_width: f32, image_height: f32) -> Bounds<Pixels> {
  let aspect = image_width / image_height.max(1.0);
  let available_width: f32 = bounds.size.width.into();
  let available_height: f32 = bounds.size.height.into();
  let (width, height) = if available_width / available_height.max(1.0) > aspect {
    (available_height * aspect, available_height)
  } else {
    (available_width, available_width / aspect)
  };
  let origin_x: f32 = bounds.origin.x.into();
  let origin_y: f32 = bounds.origin.y.into();
  Bounds::new(
    gpui::point(
      gpui::px(origin_x + (available_width - width) / 2.0),
      gpui::px(origin_y + (available_height - height) / 2.0),
    ),
    gpui::size(gpui::px(width), gpui::px(height)),
  )
}
