use std::time::Duration;

use gpui::{
  App, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Subscription,
  Window, div, prelude::FluentBuilder as _,
};
use woocraft::{
  ActiveTheme, Button, ButtonVariants as _, IconName, PopupMenuItem, Sizable, StyledExt, TitleBar,
  Tree, TreeEvent, TreeItem, TreeState, WindowBorder, h_flex, init, v_flex,
};

fn demo_tree(
  expanded: bool, loading_item_id: Option<&str>, extra_children: &[(String, String)],
) -> Vec<TreeItem> {
  let mut base_children: Vec<TreeItem> = vec![
    TreeItem::new("src/base/style.rs", "style.rs").icon(IconName::Code),
    TreeItem::new("src/base/theme.rs", "theme.rs")
      .icon(IconName::Code)
      .loading(loading_item_id == Some("src/base/theme.rs")),
    TreeItem::new("src/base/tree.rs", "tree.rs").icon(IconName::Code),
  ];
  for (id, label) in extra_children {
    base_children.push(TreeItem::new(id.clone(), label.clone()).icon(IconName::Code));
  }

  vec![
    TreeItem::new("src", "src")
      .icon(IconName::Folder)
      .expanded(expanded)
      .child(
        TreeItem::new("src/base", "base")
          .icon(IconName::Folder)
          .expanded(expanded)
          .loading(loading_item_id == Some("src/base"))
          .children(base_children),
      )
      .child(
        TreeItem::new("src/widgets", "widgets")
          .icon(IconName::Folder)
          .expanded(expanded)
          .children([
            TreeItem::new("src/widgets/button.rs", "button.rs").icon(IconName::Code),
            TreeItem::new("src/widgets/input.rs", "input.rs")
              .icon(IconName::Code)
              .loading(loading_item_id == Some("src/widgets/input.rs")),
            TreeItem::new("src/widgets/tree.rs", "tree.rs").icon(IconName::Code),
          ]),
      ),
    TreeItem::new("examples", "examples")
      .icon(IconName::Folder)
      .expanded(expanded)
      .children([
        TreeItem::new("examples/controls.rs", "controls.rs").icon(IconName::Code),
        TreeItem::new("examples/tree.rs", "tree.rs").icon(IconName::Code),
      ]),
    TreeItem::new("Cargo.toml", "Cargo.toml").icon(IconName::DocumentText),
    TreeItem::new("README.md", "README.md")
      .icon(IconName::DocumentText)
      .disabled(true),
  ]
}

struct TreeWindow {
  tree_state: Entity<TreeState>,
  last_event: String,
  multi_select: bool,
  drag_enabled: bool,
  loading_item_id: Option<String>,
  extra_children: Vec<(String, String)>,
  _subscriptions: Vec<Subscription>,
}

impl TreeWindow {
  fn view(_window: &mut Window, cx: &mut App) -> Entity<Self> {
    let tree_state = cx.new(|cx| {
      TreeState::new(cx)
        .items(demo_tree(true, None, &[]))
        .multi_selectable(false)
        .draggable(false)
    });

    cx.new(|cx| {
      let subscriptions =
        vec![
          cx.subscribe(&tree_state, |this: &mut Self, _, event: &TreeEvent, cx| {
            this.last_event = match event {
              TreeEvent::Select(ix) => format!("Select({ix})"),
              TreeEvent::DoubleClicked(ix) => format!("DoubleClicked({ix})"),
              TreeEvent::RightClicked(ix) => format!("RightClicked({ix})"),
              TreeEvent::ClearSelection => "ClearSelection".to_string(),
              TreeEvent::ToggleSelect(ix) => format!("ToggleSelect({ix})"),
              TreeEvent::RangeSelect(ix) => format!("RangeSelect({ix})"),
              TreeEvent::MoveItem(from, to) => format!("MoveItem({from} -> {to})"),
            };
            cx.notify();
          }),
        ];

      Self {
        tree_state,
        last_event: "Ready".to_string(),
        multi_select: false,
        drag_enabled: false,
        loading_item_id: None,
        extra_children: Vec::new(),
        _subscriptions: subscriptions,
      }
    })
  }
}

