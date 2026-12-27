// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Ported and adapted from gpui-tray (https://github.com/Yamrc/gpui-tray),
// Copyright (c) Yamrc, MPL-2.0. Modifications: menu items carry string ids,
// the icon is supplied as raw bytes, and tracing is used instead of log.

//! StatusNotifierItem + `com.canonical.dbusmenu` D-Bus services.
//!
//! Ported from gpui-tray (MPL-2.0).

use std::{
  collections::HashMap,
  ops::RangeInclusive,
  sync::{Arc, Mutex},
};

use tracing::debug;
use zbus::{Connection, ObjectPath, Variant, interface};

use super::{
  super::{TrayBackendError, TrayMenuItem, TrayResult},
  Pixmap,
};

const STATUS_NOTIFIER_ITEM_PATH: &str = "/StatusNotifierItem";
const DBUS_MENU_PATH: &str = "/MenuBar";
const STATUS_NOTIFIER_ITEM_IFACE: &str = "org.kde.StatusNotifierItem";
const DBUS_MENU_IFACE: &str = "com.canonical.dbusmenu";
const STATUS_NOTIFIER_WATCHER: &str = "org.kde.StatusNotifierWatcher";
const STATUS_NOTIFIER_WATCHER_PATH: &str = "/StatusNotifierWatcher";

pub(crate) type PixmapData = Vec<u8>;
pub(crate) type PixmapTuple = (i32, i32, PixmapData);
pub(crate) type Tooltip = (String, Vec<PixmapTuple>, String, String);
pub(crate) type LayoutItem = (
  i32,
  HashMap<String, Variant<'static>>,
  Vec<Variant<'static>>,
);
pub(crate) type LayoutResult = (u32, LayoutItem);

#[derive(Debug, Clone)]
pub(crate) enum TrayEvent {
  Activate { x: i32, y: i32 },
  SecondaryActivate { x: i32, y: i32 },
  ContextMenu { x: i32, y: i32 },
  MenuClicked { item_id: i32, action_id: String },
}

pub(crate) struct ItemState {
  pub id: String,
  pub title: String,
  pub tooltip: String,
  pub icon: Option<Vec<Pixmap>>,
}

impl ItemState {
  pub fn new() -> Self {
    Self {
      id: String::new(),
      title: String::new(),
      tooltip: String::new(),
      icon: None,
    }
  }
}

pub(crate) struct StatusNotifierItem {
  state: Arc<Mutex<ItemState>>,
  event_sender: std::sync::mpsc::Sender<TrayEvent>,
}

impl StatusNotifierItem {
  pub fn new(
    state: Arc<Mutex<ItemState>>, event_sender: std::sync::mpsc::Sender<TrayEvent>,
  ) -> Self {
    Self {
      state,
      event_sender,
    }
  }
}

#[interface(name = "org.kde.StatusNotifierItem")]
impl StatusNotifierItem {
  #[zbus(property)]
  fn category(&self) -> &str {
    "ApplicationStatus"
  }

  #[zbus(property)]
  fn id(&self) -> String {
    self.state.lock().map(|s| s.id.clone()).unwrap_or_default()
  }

  #[zbus(property)]
  fn title(&self) -> String {
    self
      .state
      .lock()
      .map(|s| s.title.clone())
      .unwrap_or_default()
  }

  #[zbus(property)]
  fn status(&self) -> &str {
    "Active"
  }

  #[zbus(property, name = "IconName")]
  fn icon_name(&self) -> &str {
    ""
  }

  #[zbus(property, name = "IconPixmap")]
  fn icon_pixmap(&self) -> Vec<PixmapTuple> {
    self
      .state
      .lock()
      .ok()
      .and_then(|s| {
        s.icon.as_ref().map(|pixmaps| {
          pixmaps
            .iter()
            .map(|p| (p.width, p.height, p.data.clone()))
            .collect()
        })
      })
      .unwrap_or_default()
  }

  #[zbus(property, name = "ToolTip")]
  fn tooltip(&self) -> Tooltip {
    // Recover a poisoned lock: the item state is still valid after a panic.
    let state = self
      .state
      .lock()
      .unwrap_or_else(|poisoned| poisoned.into_inner());
    (
      String::new(),
      Vec::new(),
      state.tooltip.clone(),
      String::new(),
    )
  }

