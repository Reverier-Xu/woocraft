// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Ported and adapted from gpui-tray (https://github.com/Yamrc/gpui-tray),
// Copyright (c) Yamrc, MPL-2.0. Modifications: menu items carry string ids,
// the icon is supplied as raw bytes, and tracing is used instead of log.

//! Windows system tray backend using `Shell_NotifyIconW` on a dedicated
//! win32 message loop thread.
//!
//! Ported from gpui-tray (MPL-2.0); adapted so menu entries carry string ids
//! and the icon is supplied as raw bytes.

use std::{
  cell::{Cell, RefCell},
  collections::HashMap,
  ffi::OsStr,
  hash::{DefaultHasher, Hash, Hasher},
  os::windows::ffi::OsStrExt,
  rc::Rc,
  thread,
  time::Duration,
};

use crossbeam_channel::Receiver;
use tracing::{debug, error};
use windows::{
  Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    UI::{
      Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        Shell_NotifyIconW,
      },
      WindowsAndMessaging::{
        AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW, HICON,
        HMENU, ICONINFO, MF_DISABLED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG, PM_REMOVE,
        PeekMessageW, PostMessageW, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
        SetWindowLongPtrW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD,
        TrackPopupMenu, TranslateMessage, UnregisterClassW, WINDOW_EX_STYLE, WM_APP,
        WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_MBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW, WS_POPUP,
      },
    },
  },
  core::{Owned, PCWSTR},
};

use super::{
  Tray, TrayEvent, TrayMenuItem, TrayMouseButton,
  platform::{PlatformTray, TrayBackendError, TrayError, TrayResult},
};

const WM_TRAYICON: u32 = WM_APP + 71;
const TRAY_CLASS_NAME: &str = "WOOCRAFT::Tray";
const TRAY_ID: u32 = 1;

enum BackendCommand {
  SetTray { tray: Tray },
  RemoveTray,
  TaskbarCreated,
  IconDecoded(TrayResult<DecodedIcon>),
  Shutdown,
}

// The message loop and nested window procedures share this state on one thread.
// Release RefCell guards before Win32 calls, including handle destruction.
struct TrayWindowState {
  event_tx: crossbeam_channel::Sender<TrayEvent>,
  command_tx: std::sync::mpsc::Sender<BackendCommand>,
  current_tray: RefCell<Option<Rc<Tray>>>,
  current_icon: RefCell<Option<Owned<HICON>>>,
  registered: Cell<bool>,
  decode_tx: std::sync::mpsc::SyncSender<Vec<u8>>,
  decoding_icon_key: Cell<Option<u64>>,
  current_icon_key: Cell<Option<u64>>,
  taskbar_restart_msg: u32,
}

impl TrayWindowState {
  fn new(
    event_tx: crossbeam_channel::Sender<TrayEvent>,
    command_tx: std::sync::mpsc::Sender<BackendCommand>,
  ) -> TrayResult<Self> {
    let (decode_tx, decode_rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(1);
    let result_tx = command_tx.clone();
    thread::Builder::new()
      .name("woocraft-tray-icon".to_string())
      .spawn(move || {
        for bytes in decode_rx {
          let decoded = decode_icon(&bytes);
          if result_tx
            .send(BackendCommand::IconDecoded(decoded))
            .is_err()
          {
            break;
          }
        }
      })
      .map_err(|err| TrayBackendError::platform("spawn icon decoder", err.to_string()))?;

    Ok(Self {
      event_tx,
      command_tx,
      current_tray: RefCell::new(None),
      current_icon: RefCell::new(None),
      registered: Cell::new(false),
      decode_tx,
      decoding_icon_key: Cell::new(None),
      current_icon_key: Cell::new(None),
      taskbar_restart_msg: unsafe { RegisterWindowMessageW(windows::core::w!("TaskbarCreated")) },
    })
  }

  fn requested_icon_key(&self) -> Option<u64> {
    let tray = self.current_tray.borrow();
    let tray = tray.as_ref().filter(|tray| tray.visible)?;
    tray.icon_bytes.as_deref().map(icon_key)
  }
}

pub(crate) struct WindowsBackend {
  command_tx: std::sync::mpsc::Sender<BackendCommand>,
}

impl PlatformTray for WindowsBackend {
  /// Fire-and-forget: the message-loop thread applies the snapshot in the
  /// background so the caller is never blocked.
  fn set_tray(&self, tray: &Tray) -> TrayResult<()> {
    self
      .command_tx
      .send(BackendCommand::SetTray { tray: tray.clone() })
      .map_err(|_| TrayError::Backend(TrayBackendError::ChannelSend))
  }

