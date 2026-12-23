#![allow(clippy::module_inception)]

mod backend;
mod buffer_backend;
mod change;
mod decoration;
pub mod diff;
mod editor;
pub mod highlighter;
mod indent;
pub mod lsp;
mod mask_pattern;
mod movement;
pub(crate) mod popovers;
mod rope_ext;
mod search;
mod selection;
mod state;
mod text_wrapper;
mod viewport;
mod viewport_element;

pub use backend::*;
pub use buffer_backend::RopeBufferBackend;
pub use decoration::*;
pub use diff::*;
pub use editor::Editor as CodeEditor;
mod marker;
pub use highlighter::*;
pub use indent::TabSize;
pub use lsp::*;
pub use lsp_types::Position;
pub use marker::*;
pub use mask_pattern::MaskPattern;
pub use rope_ext::*;
pub use ropey::Rope;
pub(crate) use state::{CONTEXT as TEXT_CONTEXT, *};
pub use state::{InputEvent, InputEvent as EditorEvent, InputState, InputState as EditorState};

pub(crate) fn init(cx: &mut gpui::App) {
  state::init(cx);
}
