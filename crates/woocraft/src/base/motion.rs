//! Deterministic motion sampling and lifecycle for value-level animation.
//!
//! This module owns keyed retained state, duration/easing policies,
//! interruption and reversal semantics, animation-frame requests, and
//! reduced-motion behavior — while leaving every visual choice (which
//! property animates, with what timing) to the caller.
//!
//! The main entry points:
//!
//! - [`transition`]/[`transition_with_status`]: a value easing toward a target
//!   over a fixed duration, restarting from the sampled value on retarget.
//! - [`spring`]: a physical spring that preserves velocity across retargets.
//! - [`animate_keyframes`]: a keyed multi-stop playback with CSS-like
//!   [`Timing`] (delay, iterations, direction).
//! - [`Presence`]: mount/unmount lifecycle with enter and exit phases.
//! - [`Sequence`]: chained transitions that hand over at their boundaries.
//! - [`Stagger`]: allocation-free timing offsets across a list.
//! - [`MotionReveal`]: a measured, clipped vertical reveal element.
//!
//! Every primitive consults `App::reduce_motion` and resolves immediately
//! without requesting frames when it is set.
//!
//! # Component adoption
//!
//! - **switch** — thumb slide, fill width, and thumb colors transition via
//!   [`transition`] (replaces the former settle-timer scheme; interruptions
//!   reverse from the sampled value).
//! - **checkbox** — checkmark fade plus fill/border cross-fade.
//! - **chat message** — the streaming caret pulses with an infinite
//!   [`animate_keyframes`] track whose final keyframe is full opacity, so
//!   reduced motion settles on a solid caret; the header timestamp cross-fades
//!   between display and ISO forms (cross-fade plus eased width with
//!   `overflow_hidden`) with [`transition`] on row hover.
//! - **avatar group** — one [`transition`] sample drives the row's spread: the
//!   overlap margin crosses from one container gap (overlapping) to one
//!   container gap (apart), and the alternating vertical stagger levels out at
//!   the same time. The hover flag is keyed element state fed by the row's own
//!   `on_hover`, since the motion system samples in `render`.
//! - **dialog**, **popover**, **tooltip**, **notification** cards — enter
//!   animations via [`Presence`]; their overlay/card subtrees unmount when
//!   closed, so keyed state drops and each open replays the entrance. Exit
//!   animations are not installed (would require exit-phase mounting support in
//!   the overlay/queue lifecycles).
//!
//! Deliberately not on this system, with reasons recorded at each site:
//! caret blink and spinner rotation (continuous loops, GPUI's repeating
//! `with_animation` is the right tool), the editor's blink cursor (focus- and
//! typing-coupled controller), the scrollbar fade (hover/scroll/idle state
//! machine evaluated in paint), the notification countdown bar (one shared
//! tick loop for the whole queue), `Progress` (no stable element id), tree
//! expand/collapse (flattened index-keyed rows), and the slider thumb (no
//! drag-lifecycle state; layout-relative positions would re-layout per
//! frame).

use gpui::App;

mod easing;
mod interpolate;
mod keyframes;
mod presence;
mod reduce_motion;
mod reveal;
mod sequence;
mod spring;
mod stagger;
mod timing;
mod transition;

pub use easing::{Easing, EasingError, LinearStop, StepPosition};
pub use interpolate::{Interpolate, MotionTransform};
pub use keyframes::{Discrete, DiscreteError, Keyframe, KeyframeError, Keyframes};
pub use presence::{Presence, PresencePhase, PresenceSample};
pub use reduce_motion::apply_system_reduce_motion;
pub use reveal::MotionReveal;
pub use sequence::{Sequence, SequenceSample, SequenceStep};
pub use spring::{Spring, SpringError, spring};
pub use stagger::{Stagger, StaggerOrigin};
pub use timing::{
  IterationCount, MotionStatus, PlaybackDirection, SignedDuration, Timing, TimingSample,
};
pub use transition::{
  MotionValue, Transition, TransitionId, animate_keyframes, transition, transition_with_status,
};

/// Reads the operating system's reduced-motion preference into GPUI's
/// reduce-motion flag. Called by [`crate::base::init`].
pub(crate) fn init(cx: &mut App) {
  reduce_motion::init(cx);
}