  fn remove_tray(&self) -> TrayResult<()> {
    self
      .command_tx
      .send(BackendCommand::RemoveTray)
      .map_err(|_| TrayError::Backend(TrayBackendError::ChannelSend))
  }

  fn shutdown(&self) -> TrayResult<()> {
    if self.command_tx.send(BackendCommand::Shutdown).is_err() {
      return Err(TrayError::RuntimeClosed);
    }
    Ok(())
  }
}

pub(crate) fn create() -> TrayResult<(Box<dyn PlatformTray>, Receiver<TrayEvent>)> {
  let (command_tx, command_rx) = std::sync::mpsc::channel::<BackendCommand>();
  let (event_tx, event_rx) = crossbeam_channel::unbounded::<TrayEvent>();
  let (boot_tx, boot_rx) = std::sync::mpsc::channel::<TrayResult<()>>();

  let thread_command_tx = command_tx.clone();
  thread::Builder::new()
    .name("woocraft-tray-windows".to_string())
    .spawn(move || {
      backend_thread_main(command_rx, thread_command_tx, event_tx, boot_tx);
    })
    .map_err(|err| TrayError::Backend(TrayBackendError::platform("spawn", err.to_string())))?;

  boot_rx
    .recv()
    .map_err(|_| TrayError::Backend(TrayBackendError::ChannelReceive))??;

  Ok((Box::new(WindowsBackend { command_tx }), event_rx))
}

fn backend_thread_main(
  command_rx: std::sync::mpsc::Receiver<BackendCommand>,
  command_tx: std::sync::mpsc::Sender<BackendCommand>,
  event_tx: crossbeam_channel::Sender<TrayEvent>, boot_tx: std::sync::mpsc::Sender<TrayResult<()>>,
) {
  let state = match TrayWindowState::new(event_tx, command_tx) {
    Ok(state) => state,
    Err(err) => {
      let _ = boot_tx.send(Err(err));
      return;
    }
  };
  let class_name = encode_wide(TRAY_CLASS_NAME);
  let wc = WNDCLASSW {
    lpfnWndProc: Some(window_proc),
    lpszClassName: PCWSTR(class_name.as_ptr()),
    ..Default::default()
  };

  let atom = unsafe { RegisterClassW(&wc) };
  if atom == 0 {
    let _ = boot_tx.send(Err(
      TrayBackendError::platform("RegisterClassW", "returned atom=0").into(),
    ));
    return;
  }

  // TaskbarCreated is broadcast to top-level windows, not message-only ones.
  // Keep this unowned popup hidden by omitting WS_VISIBLE.
  let hwnd = unsafe {
    CreateWindowExW(
      WINDOW_EX_STYLE(0),
      PCWSTR(class_name.as_ptr()),
      None,
      WS_POPUP,
      0,
      0,
      0,
      0,
      None,
      None,
      None,
      None,
    )
  };

  let hwnd = match hwnd {
    Ok(hwnd) => hwnd,
    Err(err) => {
      debug!("CreateWindowExW failed: {err:?}");
      let _ = boot_tx.send(Err(
        TrayBackendError::platform("CreateWindowExW", format!("{err:?}")).into(),
      ));
      unsafe {
        let _ = UnregisterClassW(PCWSTR(class_name.as_ptr()), None);
      }
      return;
    }
  };

  // Publish only a shared pointer, after creation. The guard keeps the state
  // borrowed at this address until it unlinks the window, even on unwind.
  let window = TrayWindow {
    hwnd,
    state: &state,
  };
  unsafe {
    SetWindowLongPtrW(
      hwnd,
      GWLP_USERDATA,
      std::ptr::from_ref(window.state) as isize,
    )
  };
  let _ = boot_tx.send(Ok(()));

  let mut running = true;
  while running {
    process_window_messages();

    match command_rx.recv_timeout(Duration::from_millis(10)) {
      Ok(cmd) => {
        running = handle_command(hwnd, &state, cmd);
        while let Ok(cmd) = command_rx.try_recv() {
          if !handle_command(hwnd, &state, cmd) {
            running = false;
            break;
          }
        }
      }
      Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
      Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
        running = false;
      }
    }
  }