  #[zbus(property)]
  fn menu(&self) -> ObjectPath<'_> {
    ObjectPath::from_static_str(DBUS_MENU_PATH)
      .unwrap_or_else(|_| ObjectPath::from_static_str("/").unwrap())
  }

  #[zbus(property)]
  fn item_is_menu(&self) -> bool {
    false
  }

  fn activate(&self, x: i32, y: i32) {
    debug!("Received activate with position=({x}, {y})");
    let _ = self.event_sender.send(TrayEvent::Activate { x, y });
  }

  fn secondary_activate(&self, x: i32, y: i32) {
    debug!("Received secondary_activate with position=({x}, {y})");
    let _ = self
      .event_sender
      .send(TrayEvent::SecondaryActivate { x, y });
  }

  fn context_menu(&self, x: i32, y: i32) {
    debug!("Received context_menu with position=({x}, {y})");
    let _ = self.event_sender.send(TrayEvent::ContextMenu { x, y });
  }

  fn scroll(&self, _delta: i32, _orientation: &str) {}
}

struct MenuItem {
  id: i32,
  label: String,
  enabled: bool,
  visible: bool,
  item_type: MenuItemType,
  children: Vec<i32>,
}

enum MenuItemType {
  Action(String),
  Submenu,
  Separator,
}

pub(crate) struct MenuState {
  items: HashMap<i32, MenuItem>,
  // D-Bus clicks carry no revision. Never recycle an ID across layouts.
  item_ids: RangeInclusive<i32>,
  revision: u32,
}

impl MenuState {
  pub fn new() -> Self {
    let mut state = Self {
      items: HashMap::new(),
      item_ids: 1..=i32::MAX,
      revision: 1,
    };
    state.clear();
    state
  }

  pub fn clear(&mut self) {
    self.items.clear();
    self.items.insert(
      0,
      MenuItem {
        id: 0,
        label: String::new(),
        enabled: true,
        visible: true,
        item_type: MenuItemType::Submenu,
        children: Vec::new(),
      },
    );
  }

  pub fn add_item(&mut self, entry: &TrayMenuItem, parent_id: i32) -> TrayResult<()> {
    let id = self
      .item_ids
      .next()
      .ok_or_else(|| TrayBackendError::platform("DBusMenu", "menu item IDs exhausted"))?;
    let (label, enabled, item_type) = match entry {
      TrayMenuItem::Action { id, label, enabled } => {
        (label.clone(), *enabled, MenuItemType::Action(id.clone()))
      }
      TrayMenuItem::Submenu { label, .. } => (label.clone(), true, MenuItemType::Submenu),
      TrayMenuItem::Separator => (String::new(), false, MenuItemType::Separator),
    };
    self.items.insert(
      id,
      MenuItem {
        id,
        label,
        enabled,
        visible: true,
        item_type,
        children: Vec::new(),
      },
    );
    if let Some(parent) = self.items.get_mut(&parent_id) {
      parent.children.push(id);
    }
    if let TrayMenuItem::Submenu { items, .. } = entry {
      for child in items {
        self.add_item(child, id)?;
      }
    }
    Ok(())
  }

  pub fn enabled_action(&self, id: i32) -> Option<&str> {
    let item = self.items.get(&id)?;
    match &item.item_type {
      MenuItemType::Action(action) if item.enabled && item.visible => Some(action),
      _ => None,
    }
  }

  pub fn mark_updated(&mut self) {
    self.revision = self.revision.wrapping_add(1);
  }

  pub fn revision(&self) -> u32 {
    self.revision
  }

  fn item_to_properties(
    &self, item: &MenuItem, property_names: &[String],
  ) -> HashMap<String, Variant<'static>> {
    let mut props = HashMap::new();
    let include_all = property_names.is_empty();

    if include_all || property_names.iter().any(|p| p == "label") {
      props.insert("label".to_string(), Variant::from(item.label.clone()));
    }

    if include_all || property_names.iter().any(|p| p == "enabled") {
      props.insert("enabled".to_string(), Variant::from(item.enabled));
    }

