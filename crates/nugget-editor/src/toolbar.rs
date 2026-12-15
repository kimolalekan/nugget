//! A reusable toolbar for [`ChapterEditor`].
//!
//! The app builds one with [`EditorToolbar::new`] and renders it above the
//! editor. Every control is an icon and dispatches to the editor's public
//! commands, so the toolbar and keyboard shortcuts stay in sync.
//!
//! ```ignore
//! let toolbar = cx.new(|cx| EditorToolbar::new(editor.clone(), window, cx));
//! // Put `toolbar` above the editor in your layout.
//! ```

use gpui::assets::IconName;
use gpui::component::Icon;
use gpui::component::input::{Input, InputEvent, InputState};
use gpui::component::tooltip::Tooltip;
use gpui::{
    AnyElement, AppContext, Context, Focusable, FontWeight, InteractiveElement, IntoElement,
    ParentElement, PathPromptOptions, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, deferred, div, px,
};
use nugget_doc::{BlockKind, EXPRESSION_TAGS, MarkKey, TagGroup};

use crate::editor::{ChapterEditor, EditorEvent};
use crate::style::EditorTheme;
use crate::{Decoration, DecorationKind};

/// A workspace entry the app can insert into the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertKind {
    Research,
    Idea,
    Codex,
}

/// One element offered by a script template's picker and Element menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptElement {
    pub kind: BlockKind,
    pub label: &'static str,
    /// The shortcut as written in the menu, such as "⌘4".
    pub shortcut: &'static str,
}

/// Actions the toolbar asks its owner to perform because only the app knows
/// the workspace's research, ideas and codex.
#[derive(Debug, Clone, Copy)]
pub enum EditorToolbarEvent {
    Insert { kind: InsertKind, at: Point<Pixels> },
}

impl gpui::EventEmitter<EditorToolbarEvent> for EditorToolbar {}

pub struct EditorToolbar {
    editor: gpui::Entity<ChapterEditor>,
    link_open: bool,
    link_input: gpui::Entity<InputState>,
    /// Text to insert when nothing is selected.
    link_text_input: gpui::Entity<InputState>,
    /// Whether the link popover was opened over a selection.
    link_has_selection: bool,
    link_error: Option<SharedString>,
    list_open: bool,
    image_open: bool,
    image_path: Option<String>,
    image_name: Option<SharedString>,
    image_caption_input: gpui::Entity<InputState>,
    image_error: Option<SharedString>,
    tags_open: bool,
    /// Non-fiction hides Reactions behind a "More" row; once opened it stays
    /// open for this popover.
    tags_more: bool,
    reactions_under_more: bool,
    insert_kinds: Vec<InsertKind>,
    /// The script template's elements, in menu order. Empty for books.
    script_elements: Vec<ScriptElement>,
    element_open: bool,
    /// The find bar above the editor, and its matches in the body text.
    search_open: bool,
    search_input: gpui::Entity<InputState>,
    search_hits: Vec<std::ops::Range<usize>>,
    search_index: usize,
}