  drop(window);
  unsafe {
    let _ = UnregisterClassW(PCWSTR(class_name.as_ptr()), None);
  }
}

fn process_window_messages() {
  let mut msg = MSG::default();
  while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() } {
    unsafe {
      let _ = TranslateMessage(&msg);
      DispatchMessageW(&msg);
    }
  }
}

fn handle_command(hwnd: HWND, state: &TrayWindowState, cmd: BackendCommand) -> bool {
  match cmd {
    BackendCommand::SetTray { tray } => {
      if let Err(err) = apply_tray_snapshot(hwnd, state, tray) {
        error!("failed to apply tray snapshot: {err}");
      }
      // Keep the latest icon ready even while Explorer is unavailable.
      schedule_icon_decode(state);
      true
    }
    BackendCommand::TaskbarCreated => {
      state.registered.set(false);
      let visible = state
        .current_tray
        .borrow()
        .as_ref()
        .is_some_and(|tray| tray.visible);
      if visible && let Err(err) = add_or_update_icon(hwnd, state) {
        error!("failed to restore tray icon: {err}");
      }
      true
    }
    BackendCommand::RemoveTray => {
      state.current_tray.take();
      state.current_icon_key.set(None);
      remove_tray_icon(hwnd, state);
      state.current_icon.take();
      true
    }
    BackendCommand::IconDecoded(decoded) => {
      let Some(icon_key) = state.decoding_icon_key.take() else {
        return true;
      };
      if state.requested_icon_key() != Some(icon_key) {
        schedule_icon_decode(state);
        return true;
      }

      match decoded {
        Ok(decoded) => match create_hicon(&decoded) {
          Ok(icon) => {
            state.current_icon.replace(Some(icon));
            state.current_icon_key.set(Some(icon_key));
            if let Err(err) = add_or_update_icon(hwnd, state) {
              error!("failed to apply decoded icon: {err}");
            }
          }
          Err(err) => {
            error!("failed to create icon handle: {err}");
          }
        },
        Err(err) => {
          error!("failed to decode tray icon: {err}");
        }
      }
      true
    }
    BackendCommand::Shutdown => false,
  }
}

fn schedule_icon_decode(state: &TrayWindowState) {
  // The latest snapshot doubles as the pending request. Never enqueue a second
  // decode until the first result arrives, even when the icon changes rapidly.
  if state.decoding_icon_key.get().is_some() {
    return;
  }
  let Some(key) = state.requested_icon_key() else {
    return;
  };
  if state.current_icon_key.get() == Some(key) {
    return;
  }

  let tray = state.current_tray.borrow();
  if let Some(bytes) = tray.as_ref().and_then(|tray| tray.icon_bytes.as_ref()) {
    match state.decode_tx.try_send(bytes.clone()) {
      Ok(()) => state.decoding_icon_key.set(Some(key)),
      Err(err) => error!("failed to schedule tray icon decode: {err}"),
    }
  }
}

