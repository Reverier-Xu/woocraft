//! Mount/unmount lifecycle with enter and exit phases.

use std::time::{Duration, Instant};

use gpui::{App, ElementId, Window};

use super::{MotionStatus, Transition, TransitionId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PresencePhase {
  Entering,
  Present,
  Exiting,
  Absent,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PresenceSample {
  pub phase: PresencePhase,
  pub progress: f32,
  pub status: MotionStatus,
}

impl PresenceSample {
  pub const fn should_render(self) -> bool {
    !matches!(self.phase, PresencePhase::Absent)
  }
}

pub struct Presence {
  id: TransitionId,
  present: bool,
  transition: Transition,
}

impl Presence {
  pub fn new(id: impl Into<TransitionId>, present: bool) -> Self {
    Self {
      id: id.into(),
      present,
      transition: Transition::new(Duration::ZERO),
    }
  }

  pub fn transition(mut self, transition: Transition) -> Self {
    self.transition = transition;
    self
  }

  pub fn sample(self, window: &mut Window, cx: &mut App) -> PresenceSample {
    self.sample_with_phase_progress(window, cx).0
  }

  /// Also returns eased progress within the current phase, starting at zero
  /// even when a reversal begins at partial visibility.
  pub(crate) fn sample_with_phase_progress(
    self, window: &mut Window, cx: &mut App,
  ) -> (PresenceSample, f32) {
    let id = ElementId::NamedChild(self.id.0.into(), "__presence".into());
    let now = cx.background_executor().now();
    let target = if self.present { 1.0 } else { 0.0 };
    let state = window.use_keyed_state(id, cx, |_, _| PresenceState {
      from: 0.0,
      target,
      started_at: now,
      transition: self.transition.clone(),
    });
    let snapshot = state.read(cx);

    if cx.reduce_motion() || self.transition.duration.is_zero() {
      if snapshot.from != target || snapshot.target != target {
        state.update(cx, |state, _| {
          state.from = target;
          state.target = target;
        });
      }
      return (stable_sample(self.present), 1.0);
    }

    // Sample the outgoing delay and easing before installing the new policy.
    let mut sample = snapshot.sample(now);
    if snapshot.target != target {
      let from = sample.0.progress;
      let mut transition = self.transition;
      // Presence has only two endpoints, so the remaining distance is also
      // the duration factor, even after multiple reversals.
      transition.duration = transition.duration.mul_f32((target - from).abs().min(1.0));
      let next = PresenceState {
        from,
        target,
        started_at: now,
        transition,
      };
      sample = next.sample(now);
      state.update(cx, |state, _| *state = next);
    }

    if matches!(
      sample.0.status,
      MotionStatus::Delayed | MotionStatus::Running
    ) {
      window.request_animation_frame();
    }
    sample
  }
}

struct PresenceState {
  from: f32,
  target: f32,
  started_at: Instant,
  transition: Transition,
}

impl PresenceState {
  fn sample(&self, now: Instant) -> (PresenceSample, f32) {
    let present = self.target == 1.0;
    let elapsed = now.saturating_duration_since(self.started_at);
    let (progress, status) = self.transition.progress(elapsed, self.transition.duration);
    if self.from == self.target || status == MotionStatus::Finished {
      return (stable_sample(present), 1.0);
    }

    let phase_progress = self.transition.sample(progress);
    let sample = PresenceSample {
      phase: if present {
        PresencePhase::Entering
      } else {
        PresencePhase::Exiting
      },
      progress: interpolate(self.from, self.target, phase_progress),
      status,
    };
    (sample, phase_progress)
  }
}

fn stable_sample(present: bool) -> PresenceSample {
  PresenceSample {
    phase: if present {
      PresencePhase::Present
    } else {
      PresencePhase::Absent
    },
    progress: if present { 1.0 } else { 0.0 },
    status: MotionStatus::Finished,
  }
}

fn interpolate(from: f32, to: f32, progress: f32) -> f32 {
  from + (to - from) * progress
}