impl EditorToolbar {
    pub fn new(
        editor: gpui::Entity<ChapterEditor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let link_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://example.com"));
        let link_text_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Text to show (optional)"));
        let image_caption_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Caption (optional)"));
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search this chapter"));
        cx.subscribe(&editor, |this: &mut Self, _, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::Changed | EditorEvent::SelectionChanged) {
                if this.link_open
                    || this.list_open
                    || this.image_open
                    || this.tags_open
                    || this.element_open
                {
                    this.link_open = false;
                    this.list_open = false;
                    this.image_open = false;
                    this.tags_open = false;
                    this.element_open = false;
                }
                // Selection changes must refresh the active block and mark
                // states even when the document did not change.
                cx.notify();
                // A new document (or an outside edit) invalidates the hits.
                if matches!(event, EditorEvent::Changed) && this.search_open {
                    this.search_open = false;
                    this.search_hits.clear();
                    this.search_index = 0;
                }
            }
        })
        .detach();
        // Enter in the link field applies the link; in the caption field it
        // inserts the image. Saves reaching for the button.
        cx.subscribe_in(
            &link_input,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. })
                    && this.link_open
                    && this.apply_link(window, cx)
                {
                    let editor = this.editor.clone();
                    editor.update(cx, |editor, cx| editor.focus(window, cx));
                }
            },
        )
        .detach();
        cx.subscribe_in(
            &link_text_input,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. })
                    && this.link_open
                    && this.apply_link(window, cx)
                {
                    let editor = this.editor.clone();
                    editor.update(cx, |editor, cx| editor.focus(window, cx));
                }
            },
        )
        .detach();
        cx.subscribe_in(
            &image_caption_input,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) && this.image_open {
                    this.insert_image(window, cx);
                }
            },
        )
        .detach();
        cx.subscribe_in(
            &search_input,
            window,
            |this: &mut Self, _, event: &InputEvent, _window, cx| match event {
                InputEvent::Change => this.refresh_search(cx),
                InputEvent::PressEnter { shift, .. } => this.step_search(*shift, cx),
                _ => {}
            },
        )
        .detach();
        Self {
            editor,
            link_open: false,
            link_input,
            link_text_input,
            link_has_selection: false,
            link_error: None,
            list_open: false,
            image_open: false,
            image_path: None,
            image_name: None,
            image_caption_input,
            image_error: None,
            tags_open: false,
            tags_more: false,
            reactions_under_more: false,
            insert_kinds: Vec::new(),
            script_elements: Vec::new(),
            element_open: false,
            search_open: false,
            search_input,
            search_hits: Vec::new(),
            search_index: 0,
        }
    }

    /// Chooses which workspace-insert buttons appear at the end of the bar.
    /// The app sets these from the project template.
    pub fn set_insert_kinds(&mut self, kinds: Vec<InsertKind>, cx: &mut Context<Self>) {
        if self.insert_kinds != kinds {
            self.insert_kinds = kinds;
            cx.notify();
        }
    }

    /// Shows the element picker for a script template. An empty list returns
    /// the toolbar to its book layout.
    pub fn set_script_elements(&mut self, elements: Vec<ScriptElement>, cx: &mut Context<Self>) {
        if self.script_elements != elements {
            self.script_elements = elements;
            self.element_open = false;
            cx.notify();
        }
    }

    fn request_insert(&mut self, kind: InsertKind, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.close_search_if_open(cx);
        self.link_open = false;
        self.list_open = false;
        self.image_open = false;
        self.tags_open = false;
        self.element_open = false;
        cx.emit(EditorToolbarEvent::Insert { kind, at });
        cx.notify();
    }

    /// Sets whether Reactions sit behind "More" (non-fiction) or show with
    /// the other groups (fiction and poetry).
    pub fn set_tag_groups(&mut self, reactions_under_more: bool, cx: &mut Context<Self>) {
        if self.reactions_under_more != reactions_under_more {
            self.reactions_under_more = reactions_under_more;
            cx.notify();
        }
    }

    fn toggle_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_search_if_open(cx);
        self.link_open = false;
        self.list_open = false;
        self.tags_open = false;
        self.element_open = false;
        if self.image_open {
            self.image_open = false;
            self.image_error = None;
            cx.notify();
            return;
        }
        self.image_path = None;
        self.image_name = None;
        self.image_caption_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.image_error = None;
        self.image_open = true;
        let handle = self.image_caption_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    fn choose_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose an image (PNG, JPG or SVG)".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let _ = cx.update(|window, cx| {
                let _ = this.update(cx, |toolbar, cx| {
                    if let Some(path) = picked
                        && toolbar.image_open
                    {
                        let name = path
                            .file_name()
                            .map(|name| name.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.to_string_lossy().to_string());
                        toolbar.image_path = Some(path.to_string_lossy().to_string());
                        toolbar.image_name = Some(name.into());
                        toolbar.image_error = None;
                        let handle = toolbar.image_caption_input.read(cx).focus_handle(cx);
                        window.focus(&handle, cx);
                        cx.notify();
                    }
                });
            });
        })
        .detach();
    }

    fn insert_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.image_path.clone() else {
            self.image_error = Some("Choose an image first".into());
            cx.notify();
            return;
        };
        let caption = self.image_caption_input.read(cx).text().to_string();
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| {
            editor.insert_diagram(&path, &caption, window, cx)
        });
        self.image_open = false;
        self.image_path = None;
        self.image_name = None;
        self.image_error = None;
        editor.update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    fn apply_link(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let raw = self.link_input.read(cx).text().to_string();
        let url = match normalize_link(&raw) {
            Ok(url) => url,
            Err(message) => {
                self.link_error = Some(message.into());
                cx.notify();
                return false;
            }
        };
        let editor = self.editor.clone();
        if editor.read(cx).selected_range().is_empty() {
            // Nothing selected: insert the link text at the caret. Without
            // text, show the address itself, minus the scheme.
            let typed = self
                .link_text_input
                .read(cx)
                .text()
                .to_string()
                .trim()
                .to_string();
            let text = if typed.is_empty() {
                display_url(&url)
            } else {
                typed
            };
            editor.update(cx, |editor, cx| {
                editor.insert_link(&text, Some(&url), window, cx)
            });
        } else {
            editor.update(cx, |editor, cx| editor.set_link_url(&url, cx));
        }
        self.link_open = false;
        self.link_error = None;
        cx.notify();
        true
    }

    fn remove_link(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| editor.remove_link(cx));
        self.link_open = false;
        self.link_error = None;
        cx.notify();
    }

    fn toggle_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_search_if_open(cx);
        self.list_open = false;
        self.image_open = false;
        self.tags_open = false;
        self.element_open = false;
        if self.link_open {
            self.link_open = false;
            self.link_error = None;
            let editor = self.editor.clone();
            editor.update(cx, |editor, cx| editor.focus(window, cx));
            cx.notify();
            return;
        }
        let (url, selected) = {
            let editor = self.editor.read(cx);
            (editor.selection_link(), editor.selected_text())
        };
        let prefill = url.unwrap_or_else(|| {
            let text = selected.trim().to_string();
            if text.starts_with("http://")
                || text.starts_with("https://")
                || text.starts_with("mailto:")
            {
                text
            } else {
                String::new()
            }
        });
        self.link_input
            .update(cx, |input, cx| input.set_value(prefill, window, cx));
        self.link_text_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.link_has_selection = !self.editor.read(cx).selected_range().is_empty();
        self.link_error = None;
        self.link_open = true;
        let handle = self.link_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    fn close_popovers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.link_open = false;
        self.list_open = false;
        self.image_open = false;
        self.tags_open = false;
        self.element_open = false;
        self.tags_more = false;
        self.link_error = None;
        self.image_error = None;
        self.close_search_if_open(cx);
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    fn toggle_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_search_if_open(cx);
        self.link_open = false;
        self.image_open = false;
        self.tags_open = false;
        self.element_open = false;
        self.list_open = !self.list_open;
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    fn toggle_elements(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_search_if_open(cx);
        self.link_open = false;
        self.list_open = false;
        self.image_open = false;
        self.tags_open = false;
        self.element_open = !self.element_open;
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    fn toggle_tags(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_search_if_open(cx);
        self.link_open = false;
        self.list_open = false;
        self.image_open = false;
        self.element_open = false;
        self.tags_open = !self.tags_open;
        self.tags_more = false;
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    pub fn search_is_open(&self) -> bool {
        self.search_open
    }

    /// Opens the find bar, or focuses it when it is already open.
    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_open {
            let handle = self.search_input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
            cx.notify();
        } else {
            self.toggle_search(window, cx);
        }
    }

    fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search_open {
            self.close_search(window, cx);
            return;
        }
        self.link_open = false;
        self.list_open = false;
        self.image_open = false;
        self.tags_open = false;
        self.element_open = false;
        self.search_open = true;
        self.search_hits.clear();
        self.search_index = 0;
        self.refresh_search(cx);
        let handle = self.search_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_search_if_open(cx);
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    fn close_search_if_open(&mut self, cx: &mut Context<Self>) {
        if !self.search_open {
            return;
        }
        self.search_open = false;
        self.search_hits.clear();
        self.search_index = 0;
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| editor.set_highlights(Vec::new(), cx));
    }

    /// Re-runs the query over the open chapter and highlights every hit.
    fn refresh_search(&mut self, cx: &mut Context<Self>) {
        if !self.search_open {
            return;
        }
        let query = self.search_input.read(cx).text().to_string();
        self.search_hits = if query.trim().is_empty() {
            Vec::new()
        } else {
            self.editor.read(cx).find_matches(&query)
        };
        self.search_index = 0;
        if self.search_hits.is_empty() {
            let editor = self.editor.clone();
            editor.update(cx, |editor, cx| editor.set_highlights(Vec::new(), cx));
        } else {
            self.show_match(cx);
        }
        cx.notify();
    }

    /// Moves to the next (or previous) hit, wrapping at the ends.
    fn step_search(&mut self, back: bool, cx: &mut Context<Self>) {
        if self.search_hits.is_empty() {
            return;
        }
        let len = self.search_hits.len();
        self.search_index = if back {
            (self.search_index + len - 1) % len
        } else {
            (self.search_index + 1) % len
        };
        self.show_match(cx);
        cx.notify();
    }

    fn show_match(&mut self, cx: &mut Context<Self>) {
        let Some(range) = self.search_hits.get(self.search_index).cloned() else {
            return;
        };
        let theme = self.editor.read(cx).style().theme.clone();
        let current = theme.accent.opacity(0.45);
        let other = theme.accent.opacity(0.18);
        let decorations: Vec<Decoration> = self
            .search_hits
            .iter()
            .enumerate()
            .map(|(index, hit)| Decoration {
                range: hit.clone(),
                kind: DecorationKind::Highlight(if index == self.search_index {
                    current
                } else {
                    other
                }),
            })
            .collect();
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| {
            editor.set_highlights(decorations, cx);
            editor.set_selection(range, cx);
        });
    }

    fn insert_tag(&mut self, name: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| {
            editor.insert_expression_tag(name, window, cx)
        });
        self.tags_open = false;
        self.tags_more = false;
        editor.update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }
}