fn apply_tray_snapshot(hwnd: HWND, state: &TrayWindowState, tray: Tray) -> TrayResult<()> {
  let tray = Rc::new(tray);
  state.current_tray.replace(Some(tray.clone()));

  if !tray.visible {
    remove_tray_icon(hwnd, state);
    state.current_icon.take();
    state.current_icon_key.set(None);
    return Ok(());
  }

  if tray.icon_bytes.is_none() {
    state.current_icon.take();
    state.current_icon_key.set(None);
  }

  add_or_update_icon(hwnd, state)
}

fn add_or_update_icon(hwnd: HWND, state: &TrayWindowState) -> TrayResult<()> {
  let Some(tray) = state.current_tray.borrow().clone() else {
    return Err(TrayError::NotFound);
  };

  let mut tip = [0u16; 128];
  if let Some(tooltip) = &tray.tooltip {
    for (index, ch) in encode_wide(tooltip.as_ref())
      .into_iter()
      .take(127)
      .enumerate()
    {
      tip[index] = ch;
    }
  }

  // Only the outer command loop replaces the icon, never a nested callback.
  let hicon = state
    .current_icon
    .borrow()
    .as_deref()
    .copied()
    .unwrap_or_default();
  let flags = NIF_MESSAGE | NIF_TIP | NIF_ICON;
  let nid = NOTIFYICONDATAW {
    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
    hWnd: hwnd,
    uID: TRAY_ID,
    uFlags: flags,
    uCallbackMessage: WM_TRAYICON,
    hIcon: hicon,
    szTip: tip,
    ..unsafe { std::mem::zeroed() }
  };

  // A missed broadcast leaves a stale registration; a late one can arrive
  // after we've already restored the icon. Try the other operation just once.
  let ops = if state.registered.get() {
    [NIM_MODIFY, NIM_ADD]
  } else {
    [NIM_ADD, NIM_MODIFY]
  };
  let registered = ops
    .into_iter()
    .any(|op| unsafe { Shell_NotifyIconW(op, &nid).as_bool() });
  state.registered.set(registered);
  if !registered {
    return Err(
      TrayBackendError::platform("Shell_NotifyIconW", "add and modify both failed").into(),
    );
  }
  Ok(())
}

fn remove_tray_icon(hwnd: HWND, state: &TrayWindowState) {
  if !state.registered.get() {
    return;
  }

  let nid = NOTIFYICONDATAW {
    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
    hWnd: hwnd,
    uID: TRAY_ID,
    ..unsafe { std::mem::zeroed() }
  };
  let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
  state.registered.set(false);
}

struct TrayWindow<'a> {
  hwnd: HWND,
  state: &'a TrayWindowState,
}

impl Drop for TrayWindow<'_> {
  fn drop(&mut self) {
    // Shell notification and DestroyWindow can synchronously call window_proc.
    unsafe { SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0) };
    remove_tray_icon(self.hwnd, self.state);
    unsafe {
      let _ = DestroyWindow(self.hwnd);
    }
  }
}