    if include_all || property_names.iter().any(|p| p == "visible") {
      props.insert("visible".to_string(), Variant::from(item.visible));
    }

    if include_all || property_names.iter().any(|p| p == "type") {
      let type_str = match item.item_type {
        MenuItemType::Action(_) | MenuItemType::Submenu => "standard",
        MenuItemType::Separator => "separator",
      };
      props.insert("type".to_string(), Variant::from(type_str));
    }

    if !item.children.is_empty()
      && (include_all || property_names.iter().any(|p| p == "children-display"))
    {
      props.insert("children-display".to_string(), Variant::from("submenu"));
    }

    props
  }

  fn build_layout(
    &self, item_id: i32, recursion_depth: i32, property_names: &[String],
  ) -> LayoutItem {
    let item = match self.items.get(&item_id) {
      Some(item) => item,
      None => return (item_id, HashMap::new(), Vec::new()),
    };

    let properties = self.item_to_properties(item, property_names);

    let children = if recursion_depth != 0 {
      item
        .children
        .iter()
        .map(|&child_id| {
          let (id, props, _) = self.build_layout(child_id, recursion_depth - 1, property_names);
          let tuple: LayoutItem = (id, props, Vec::new());
          Variant::from(tuple)
        })
        .collect()
    } else {
      Vec::new()
    };

    (item.id, properties, children)
  }
}

pub(crate) struct DBusMenu {
  state: Arc<Mutex<MenuState>>,
  event_sender: std::sync::mpsc::Sender<TrayEvent>,
}

impl DBusMenu {
  pub fn new(
    state: Arc<Mutex<MenuState>>, event_sender: std::sync::mpsc::Sender<TrayEvent>,
  ) -> Self {
    Self {
      state,
      event_sender,
    }
  }
}

#[interface(name = "com.canonical.dbusmenu")]
impl DBusMenu {
  #[zbus(property)]
  fn version(&self) -> u32 {
    3
  }

  #[zbus(property)]
  fn status(&self) -> &str {
    "normal"
  }

  fn get_layout(
    &self, parent_id: i32, recursion_depth: i32, property_names: Vec<String>,
  ) -> LayoutResult {
    debug!("DBusMenu::get_layout called: parent_id={parent_id}, recursion_depth={recursion_depth}");

    // Recover a poisoned lock: the menu state is still valid after a panic.
    let state = self
      .state
      .lock()
      .unwrap_or_else(|poisoned| poisoned.into_inner());
    let layout = state.build_layout(parent_id, recursion_depth, &property_names);
    debug!("DBusMenu::get_layout returning children={}", layout.2.len());
    (state.revision(), layout)
  }

  fn get_group_properties(
    &self, ids: Vec<i32>, property_names: Vec<String>,
  ) -> Vec<(i32, HashMap<String, Variant<'static>>)> {
    // Recover a poisoned lock: the menu state is still valid after a panic.
    let state = self
      .state
      .lock()
      .unwrap_or_else(|poisoned| poisoned.into_inner());
    ids
      .into_iter()
      .filter_map(|id| {
        state.items.get(&id).map(|item| {
          let props = state.item_to_properties(item, &property_names);
          (id, props)
        })
      })
      .collect()
  }

  fn get_property(&self, id: i32, name: String) -> Variant<'_> {
    // Recover a poisoned lock: the menu state is still valid after a panic.
    let state = self
      .state
      .lock()
      .unwrap_or_else(|poisoned| poisoned.into_inner());
    state
      .items
      .get(&id)
      .and_then(|item| {
        state
          .item_to_properties(item, std::slice::from_ref(&name))
          .into_iter()
          .find(|(k, _)| k == &name)
          .map(|(_, v)| v)
      })
      .unwrap_or_else(|| Variant::from(""))
  }

  fn event(&self, id: i32, event_id: String, _data: Variant<'_>, _timestamp: u32) {
    debug!("Received menu_event with id={id}, event_id={event_id}");
    if event_id == "clicked"
      && let Ok(state) = self.state.lock()
      && let Some(action) = state.enabled_action(id)
    {
      let _ = self.event_sender.send(TrayEvent::MenuClicked {
        item_id: id,
        action_id: action.to_owned(),
      });
    }
  }

  fn event_group(&self, _events: Vec<(i32, String, Variant<'_>, u32)>) -> Vec<i32> {
    Vec::new()
  }

  fn about_to_show(&self, _id: i32) -> bool {
    false
  }

  fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
    (Vec::new(), Vec::new())
  }
}

