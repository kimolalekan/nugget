//! Nugget's rich-text editor, built on GPUI.
//!
//! The app talks to one entity, [`ChapterEditor`]: give it a
//! [`nugget_doc::ChapterDoc`], render it, and listen for [`EditorEvent`]s.
//!
//! ```ignore
//! nugget_editor::init(cx);
//! let editor = cx.new(|cx| ChapterEditor::new(doc, cx));
//! ```

// GPUI's derive macros expand to `gpui::...` paths; alias the Kit so they
// resolve without depending on GPUI directly.
extern crate gpui_kit as gpui;

pub mod actions;
mod editor;
mod element;
pub mod input_rules;
mod style;
mod toolbar;

pub use editor::{ChapterEditor, EditorEvent, PageNumbers, ReferenceKind};
pub use element::{Decoration, DecorationKind, DocumentElement};
pub use input_rules::InputRules;
pub use style::{BlockMetrics, EditorStyle, EditorTheme};
pub use toolbar::{EditorToolbar, EditorToolbarEvent, InsertKind, ScriptElement};

/// Registers the editor's key bindings. Call once after `gpui_kit::init`.
pub fn init(cx: &mut gpui::App) {
    actions::bind_keys(cx);
}