impl Render for EditorToolbar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, kind, current_kind, bold, italic, underline, strike, link) = {
            let editor = self.editor.read(cx);
            (
                editor.style().theme.clone(),
                editor.active_block_kind(),
                editor.current_block_kind(),
                editor.has_mark(MarkKey::Bold),
                editor.has_mark(MarkKey::Italic),
                editor.has_mark(MarkKey::Underline),
                editor.has_mark(MarkKey::Strike),
                editor.has_mark(MarkKey::Link),
            )
        };
        let list_active = matches!(kind, Some(BlockKind::Bullet | BlockKind::Ordered));
        let linked = self.editor.read(cx).selection_link().is_some();
        let script = !self.script_elements.is_empty();

        let mut bar = div()
            .id("editor-toolbar")
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(1.))
            .px(px(8.))
            .py(px(5.))
            .bg(theme.background)
            .border_b_1()
            .border_color(theme.quote_bar);

        // Undo/redo apply to the whole document, so they lead the bar.
        bar = bar
            .child(tool_button(
                "tb-undo",
                IconName::Undo2,
                false,
                &theme,
                &self.editor,
                cx,
                |editor, window, cx| editor.undo(window, cx),
            ))
            .child(tool_button(
                "tb-redo",
                IconName::Redo2,
                false,
                &theme,
                &self.editor,
                cx,
                |editor, window, cx| editor.redo(window, cx),
            ))
            .child(separator(&theme));

        // Scripts get an element picker and the marks they use; books keep
        // their paragraph, list and layout controls.
        if script {
            // The picker follows the caret, including empty lines, whose kind
            // is already the element the line will become. Fall back to the
            // template's first element rather than showing "Element".
            let picker_kind = self
                .script_elements
                .iter()
                .find(|element| element.kind == current_kind)
                .or_else(|| self.script_elements.first())
                .map(|element| element.kind);
            let element_label = picker_kind
                .and_then(|kind| {
                    self.script_elements
                        .iter()
                        .find(|element| element.kind == kind)
                })
                .map_or("Element", |element| element.label);
            bar = bar
                .child(element_picker(element_label, self.element_open, &theme, cx))
                .child(separator(&theme))
                .child(script_tool_button(
                    "tb-script-bold",
                    IconName::Bold,
                    bold,
                    "Bold (⌘B)",
                    &theme,
                    &self.editor,
                    cx,
                    |editor, window, cx| editor.toggle_mark(MarkKey::Bold, window, cx),
                ))
                .child(script_tool_button(
                    "tb-script-italic",
                    IconName::Italic,
                    italic,
                    "Italic (⌘I)",
                    &theme,
                    &self.editor,
                    cx,
                    |editor, window, cx| editor.toggle_mark(MarkKey::Italic, window, cx),
                ))
                .child(script_tool_button(
                    "tb-script-underline",
                    IconName::Underline,
                    underline,
                    "Underline (⌘U)",
                    &theme,
                    &self.editor,
                    cx,
                    |editor, window, cx| editor.toggle_mark(MarkKey::Underline, window, cx),
                ))
                .child(toolbar_button(
                    "tb-tags",
                    IconName::AudioLines,
                    self.tags_open,
                    &theme,
                    cx,
                    |toolbar, window, cx| toolbar.toggle_tags(window, cx),
                ))
                .child(toolbar_button(
                    "tb-find",
                    IconName::Search,
                    self.search_open,
                    &theme,
                    cx,
                    |toolbar, window, cx| toolbar.toggle_search(window, cx),
                ));
        } else {
            bar = bar
                .child(tool_button(
                    "tb-h1",
                    IconName::Heading1,
                    kind == Some(BlockKind::Heading1),
                    &theme,
                    &self.editor,
                    cx,
                    |editor, window, cx| editor.set_block_kind(BlockKind::Heading1, window, cx),
                ))
                .child(tool_button(
                    "tb-h2",
                    IconName::Heading2,
                    kind == Some(BlockKind::Heading2),
                    &theme,
                    &self.editor,
                    cx,
                    |editor, window, cx| editor.set_block_kind(BlockKind::Heading2, window, cx),
                ))
                .child(tool_button(
                    "tb-p",
                    IconName::Pilcrow,
                    kind == Some(BlockKind::Paragraph),
                    &theme,
                    &self.editor,
                    cx,
                    |editor, window, cx| editor.set_block_kind(BlockKind::Paragraph, window, cx),
                ))
                .child(separator(&theme))
                .child(tool_button(
                    "tb-bold",
                    IconName::Bold,
                    bold,
                    &theme,
                    &self.editor,
                    cx,
                    |editor, window, cx| editor.toggle_mark(MarkKey::Bold, window, cx),
                ))
                .child(tool_button(
                    "tb-italic",
                    IconName::Italic,
                    italic,
                    &theme,
                    &self.editor,
                    cx,
                    |editor, window, cx| editor.toggle_mark(MarkKey::Italic, window, cx),
                ))
                .child(tool_button(
                    "tb-strike",
                    IconName::Strikethrough,
                    strike,
                    &theme,
                    &self.editor,
                    cx,
                    |editor, window, cx| editor.toggle_mark(MarkKey::Strike, window, cx),
                ))
                .child(toolbar_button(
                    "tb-link",
                    IconName::Link,
                    link,
                    &theme,
                    cx,
                    |toolbar, window, cx| toolbar.toggle_link(window, cx),
                ))
                .child(tool_button(
                    "tb-quote",
                    IconName::Quote,
                    kind == Some(BlockKind::Quote),
                    &theme,
                    &self.editor,
                    cx,
                    |editor, window, cx| editor.set_block_kind(BlockKind::Quote, window, cx),
                ))
                .child(separator(&theme))
                .child(toolbar_button(
                    "tb-list",
                    IconName::List,
                    list_active,
                    &theme,
                    cx,
                    |toolbar, window, cx| toolbar.toggle_list(window, cx),
                ))
                .child(tool_button(
                    "tb-table",
                    IconName::Table2,
                    kind == Some(BlockKind::Table),
                    &theme,
                    &self.editor,
                    cx,
                    |editor, window, cx| editor.insert_table(window, cx),
                ))
                .child(tool_button(
                    "tb-break",
                    IconName::CornerDownLeft,
                    false,
                    &theme,
                    &self.editor,
                    cx,
                    |editor, window, cx| editor.insert_soft_break(window, cx),
                ))
                .child(tool_button(
                    "tb-rule",
                    IconName::SeparatorHorizontal,
                    kind == Some(BlockKind::Rule),
                    &theme,
                    &self.editor,
                    cx,
                    |editor, window, cx| editor.insert_horizontal_rule(window, cx),
                ))
                .child(toolbar_button(
                    "tb-diagram",
                    IconName::Image,
                    self.image_open || kind == Some(BlockKind::Diagram),
                    &theme,
                    cx,
                    |toolbar, window, cx| toolbar.toggle_image(window, cx),
                ))
                .child(toolbar_button(
                    "tb-tags",
                    IconName::AudioLines,
                    self.tags_open,
                    &theme,
                    cx,
                    |toolbar, window, cx| toolbar.toggle_tags(window, cx),
                ))
                .child(toolbar_button(
                    "tb-find",
                    IconName::Search,
                    self.search_open,
                    &theme,
                    cx,
                    |toolbar, window, cx| toolbar.toggle_search(window, cx),
                ));
        }

        if !self.insert_kinds.is_empty() {
            bar = bar.child(separator(&theme));
            for (index, kind) in self.insert_kinds.iter().copied().enumerate() {
                let (icon_name, label) = match kind {
                    InsertKind::Research => (IconName::BookOpenText, "Cite"),
                    InsertKind::Idea => (IconName::Lightbulb, "Idea"),
                    InsertKind::Codex => (IconName::BookMarked, "Codex"),
                };
                bar = bar.child(insert_button(
                    ("tb-insert", index),
                    icon_name,
                    label,
                    &theme,
                    cx,
                    move |toolbar, at, _, cx| toolbar.request_insert(kind, at, cx),
                ));
            }
        }

        let mut root = div()
            .relative()
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && this.search_open {
                    this.close_search(window, cx);
                    cx.stop_propagation();
                } else if event.keystroke.key == "escape"
                    && (this.link_open
                        || this.list_open
                        || this.image_open
                        || this.tags_open
                        || this.element_open)
                {
                    this.close_popovers(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(bar);
        if self.link_open {
            root = root.child(deferred(self.link_popover(&theme, linked, cx)).with_priority(1));
        }
        if self.element_open {
            let picker_kind = self
                .script_elements
                .iter()
                .find(|element| element.kind == current_kind)
                .or_else(|| self.script_elements.first())
                .map(|element| element.kind);
            root = root
                .child(deferred(self.element_popover(&theme, picker_kind, cx)).with_priority(1));
        }
        if self.list_open {
            root = root.child(deferred(self.list_popover(&theme, kind, cx)).with_priority(1));
        }
        if self.image_open {
            root = root.child(deferred(self.image_popover(&theme, cx)).with_priority(1));
        }
        if self.tags_open {
            root = root.child(deferred(self.tags_popover(&theme, cx)).with_priority(1));
        }
        if self.search_open {
            root = root.child(deferred(self.search_popover(&theme, cx)).with_priority(1));
        }
        root
    }
}