pub(crate) struct DbusService {
  connection: Arc<Connection>,
}

impl DbusService {
  /// Builds the service on the calling thread.
  ///
  /// The D-Bus calls are asynchronous, so this drives them to completion on the
  /// calling thread with [`zbus::block_on`]; zbus's own runtime does the I/O in
  /// between polls, which is what lets the tray worker stay a plain thread.
  pub fn new(
    item_state: Arc<Mutex<ItemState>>, menu_state: Arc<Mutex<MenuState>>,
    event_sender: std::sync::mpsc::Sender<TrayEvent>,
  ) -> Result<Self, zbus::Error> {
    zbus::block_on(Self::connect(item_state, menu_state, event_sender))
  }

  async fn connect(
    item_state: Arc<Mutex<ItemState>>, menu_state: Arc<Mutex<MenuState>>,
    event_sender: std::sync::mpsc::Sender<TrayEvent>,
  ) -> Result<Self, zbus::Error> {
    let service_name = format!(
      "org.freedesktop.StatusNotifierItem-WOOCRAFT-{}",
      std::process::id()
    );

    debug!("D-Bus service create with name={service_name}");

    let item = StatusNotifierItem::new(item_state, event_sender.clone());
    let menu = DBusMenu::new(menu_state, event_sender);

    // Request the name and serve the objects atomically so no method
    // calls are lost (avoids the "requesting name before setting up the
    // object server" warning).
    let connection = Arc::new(
      zbus::connection::Builder::session()
        .name(service_name.as_str())
        .serve_at(STATUS_NOTIFIER_ITEM_PATH, item)
        .serve_at(DBUS_MENU_PATH, menu)
        .build()
        .await?,
    );

    register_status_notifier_item(&connection, service_name.as_str()).await?;

    Ok(Self { connection })
  }

  pub fn notify_updated(&self, menu_revision: u32) -> Result<(), zbus::Error> {
    zbus::block_on(self.announce(menu_revision))
  }

  async fn announce(&self, menu_revision: u32) -> Result<(), zbus::Error> {
    self
      .connection
      .emit_signal(
        None::<&str>,
        STATUS_NOTIFIER_ITEM_PATH,
        STATUS_NOTIFIER_ITEM_IFACE,
        "NewIcon",
        &(),
      )
      .await?;

    self
      .connection
      .emit_signal(
        None::<&str>,
        STATUS_NOTIFIER_ITEM_PATH,
        STATUS_NOTIFIER_ITEM_IFACE,
        "NewToolTip",
        &(),
      )
      .await?;

    self
      .connection
      .emit_signal(
        None::<&str>,
        STATUS_NOTIFIER_ITEM_PATH,
        STATUS_NOTIFIER_ITEM_IFACE,
        "NewTitle",
        &(),
      )
      .await?;

    self
      .connection
      .emit_signal(
        None::<&str>,
        DBUS_MENU_PATH,
        DBUS_MENU_IFACE,
        "LayoutUpdated",
        &(menu_revision, 0i32),
      )
      .await?;

    debug!("dbus notify_updated: menu_revision={menu_revision}");
    Ok(())
  }
}

async fn register_status_notifier_item(
  connection: &Connection, service_name: &str,
) -> Result<(), zbus::Error> {
  let proxy = zbus::Proxy::new(
    connection,
    STATUS_NOTIFIER_WATCHER,
    STATUS_NOTIFIER_WATCHER_PATH,
    STATUS_NOTIFIER_WATCHER,
  )
  .await?;

  if let Err(err) = proxy
    .call_method("RegisterStatusNotifierItem", &(STATUS_NOTIFIER_ITEM_PATH,))
    .await
  {
    debug!("RegisterStatusNotifierItem by path failed: {err}; fallback to service name");
    proxy
      .call_method("RegisterStatusNotifierItem", &(service_name,))
      .await?;
  }

  Ok(())
}
