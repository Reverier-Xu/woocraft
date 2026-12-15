//! Tray runtime stored as a GPUI global, plus the `TrayAppContext` extension.
//!
//! Ported from gpui-tray (MPL-2.0), adapted so menu clicks carry string ids
//! and the event receiver is exposed to the application.

use std::sync::Arc;

use gpui::{App, Global};

use super::{Tray, TrayError, TrayEvent, TrayResult, platform::PlatformTray};

pub(crate) struct TrayRuntime {
  backend: Arc<dyn PlatformTray>,
  current_tray: Option<Tray>,
  events: crossbeam_channel::Receiver<TrayEvent>,
}

impl Global for TrayRuntime {}

impl TrayRuntime {
  fn new(_cx: &mut App) -> TrayResult<Self> {
    let (backend, events) = super::create_platform_tray()?;
    Ok(Self {
      backend: Arc::from(backend),
      current_tray: None,
      events,
    })
  }

  pub(crate) fn events(cx: &App) -> Option<crossbeam_channel::Receiver<TrayEvent>> {
    cx.try_global::<TrayRuntime>()
      .map(|runtime| runtime.events.clone())
  }
}

impl Drop for TrayRuntime {
  fn drop(&mut self) {
    let _ = self.backend.shutdown();
  }
}

/// GPUI `App` extension for managing the system tray.
pub trait TrayAppContext {
  /// Creates (or replaces) the tray icon with the given configuration.
  fn set_tray(&mut self, tray: Tray) -> TrayResult<()>;

  /// Returns the currently configured tray, if any.
  fn tray(&self) -> Option<&Tray>;

  /// Mutates the current tray configuration and pushes it to the backend.
  fn update_tray(&mut self, f: impl FnOnce(&mut Tray)) -> TrayResult<Tray>;

  /// Removes the tray icon.
  fn remove_tray(&mut self) -> TrayResult<()>;
}

impl TrayAppContext for App {
  fn set_tray(&mut self, tray: Tray) -> TrayResult<()> {
    let mut runtime = if self.has_global::<TrayRuntime>() {
      self.remove_global::<TrayRuntime>()
    } else {
      TrayRuntime::new(self)?
    };

    // Apply the snapshot; on failure restore the runtime untouched so a
    // transient backend error never destroys the tray via `Drop`.
    if let Err(err) = runtime.backend.set_tray(&tray) {
      self.set_global(runtime);
      return Err(err);
    }
    runtime.current_tray = Some(tray);

    self.set_global(runtime);
    Ok(())
  }

  fn tray(&self) -> Option<&Tray> {
    self
      .try_global::<TrayRuntime>()
      .and_then(|runtime| runtime.current_tray.as_ref())
  }

  fn update_tray(&mut self, f: impl FnOnce(&mut Tray)) -> TrayResult<Tray> {
    if !self.has_global::<TrayRuntime>() {
      return Err(TrayError::NotFound);
    }

    let mut runtime = self.remove_global::<TrayRuntime>();
    let Some(tray) = runtime.current_tray.as_mut() else {
      self.set_global(runtime);
      return Err(TrayError::NotFound);
    };

    let previous = tray.clone();
    f(tray);
    let updated = tray.clone();

    // On failure restore the previous snapshot and the runtime, so a
    // transient backend error neither mutates nor destroys the tray.
    if let Err(err) = runtime.backend.set_tray(&updated) {
      *tray = previous;
      self.set_global(runtime);
      return Err(err);
    }

    self.set_global(runtime);
    Ok(updated)
  }

  fn remove_tray(&mut self) -> TrayResult<()> {
    if !self.has_global::<TrayRuntime>() {
      return Err(TrayError::NotFound);
    }

    let mut runtime = self.remove_global::<TrayRuntime>();
    if runtime.current_tray.is_none() {
      self.set_global(runtime);
      return Err(TrayError::NotFound);
    }

    // On failure restore the runtime so a transient backend error never
    // destroys the tray via `Drop`.
    if let Err(err) = runtime.backend.remove_tray() {
      self.set_global(runtime);
      return Err(err);
    }
    runtime.current_tray = None;
    self.set_global(runtime);
    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use std::sync::Arc;

  use gpui::TestAppContext;

  use super::{TrayAppContext, TrayRuntime};
  use crate::widgets::tray::{
    Tray, TrayBackendError, TrayError, TrayEvent, TrayResult, platform::PlatformTray,
  };

  /// A backend that always fails, so the error-recovery paths can be
  /// exercised without touching a real platform backend.
  struct FailingBackend;

  impl PlatformTray for FailingBackend {
    fn set_tray(&self, _: &Tray) -> TrayResult<()> {
      Err(TrayError::Backend(TrayBackendError::ChannelSend))
    }

    fn remove_tray(&self) -> TrayResult<()> {
      Err(TrayError::Backend(TrayBackendError::ChannelSend))
    }

    fn shutdown(&self) -> TrayResult<()> {
      Ok(())
    }
  }

  fn runtime_with(backend: Arc<dyn PlatformTray>, current_tray: Option<Tray>) -> TrayRuntime {
    let (_sender, events) = crossbeam_channel::unbounded::<TrayEvent>();
    TrayRuntime {
      backend,
      current_tray,
      events,
    }
  }

  #[gpui::test]
  fn failed_set_tray_restores_the_global(cx: &mut TestAppContext) {
    cx.update(|cx| {
      cx.set_global(runtime_with(Arc::new(FailingBackend), None));
      assert!(cx.set_tray(Tray::new()).is_err());
      // A transient backend error must not destroy the runtime via `Drop`.
      assert!(cx.has_global::<TrayRuntime>());
      assert!(cx.tray().is_none());
    });
  }

  #[gpui::test]
  fn failed_update_tray_restores_and_rolls_back(cx: &mut TestAppContext) {
    cx.update(|cx| {
      cx.set_global(runtime_with(Arc::new(FailingBackend), Some(Tray::new())));
      let result = cx.update_tray(|tray| tray.tooltip = Some("changed".into()));
      assert!(result.is_err());
      assert!(cx.has_global::<TrayRuntime>());
      // The failed update must roll back the in-memory snapshot.
      assert!(cx.tray().is_some_and(|tray| tray.tooltip.is_none()));
    });
  }

  #[gpui::test]
  fn failed_remove_tray_restores_the_global(cx: &mut TestAppContext) {
    cx.update(|cx| {
      cx.set_global(runtime_with(Arc::new(FailingBackend), Some(Tray::new())));
      assert!(cx.remove_tray().is_err());
      assert!(cx.has_global::<TrayRuntime>());
      assert!(cx.tray().is_some());
    });
  }
}