impl EditorToolbar {
    fn link_popover(
        &self,
        theme: &EditorTheme,
        linked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut panel = div()
            .id("link-popover")
            // Block the editor underneath: without this a click here also
            // reaches the editor's mouse-down, which moves the caret and
            // closes this popover before the click lands.
            .occlude()
            .absolute()
            .top(px(34.))
            .left(px(0.))
            .w(px(340.))
            .p(px(10.))
            .rounded(px(9.))
            .border_1()
            .border_color(theme.quote_bar)
            .bg(theme.background)
            .flex()
            .flex_col()
            .gap(px(8.))
            .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted)
                    .child(if linked { "Edit link" } else { "Add link" }),
            )
            .child(
                div()
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(if self.link_error.is_some() {
                        theme.misspelling
                    } else {
                        theme.quote_bar
                    })
                    .bg(theme.code_background)
                    .child(
                        Input::new(&self.link_input)
                            .appearance(false)
                            .bordered(false)
                            .w_full()
                            .text_size(px(12.5)),
                    ),
            );
        if !self.link_has_selection {
            panel = panel.child(
                div()
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(theme.quote_bar)
                    .bg(theme.code_background)
                    .child(
                        Input::new(&self.link_text_input)
                            .appearance(false)
                            .bordered(false)
                            .w_full()
                            .text_size(px(12.5)),
                    ),
            );
        }

        if let Some(error) = &self.link_error {
            panel = panel.child(
                div()
                    .text_size(px(11.))
                    .text_color(theme.misspelling)
                    .child(error.clone()),
            );
        }

        let mut actions = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .justify_end()
            .child(popover_button(
                "link-cancel",
                "Cancel",
                false,
                theme,
                cx,
                |toolbar, window, cx| toolbar.close_popovers(window, cx),
            ))
            .child(popover_button(
                "link-apply",
                if linked { "Update" } else { "Add link" },
                true,
                theme,
                cx,
                |toolbar, window, cx| {
                    if toolbar.apply_link(window, cx) {
                        let editor = toolbar.editor.clone();
                        editor.update(cx, |editor, cx| editor.focus(window, cx));
                    }
                },
            ));
        if linked {
            actions = actions.child(popover_button(
                "link-remove",
                "Remove",
                false,
                theme,
                cx,
                |toolbar, window, cx| {
                    toolbar.remove_link(cx);
                    let editor = toolbar.editor.clone();
                    editor.update(cx, |editor, cx| editor.focus(window, cx));
                },
            ));
        }

        panel.child(actions).into_any_element()
    }

    fn element_popover(
        &self,
        theme: &EditorTheme,
        kind: Option<BlockKind>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut panel = div()
            .id("element-popover")
            // Block the editor underneath: without this a click here also
            // reaches the editor's mouse-down, which moves the caret and
            // closes this popover before the click lands.
            .occlude()
            .absolute()
            .top(px(34.))
            .left(px(0.))
            .w(px(245.))
            .p(px(5.))
            .rounded(px(9.))
            .border_1()
            .border_color(theme.quote_bar)
            .bg(theme.background)
            .flex()
            .flex_col()
            .gap(px(1.))
            .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()));
        for (index, element) in self.script_elements.iter().enumerate() {
            let element_kind = element.kind;
            let is_active = kind == Some(element_kind);
            let mut row = div()
                .id(("element-option", index))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(6.))
                .text_size(px(12.5))
                .cursor_pointer()
                .text_color(theme.text)
                .hover(|this| this.bg(theme.code_background))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let editor = this.editor.clone();
                    editor.update(cx, |editor, cx| {
                        editor.set_block_kind(element_kind, window, cx)
                    });
                    this.element_open = false;
                    editor.update(cx, |editor, cx| editor.focus(window, cx));
                    cx.notify();
                }))
                .child(div().flex_1().child(element.label))
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(theme.muted)
                        .child(element.shortcut),
                );
            if is_active {
                row = row.bg(theme.selection);
            }
            panel = panel.child(row);
        }
        panel
            .child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(theme.quote_bar))
            .child(
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(px(10.5))
                    .text_color(theme.muted)
                    .child("Tab: next element · Enter: new line"),
            )
            .into_any_element()
    }

    fn list_popover(
        &self,
        theme: &EditorTheme,
        kind: Option<BlockKind>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id("list-popover")
            // Block the editor underneath: without this a click here also
            // reaches the editor's mouse-down, which moves the caret and
            // closes this popover before the click lands.
            .occlude()
            .absolute()
            .top(px(34.))
            .left(px(0.))
            .w(px(230.))
            .p(px(5.))
            .rounded(px(9.))
            .border_1()
            .border_color(theme.quote_bar)
            .bg(theme.background)
            .flex()
            .flex_col()
            .gap(px(1.))
            .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(list_option(
                "list-bullet",
                IconName::List,
                "Bullet list",
                kind == Some(BlockKind::Bullet),
                theme,
                &self.editor,
                cx,
                |editor, window, cx| editor.set_block_kind(BlockKind::Bullet, window, cx),
            ))
            .child(list_option(
                "list-number",
                IconName::ListOrdered,
                "Numbered list",
                kind == Some(BlockKind::Ordered),
                theme,
                &self.editor,
                cx,
                |editor, window, cx| editor.set_block_kind(BlockKind::Ordered, window, cx),
            ))
            .child(div().h(px(1.)).mx(px(6.)).my(px(3.)).bg(theme.quote_bar))
            .child(list_option(
                "list-indent",
                IconName::ListIndentIncrease,
                "Increase indent",
                false,
                theme,
                &self.editor,
                cx,
                |editor, window, cx| editor.indent_selection(window, cx),
            ))
            .child(list_option(
                "list-outdent",
                IconName::ListIndentDecrease,
                "Decrease indent",
                false,
                theme,
                &self.editor,
                cx,
                |editor, window, cx| editor.outdent_selection(window, cx),
            ))
            .into_any_element()
    }

    fn image_popover(&self, theme: &EditorTheme, cx: &mut Context<Self>) -> AnyElement {
        let mut panel = div()
            .id("image-popover")
            // Block the editor underneath: without this a click here also
            // reaches the editor's mouse-down, which moves the caret and
            // closes this popover before the click lands.
            .occlude()
            .absolute()
            .top(px(34.))
            .right(px(0.))
            .w(px(380.))
            .p(px(10.))
            .rounded(px(9.))
            .border_1()
            .border_color(theme.quote_bar)
            .bg(theme.background)
            .flex()
            .flex_col()
            .gap(px(8.))
            .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted)
                    .child("Insert image"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(popover_button(
                        "image-choose",
                        "Choose image…",
                        false,
                        theme,
                        cx,
                        |toolbar, window, cx| toolbar.choose_image(window, cx),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(10.5))
                            .text_color(if self.image_name.is_some() {
                                theme.text
                            } else {
                                theme.muted
                            })
                            .truncate()
                            .child(
                                self.image_name
                                    .clone()
                                    .unwrap_or_else(|| "PNG, JPG or SVG".into()),
                            ),
                    ),
            )
            .child(popover_input(&self.image_caption_input, theme));

        if let Some(error) = &self.image_error {
            panel = panel.child(
                div()
                    .text_size(px(11.))
                    .text_color(theme.misspelling)
                    .child(error.clone()),
            );
        }

        panel = panel.child(
            div()
                .flex()
                .justify_end()
                .gap(px(6.))
                .child(popover_button(
                    "image-cancel",
                    "Cancel",
                    false,
                    theme,
                    cx,
                    |toolbar, window, cx| toolbar.close_popovers(window, cx),
                ))
                .child(popover_button(
                    "image-insert",
                    "Insert",
                    true,
                    theme,
                    cx,
                    |toolbar, window, cx| toolbar.insert_image(window, cx),
                )),
        );
        panel.into_any_element()
    }

    fn tags_popover(&self, theme: &EditorTheme, cx: &mut Context<Self>) -> AnyElement {
        let mut panel = div()
            .id("tags-popover")
            .occlude()
            .absolute()
            .top(px(34.))
            .right(px(0.))
            .w(px(310.))
            .p(px(10.))
            .rounded(px(9.))
            .border_1()
            .border_color(theme.quote_bar)
            .bg(theme.background)
            .flex()
            .flex_col()
            .gap(px(8.))
            .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted)
                    .child("Expression tags"),
            );
        let groups = if self.reactions_under_more && !self.tags_more {
            vec![TagGroup::Pauses, TagGroup::Delivery]
        } else {
            TagGroup::ALL.to_vec()
        };
        let mut pick = 0usize;
        for group in groups {
            panel = panel.child(
                div()
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted)
                    .child(group.label()),
            );
            let mut chips = Vec::new();
            for tag in EXPRESSION_TAGS.iter().filter(|tag| tag.group == group) {
                let name = tag.name;
                chips.push(
                    div()
                        .id(("tag-pick", pick))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(999.))
                        .border_1()
                        .border_color(theme.quote_bar)
                        .bg(theme.code_background)
                        .text_size(px(11.5))
                        .text_color(theme.text)
                        .cursor_pointer()
                        .hover(|this| this.bg(theme.selection))
                        .on_click(cx.listener(move |toolbar, _, window, cx| {
                            toolbar.insert_tag(name, window, cx)
                        }))
                        .child(format!("[{}]", tag.name))
                        .into_any_element(),
                );
                pick += 1;
            }
            panel = panel.child(div().flex().flex_wrap().gap(px(4.)).children(chips));
        }
        if self.reactions_under_more && !self.tags_more {
            panel = panel.child(
                div()
                    .id("tags-more")
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .text_size(px(11.5))
                    .text_color(theme.muted)
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.code_background))
                    .on_click(cx.listener(|toolbar, _, _, cx| {
                        toolbar.tags_more = true;
                        cx.notify();
                    }))
                    .child("More · Reactions")
                    .child(Icon::new(IconName::ChevronDown).w(px(12.)).h(px(12.))),
            );
        }
        panel.into_any_element()
    }

    fn search_popover(&self, theme: &EditorTheme, cx: &mut Context<Self>) -> AnyElement {
        let query = self.search_input.read(cx).text().to_string();
        let total = self.search_hits.len();
        let status = if query.trim().is_empty() {
            String::new()
        } else if total == 0 {
            "No matches".to_string()
        } else {
            format!("{} of {}", self.search_index + 1, total)
        };
        div()
            .id("search-popover")
            .occlude()
            .absolute()
            .top(px(34.))
            .right(px(0.))
            .w(px(280.))
            .p(px(8.))
            .rounded(px(9.))
            .border_1()
            .border_color(theme.quote_bar)
            .bg(theme.background)
            .flex()
            .flex_col()
            .gap(px(6.))
            .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(popover_input(&self.search_input, theme))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex_1()
                            .px(px(2.))
                            .text_size(px(11.))
                            .text_color(theme.muted)
                            .child(status),
                    )
                    .child(toolbar_button(
                        "search-prev",
                        IconName::ChevronUp,
                        false,
                        theme,
                        cx,
                        |toolbar, _window, cx| toolbar.step_search(true, cx),
                    ))
                    .child(toolbar_button(
                        "search-next",
                        IconName::ChevronDown,
                        false,
                        theme,
                        cx,
                        |toolbar, _window, cx| toolbar.step_search(false, cx),
                    )),
            )
            .into_any_element()
    }
}