impl Render for TreeWindow {
  fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let selected_info = {
      let state = self.tree_state.read(cx);
      if self.multi_select {
        let indices = state.model().selected_indices();
        if indices.is_empty() {
          "none".to_string()
        } else {
          format!("{} items", indices.len())
        }
      } else if let Some(item) = state.selected_item() {
        format!("{}", item.label)
      } else {
        "none".to_string()
      }
    };

    let tree_state_for_menu = self.tree_state.clone();

    WindowBorder::new().child(
      v_flex()
        .size_full()
        .min_h_0()
        .child(
          TitleBar::new()
            .title("Woocraft Tree Example")
            .theme_button(true)
            .zoom_button(true),
        )
        .child(
          v_flex()
            .size_full()
            .min_h_0()
            .p_6()
            .gap_4()
            .child(div().text_xl().font_semibold().child("Tree Component"))
            .child(
              div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Click row or use keyboard (Up/Down/Left/Right/Enter) to navigate. Right-click for context menu. Loading toggles and Async Load exercise update_items() hot updates while preserving expand state, selection and open context menus."),
            )
            .child(
              h_flex()
                .flex_wrap()
                .gap_2()
                .child(
                  Button::new("tree-expand-all")
                    .label("Expand All")
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| {
                      let loading_item_id = this.loading_item_id.clone();
                      let extra_children = this.extra_children.clone();
                      this.tree_state.update(cx, |state, cx| {
                        state.set_items(
                          demo_tree(true, loading_item_id.as_deref(), &extra_children),
                          cx,
                        );
                      });
                    })),
                )
                .child(
                  Button::new("tree-collapse-all")
                    .label("Collapse All")
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| {
                      let loading_item_id = this.loading_item_id.clone();
                      let extra_children = this.extra_children.clone();
                      this.tree_state.update(cx, |state, cx| {
                        state.set_items(
                          demo_tree(false, loading_item_id.as_deref(), &extra_children),
                          cx,
                        );
                      });
                    })),
                )
                .child(
                  Button::new("tree-toggle-multi")
                    .label(if self.multi_select {
                      "Multi-Select: ON"
                    } else {
                      "Multi-Select: OFF"
                    })
                    .small()
                    .when(self.multi_select, |this| this.primary())
                    .on_click(cx.listener(|this, _, _, cx| {
                      this.multi_select = !this.multi_select;
                      let enabled = this.multi_select;
                      this.tree_state.update(cx, |state, cx| {
                        state.multi_selectable = enabled;
                        state.model_mut().set_multi_selectable(enabled);
                        state.clear_selection(cx);
                      });
                      cx.notify();
                    })),
                )
                .child(
                  Button::new("tree-toggle-drag")
                    .label(if self.drag_enabled {
                      "Drag: ON"
                    } else {
                      "Drag: OFF"
                    })
                    .small()
                    .when(self.drag_enabled, |this| this.primary())
                    .on_click(cx.listener(|this, _, _, cx| {
                      this.drag_enabled = !this.drag_enabled;
                      let enabled = this.drag_enabled;
                      this.tree_state.update(cx, |state, _| {
                        state.draggable = enabled;
                      });
                      cx.notify();
                    })),
                )
                .child(
                  Button::new("tree-toggle-base-loading")
                    .label("Toggle base loading")
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| {
                      this.loading_item_id =
                        if this.loading_item_id.as_deref() == Some("src/base") {
                          None
                        } else {
                          Some("src/base".to_string())
                        };
                      let loading_item_id = this.loading_item_id.clone();
                      let extra_children = this.extra_children.clone();
                      this.tree_state.update(cx, |state, cx| {
                        state.update_items(
                          demo_tree(true, loading_item_id.as_deref(), &extra_children),
                          cx,
                        );
                      });
                    })),
                )
                .child(
                  Button::new("tree-toggle-theme-loading")
                    .label("Toggle theme.rs loading")
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| {
                      this.loading_item_id =
                        if this.loading_item_id.as_deref() == Some("src/base/theme.rs") {
                          None
                        } else {
                          Some("src/base/theme.rs".to_string())
                        };
                      let loading_item_id = this.loading_item_id.clone();
                      let extra_children = this.extra_children.clone();
                      this.tree_state.update(cx, |state, cx| {
                        state.update_items(
                          demo_tree(true, loading_item_id.as_deref(), &extra_children),
                          cx,
                        );
                      });
                    })),
                )
                .child(
                  Button::new("tree-async-load")
                    .label("Async Load Files")
                    .small()
                    .primary()
                    .on_click(cx.listener(|this, _, window, cx| {
                      this.loading_item_id = Some("src/base".to_string());
                      let extra_children = this.extra_children.clone();
                      this.tree_state.update(cx, |state, cx| {
                        state.update_items(
                          demo_tree(true, Some("src/base"), &extra_children),
                          cx,
                        );
                      });

                      let entity = cx.entity().clone();
                      cx.spawn_in(window, async move |_, cx| {
                        cx.background_executor().timer(Duration::from_secs(2)).await;
                        _ = entity.update_in(cx, |this: &mut TreeWindow, _, cx| {
                          this.loading_item_id = None;
                          this.extra_children = vec![
                            ("src/base/color.rs".into(), "color.rs".into()),
                            ("src/base/layout.rs".into(), "layout.rs".into()),
                          ];
                          let extra_children = this.extra_children.clone();
                          this.tree_state.update(cx, |state, cx| {
                            state.update_items(demo_tree(true, None, &extra_children), cx);
                          });
                        });
                      })
                      .detach();
                    })),
                )
                .child(
                  Button::new("tree-reset")
                    .label("Reset")
                    .small()
                    .flat()
                    .on_click(cx.listener(|this, _, _, cx| {
                      this.loading_item_id = None;
                      this.extra_children.clear();
                      this.tree_state.update(cx, |state, cx| {
                        state.update_items(demo_tree(true, None, &[]), cx);
                      });
                    })),
                ),
            )
            .child(
              div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(format!(
                  "Selected: {} | Last Event: {}",
                  selected_info, self.last_event
                )),
            )
            .child(
              div()
                .flex_grow(1.)
                .min_h_0()
                .border_1()
                .border_color(cx.theme().border)
                .rounded(cx.theme().radius_container)
                .bg(cx.theme().card)
                .p_2()
                .child(
                  Tree::new(&self.tree_state).context_menu(move |ix, entry, menu, _window, _cx| {
                    let label = entry.item().label.clone();
                    let is_folder = entry.is_folder();
                    let item_id = entry.item().id.clone();
                    let tree_entity = tree_state_for_menu.clone();

                    menu
                      .item(PopupMenuItem::label(format!("{}", label)))
                      .separator()
                      .item(
                        PopupMenuItem::new(if is_folder {
                          "Toggle Expand"
                        } else {
                          "Open File"
                        })
                        .on_click(move |_, _, _cx| {
                          println!(
                            "tree example: action on {} ({})",
                            label,
                            if is_folder { "folder" } else { "file" }
                          );
                        }),
                      )
                      .item(
                        PopupMenuItem::new("Select This Item").on_click(
                          move |_, _, cx| {
                            tree_entity.update(cx, |state, cx| {
                              state.set_selected_index(Some(ix), cx);
                            });
                          },
                        ),
                      )
                      .item(PopupMenuItem::new("Print Info").on_click(
                        move |_, _, _| {
                          println!("tree example: item id={}", item_id);
                        },
                      ))
                  }),
                ),
            ),
        ),
    )
  }
}

fn main() {
  gpui_platform::application()
    .with_assets(woocraft::Assets)
    .run(|cx: &mut App| {
      init(cx).expect("failed to initialize woocraft");
      cx.activate(true);

      cx.spawn(async move |cx| {
        let window = cx
          .open_window(TitleBar::window_options(), TreeWindow::view)
          .await
          .expect("open tree demo window failed");

        window
          .update(cx, |_, window, _| {
            window.activate_window();
            window.set_window_title("Woocraft Tree Example");
          })
          .expect("update tree demo window failed");
      })
      .detach();
    });
}