unsafe extern "system" fn window_proc(
  hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM,
) -> LRESULT {
  let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const TrayWindowState;
  if ptr.is_null() {
    return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
  }

  // SAFETY: TrayWindow links this shared reference only on the owning thread
  // and unlinks it before the borrowed state can move or be dropped. Nested
  // dispatch gets another shared reference, never exclusive access.
  let state = unsafe { &*ptr };

  match msg {
    WM_TRAYICON => {
      let event = lparam.0 as u32;
      match event {
        WM_LBUTTONUP => dispatch_click(state, TrayMouseButton::Left),
        WM_MBUTTONUP => dispatch_click(state, TrayMouseButton::Middle),
        WM_RBUTTONUP => {
          dispatch_click(state, TrayMouseButton::Right);
          show_context_menu(hwnd, state);
        }
        WM_LBUTTONDBLCLK => {
          let _ = state.event_tx.send(TrayEvent::DoubleClick);
        }
        _ => {}
      }
      return LRESULT(0);
    }
    _ if state.taskbar_restart_msg != 0 && msg == state.taskbar_restart_msg => {
      // Shell calls can re-enter this procedure. Restore from the latest
      // snapshot on the command loop instead of nesting shell operations.
      let _ = state.command_tx.send(BackendCommand::TaskbarCreated);
      return LRESULT(0);
    }
    _ => {}
  }

  unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn dispatch_click(state: &TrayWindowState, button: TrayMouseButton) {
  let mut pos = POINT::default();
  let _ = unsafe { GetCursorPos(&mut pos) };
  let _ = state.event_tx.send(TrayEvent::Click {
    button,
    position: (pos.x as f32, pos.y as f32),
  });
}

fn show_context_menu(hwnd: HWND, state: &TrayWindowState) {
  let Some(tray) = state.current_tray.borrow().clone() else {
    return;
  };

  if tray.menu.is_empty() {
    return;
  }

  let mut next_id: u16 = 0;
  let mut menu_ids = HashMap::new();
  let Some(menu) = build_menu(&tray.menu, &mut next_id, &mut menu_ids) else {
    return;
  };

  let mut cursor = POINT::default();
  let _ = unsafe { GetCursorPos(&mut cursor) };
  // TrackPopupMenu pumps messages. Keep both the handle and its ID map local
  // so a nested popup cannot destroy the active menu or replace its mapping.
  let action_id = unsafe {
    let _ = SetForegroundWindow(hwnd);
    let selection = TrackPopupMenu(
      *menu,
      TPM_BOTTOMALIGN | TPM_LEFTALIGN | TPM_NONOTIFY | TPM_RETURNCMD,
      cursor.x,
      cursor.y,
      Some(0),
      hwnd,
      None,
    );
    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
    // TPM_RETURNCMD returns the selected command ID in BOOL, or zero on cancel.
    selection.0 as u16
  };
  if let Some(id) = menu_ids.remove(&action_id) {
    let _ = state.event_tx.send(TrayEvent::MenuClicked { id });
  }
}

fn build_menu(
  items: &[TrayMenuItem], next_id: &mut u16, menu_ids: &mut HashMap<u16, String>,
) -> Option<Owned<HMENU>> {
  // SAFETY: each fresh popup is ours until attached to a parent menu.
  let menu = unsafe { Owned::new(CreatePopupMenu().ok()?) };

  for item in items {
    match item {
      TrayMenuItem::Separator => unsafe {
        let _ = AppendMenuW(*menu, MF_SEPARATOR, 0, PCWSTR::null());
      },
      TrayMenuItem::Action { id, label, enabled } => {
        *next_id = next_id.saturating_add(1);
        let menu_id = *next_id;
        let wide = encode_wide(label.as_str());
        // Disabled actions are rendered greyed-out and never emit a click;
        // only enabled actions get a menu id mapping.
        let mut flags = MF_STRING;
        if !*enabled {
          flags |= MF_GRAYED | MF_DISABLED;
        }
        let result = unsafe { AppendMenuW(*menu, flags, menu_id as usize, PCWSTR(wide.as_ptr())) };
        if result.is_ok() && *enabled {
          menu_ids.insert(menu_id, id.clone());
        }
      }
      TrayMenuItem::Submenu { label, items } => {
        if let Some(sub) = build_menu(items, next_id, menu_ids) {
          let wide = encode_wide(label.as_str());
          if unsafe { AppendMenuW(*menu, MF_POPUP, sub.0 as usize, PCWSTR(wide.as_ptr())) }.is_ok()
          {
            // DestroyMenu on the parent now recursively destroys this submenu.
            let _ = Owned::into_raw(sub);
          }
        }
      }
    }
  }

  Some(menu)
}

fn encode_wide<S: AsRef<OsStr>>(s: S) -> Vec<u16> {
  s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

fn icon_key(bytes: &[u8]) -> u64 {
  let mut hasher = DefaultHasher::new();
  bytes.hash(&mut hasher);
  hasher.finish()
}

// ---------------------------------------------------------------------------
// Icon decode (ported from gpui-tray, MPL-2.0)
// ---------------------------------------------------------------------------

struct DecodedIcon {
  rgba: Vec<u8>,
  width: u32,
  height: u32,
}

fn decode_icon(bytes: &[u8]) -> TrayResult<DecodedIcon> {
  let decoded = image::load_from_memory(bytes).map_err(|_| TrayError::InvalidIcon)?;
  let resized = decoded.resize_to_fill(32, 32, image::imageops::FilterType::Lanczos3);
  let rgba = resized.to_rgba8().into_raw();
  Ok(DecodedIcon {
    rgba,
    width: 32,
    height: 32,
  })
}

fn create_hicon(decoded: &DecodedIcon) -> TrayResult<Owned<HICON>> {
  use windows::{
    Win32::Graphics::Gdi::{
      BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, GetDC, HDC,
      ReleaseDC,
    },
    core::BOOL,
  };

  struct ScreenDc(HDC);

  impl Drop for ScreenDc {
    fn drop(&mut self) {
      // SAFETY: paired with GetDC(None) on this same thread.
      unsafe { ReleaseDC(None, self.0) };
    }
  }

  // SAFETY: decode_icon always supplies a 32x32 RGBA buffer. The 32-bit DIB
  // has the same byte length and the monochrome mask rows are word aligned.
  // Owned releases each fresh bitmap after CreateIconIndirect copies it, or
  // on any intervening error. No bitmap is selected into a device context.
  unsafe {
    let hdc = GetDC(None);
    if hdc.is_invalid() {
      return Err(TrayBackendError::platform("GetDC", "invalid device context").into());
    }

    let hdc = ScreenDc(hdc);
    let bmi = BITMAPINFO {
      bmiHeader: BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: decoded.width as i32,
        biHeight: -(decoded.height as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: 0,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
      },
      bmiColors: [Default::default(); 1],
    };

    let mut bits = std::ptr::null_mut();
    let hbitmap = CreateDIBSection(Some(hdc.0), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
      .map_err(|err| TrayBackendError::platform("CreateDIBSection", format!("{err:?}")))?;

    let hbitmap = Owned::new(hbitmap);
    drop(hdc);
    if bits.is_null() {
      return Err(TrayError::InvalidIcon);
    }

    let (pixels, _) = decoded.rgba.as_chunks::<4>();
    let bgra: Vec<u8> = pixels
      .iter()
      .flat_map(|&[r, g, b, a]| [b, g, r, a])
      .collect();
    std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast(), bgra.len());

    let mut and_mask = vec![0xFFu8; (decoded.width.div_ceil(8) * decoded.height) as usize];
    for (i, &[_, _, _, alpha]) in pixels.iter().enumerate() {
      if alpha < 128 {
        let x = (i % decoded.width as usize) as u32;
        let y = (i / decoded.width as usize) as u32;
        let byte_index = (y * decoded.width.div_ceil(8) + (x / 8)) as usize;
        let bit_index = x % 8;
        and_mask[byte_index] &= !(1 << (7 - bit_index));
      }
    }

    let hmask = CreateBitmap(
      decoded.width as i32,
      decoded.height as i32,
      1,
      1,
      Some(and_mask.as_ptr() as *const _),
    );

    if hmask.is_invalid() {
      return Err(
        TrayBackendError::platform("CreateBitmap", "failed to create mask bitmap").into(),
      );
    }

    let hmask = Owned::new(hmask);
    let icon_info = ICONINFO {
      fIcon: BOOL(1),
      xHotspot: 0,
      yHotspot: 0,
      hbmMask: *hmask,
      hbmColor: *hbitmap,
    };

    let hicon = CreateIconIndirect(&icon_info)
      .map_err(|err| TrayBackendError::platform("CreateIconIndirect", format!("{err:?}")))?;

    if hicon.is_invalid() {
      return Err(TrayError::InvalidIcon);
    }

    Ok(Owned::new(hicon))
  }
}