fn popover_input(input: &gpui::Entity<InputState>, theme: &EditorTheme) -> AnyElement {
    div()
        .px(px(8.))
        .py(px(5.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.quote_bar)
        .bg(theme.code_background)
        .child(
            Input::new(input)
                .appearance(false)
                .bordered(false)
                .w_full()
                .text_size(px(12.5)),
        )
        .into_any_element()
}

fn element_picker(
    label: &'static str,
    open: bool,
    theme: &EditorTheme,
    cx: &mut Context<EditorToolbar>,
) -> AnyElement {
    let mut button = div()
        .id("tb-element")
        .h(px(26.))
        .px(px(8.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .gap(px(5.))
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(if open { theme.accent } else { theme.text })
        .hover(|this| this.bg(theme.code_background))
        .on_click(cx.listener(|toolbar, _, window, cx| toolbar.toggle_elements(window, cx)))
        .child(label)
        .child(Icon::new(IconName::ChevronDown).w(px(12.)).h(px(12.)));
    if open {
        button = button.bg(theme.selection);
    }
    button.into_any_element()
}

fn toolbar_button(
    id: &'static str,
    icon_name: IconName,
    active: bool,
    theme: &EditorTheme,
    cx: &mut Context<EditorToolbar>,
    action: impl Fn(&mut EditorToolbar, &mut Window, &mut Context<EditorToolbar>) + 'static,
) -> AnyElement {
    let mut button = div()
        .id(id)
        .w(px(28.))
        .h(px(26.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|this| this.bg(theme.code_background))
        .on_click(cx.listener(move |this, _, window, cx| {
            action(this, window, cx);
            cx.notify();
        }));
    if active {
        button = button.bg(theme.selection);
    }
    button
        .child(
            Icon::new(icon_name)
                .w(px(15.))
                .h(px(15.))
                .text_color(if active { theme.accent } else { theme.text }),
        )
        .into_any_element()
}

fn tool_button(
    id: &'static str,
    icon_name: IconName,
    active: bool,
    theme: &EditorTheme,
    editor: &gpui::Entity<ChapterEditor>,
    cx: &mut Context<EditorToolbar>,
    action: impl Fn(&mut ChapterEditor, &mut Window, &mut Context<ChapterEditor>) + 'static,
) -> AnyElement {
    tool_button_with_tooltip(id, icon_name, active, None, theme, editor, cx, action)
}

fn script_tool_button(
    id: &'static str,
    icon_name: IconName,
    active: bool,
    tooltip: &'static str,
    theme: &EditorTheme,
    editor: &gpui::Entity<ChapterEditor>,
    cx: &mut Context<EditorToolbar>,
    action: impl Fn(&mut ChapterEditor, &mut Window, &mut Context<ChapterEditor>) + 'static,
) -> AnyElement {
    tool_button_with_tooltip(
        id,
        icon_name,
        active,
        Some(tooltip),
        theme,
        editor,
        cx,
        action,
    )
}

fn tool_button_with_tooltip(
    id: &'static str,
    icon_name: IconName,
    active: bool,
    tooltip: Option<&'static str>,
    theme: &EditorTheme,
    editor: &gpui::Entity<ChapterEditor>,
    cx: &mut Context<EditorToolbar>,
    action: impl Fn(&mut ChapterEditor, &mut Window, &mut Context<ChapterEditor>) + 'static,
) -> AnyElement {
    let editor = editor.clone();
    let mut button = div()
        .id(id)
        .w(px(28.))
        .h(px(26.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|this| this.bg(theme.code_background))
        .on_click(cx.listener(move |_this, _, window, cx| {
            editor.update(cx, |editor, cx| action(editor, window, cx));
            cx.notify();
        }));
    if let Some(tooltip) = tooltip {
        button = button.tooltip(move |window, cx| Tooltip::new(tooltip).build(window, cx));
    }
    if active {
        button = button.bg(theme.selection);
    }
    button
        .child(
            Icon::new(icon_name)
                .w(px(15.))
                .h(px(15.))
                .text_color(if active { theme.accent } else { theme.text }),
        )
        .into_any_element()
}

fn insert_button(
    id: (&'static str, usize),
    icon_name: IconName,
    label: &'static str,
    theme: &EditorTheme,
    cx: &mut Context<EditorToolbar>,
    action: impl Fn(&mut EditorToolbar, Point<Pixels>, &mut Window, &mut Context<EditorToolbar>)
    + 'static,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(5.))
        .h(px(26.))
        .px(px(8.))
        .rounded(px(6.))
        .cursor_pointer()
        .text_size(px(11.5))
        .text_color(theme.text)
        .hover(|this| this.bg(theme.code_background))
        .on_click(
            cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                action(this, event.position(), window, cx);
                cx.notify();
            }),
        )
        .child(
            Icon::new(icon_name)
                .w(px(13.))
                .h(px(13.))
                .text_color(theme.accent),
        )
        .child(label)
        .into_any_element()
}

fn list_option(
    id: &'static str,
    icon_name: IconName,
    label: &'static str,
    active: bool,
    theme: &EditorTheme,
    editor: &gpui::Entity<ChapterEditor>,
    cx: &mut Context<EditorToolbar>,
    action: impl Fn(&mut ChapterEditor, &mut Window, &mut Context<ChapterEditor>) + 'static,
) -> AnyElement {
    let editor = editor.clone();
    let mut row = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(8.))
        .py(px(6.))
        .rounded(px(6.))
        .text_size(px(12.5))
        .cursor_pointer()
        .text_color(theme.text)
        .hover(|this| this.bg(theme.code_background))
        .on_click(cx.listener(move |this, _, window, cx| {
            editor.update(cx, |editor, cx| action(editor, window, cx));
            this.list_open = false;
            cx.notify();
        }))
        .child(
            Icon::new(icon_name)
                .w(px(14.))
                .h(px(14.))
                .text_color(if active { theme.accent } else { theme.muted }),
        )
        .child(label);
    if active {
        row = row.bg(theme.selection);
    }
    row.into_any_element()
}

fn popover_button(
    id: &'static str,
    label: &'static str,
    primary: bool,
    theme: &EditorTheme,
    cx: &mut Context<EditorToolbar>,
    action: impl Fn(&mut EditorToolbar, &mut Window, &mut Context<EditorToolbar>) + 'static,
) -> AnyElement {
    let mut button = div()
        .id(id)
        .px(px(10.))
        .py(px(5.))
        .rounded(px(6.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, window, cx| action(this, window, cx)))
        .child(label);
    button = if primary {
        button.bg(theme.accent).text_color(theme.background)
    } else {
        button
            .border_1()
            .border_color(theme.quote_bar)
            .text_color(theme.text)
            .hover(|this| this.bg(theme.code_background))
    };
    button.into_any_element()
}

/// Accepts `http(s)://`, `mailto:` and bare domains, and rejects anything
/// that isn't a plausible link.
fn normalize_link(raw: &str) -> Result<String, &'static str> {
    let url = raw.trim();
    if url.is_empty() {
        return Err("Enter a link");
    }
    if url.chars().any(char::is_whitespace) {
        return Err("A link can't contain spaces");
    }
    if url.starts_with("http://") || url.starts_with("https://") {
        let rest = url
            .trim_start_matches("https://")
            .trim_start_matches("http://");
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        if host.is_empty() || !(host.contains('.') || host.contains(':') || host == "localhost") {
            return Err("Enter a full URL, like https://example.com");
        }
        return Ok(url.to_string());
    }
    if let Some(address) = url.strip_prefix("mailto:") {
        if address.contains('@') && !address.ends_with('@') {
            return Ok(url.to_string());
        }
        return Err("Enter a valid email address");
    }
    if url.contains("://") {
        return Err("Only http, https and mailto links are supported");
    }
    let domain = url.split(['/', '?', '#']).next().unwrap_or("");
    if domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.') {
        return Ok(format!("https://{url}"));
    }
    Err("Enter a valid URL, like https://example.com")
}

fn separator(theme: &EditorTheme) -> AnyElement {
    div()
        .w(px(1.))
        .h(px(18.))
        .mx(px(4.))
        .bg(theme.quote_bar)
        .into_any_element()
}

/// How a bare link reads in the text: the address without its scheme or a
/// trailing slash, e.g. `x.com/tomoji_ai`.
fn display_url(url: &str) -> String {
    let trimmed = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.strip_prefix("mailto:"))
        .unwrap_or(url);
    let trimmed = trimmed.strip_prefix("www.").unwrap_or(trimmed);
    trimmed.trim_end_matches('/').to_string()
}

#[cfg(test)]
mod link_text_tests {
    use super::display_url;

    #[test]
    fn display_url_drops_scheme_and_trailing_slash() {
        assert_eq!(display_url("https://x.com/tomoji_ai"), "x.com/tomoji_ai");
        assert_eq!(display_url("http://www.example.com/"), "example.com");
        assert_eq!(display_url("mailto:me@example.com"), "me@example.com");
    }
}
