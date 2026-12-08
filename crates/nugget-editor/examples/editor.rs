//! The `ChapterEditor` entity: state, editing commands, keyboard and mouse
//! handling, and the platform text-input bridge.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, PathPromptOptions, Pixels, Point, Render,
    ScrollHandle, StatefulInteractiveElement, Styled, Task, UTF16Selection, Window, div,
    linear_color_stop, linear_gradient, point, px, size,
};
use nugget_doc::{
    Block, BlockKind, ChapterDoc, DocError, LINE_BREAK, MarkKey, Origin, count_words,
    next_word_boundary, previous_word_boundary, shared_block_kind, table_cell_ranges,
};
use nugget_platform::SpellChecker;
use unicode_segmentation::UnicodeSegmentation;

use crate::actions::*;
use crate::element::{
    Decoration, DecorationKind, DocLayout, DocumentElement, column_geometry, layout_document,
};
use crate::input_rules::{self, InputRules};
use crate::style::{EditorStyle, EditorTheme};

/// Events the app listens to (autosave, word counts, toolbar state).
#[derive(Debug, Clone, PartialEq)]
pub enum EditorEvent {
    /// The text or formatting changed.
    Changed,
    /// The selection moved.
    SelectionChanged,
    /// The writer right-clicked inside a non-empty selection. The payload is
    /// the pointer position, so the app can open a context menu there.
    ContextMenu { at: Point<Pixels> },
}

/// A rich-text editor for one chapter.
pub struct ChapterEditor {
    doc: ChapterDoc,
    focus_handle: FocusHandle,
    /// UTF-8 byte range in the chapter's flat text.
    selection: Range<usize>,
    reversed: bool,
    /// IME composition range.
    marked: Option<Range<usize>>,
    /// Horizontal position kept while moving up and down.
    goal_x: Option<Pixels>,
    selecting: bool,
    style: EditorStyle,
    rules: InputRules,
    layout: Option<Rc<DocLayout>>,
    bounds: Option<Bounds<Pixels>>,
    /// Scroll offset at the time `bounds` was captured, so a click after a
    /// scroll uses the current position instead of the previous frame's.
    bounds_scroll: Point<Pixels>,
    scroll: ScrollHandle,
    autoscroll: bool,
    spell: Option<Rc<dyn SpellChecker>>,
    spell_cache: HashMap<String, Vec<Range<usize>>>,
    decorations: Vec<Decoration>,
    extra_decorations: Vec<Decoration>,
    deco_version: u64,
    deco_doc_version: u64,
    /// Index of an image block selected as an object, if any.
    pub(crate) selected_image: Option<usize>,
    /// Pixel dimensions of loaded images, keyed by path.
    image_sizes: HashMap<String, Option<(f32, f32)>>,
    /// Project root, so relative image paths resolve and pasted images can be
    /// copied into `figures/`.
    project_root: Option<PathBuf>,
    pub(crate) blink_on: bool,
    pub(crate) blink_active: bool,
    blink_generation: u64,
    blink_task: Option<Task<()>>,
}

impl EventEmitter<EditorEvent> for ChapterEditor {}

impl Focusable for ChapterEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ChapterEditor {
    pub fn new(doc: ChapterDoc, cx: &mut Context<Self>) -> Self {
        Self {
            doc,
            focus_handle: cx.focus_handle(),
            selection: 0..0,
            reversed: false,
            marked: None,
            goal_x: None,
            selecting: false,
            style: EditorStyle::default(),
            rules: InputRules::default(),
            layout: None,
            bounds: None,
            bounds_scroll: point(px(0.), px(0.)),
            scroll: ScrollHandle::new(),
            autoscroll: false,
            spell: None,
            spell_cache: HashMap::new(),
            decorations: Vec::new(),
            extra_decorations: Vec::new(),
            deco_version: 0,
            deco_doc_version: 0,
            selected_image: None,
            image_sizes: HashMap::new(),
            project_root: None,
            blink_on: true,
            blink_active: false,
            blink_generation: 0,
            blink_task: None,
        }
    }

    // ------------------------------------------------------------ public API

    pub fn doc(&self) -> &ChapterDoc {
        &self.doc
    }

    /// Replaces the document (e.g. when switching chapters).
    pub fn set_doc(&mut self, doc: ChapterDoc, cx: &mut Context<Self>) {
        self.doc = doc;
        self.selection = 0..0;
        self.reversed = false;
        self.marked = None;
        self.layout = None;
        self.goal_x = None;
        self.selected_image = None;
        self.image_sizes.clear();
        // Copy any absolute image paths into the project's figures folder.
        self.migrate_image_paths();
        // Versions restart with each document, so force a decoration pass.
        self.deco_doc_version = 0;
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }

    /// Sets the project root used to resolve relative image paths and to store
    /// pasted pictures.
    pub fn set_project_root(&mut self, root: PathBuf) {
        self.project_root = Some(root);
        self.image_sizes.clear();
        self.layout = None;
    }

    /// Absolute path for a stored image path.
    pub(crate) fn image_path(&self, path: &str) -> PathBuf {
        let path = PathBuf::from(path);
        if path.is_absolute() {
            path
        } else if let Some(root) = &self.project_root {
            root.join(path)
        } else {
            path
        }
    }

    /// Copies a supported image into `figures/` under a content-based name so
    /// the same picture is stored once. Returns the project-relative path.
    fn store_image(&self, source: &str) -> Option<String> {
        let path = Path::new(source);
        let extension = path.extension()?.to_string_lossy().to_lowercase();
        if !matches!(
            extension.as_str(),
            "png" | "jpg" | "jpeg" | "svg" | "webp" | "gif"
        ) {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        let root = self.project_root.as_ref()?;
        let figures = root.join("figures");
        std::fs::create_dir_all(&figures).ok()?;
        let name = format!("fig-{:016x}.{extension}", hash_bytes(&bytes));
        let target = figures.join(&name);
        if !target.exists() {
            std::fs::write(&target, &bytes).ok()?;
        }
        Some(format!("figures/{name}"))
    }

    /// Copies absolute image paths that still exist into `figures/` and
    /// rewrites the block attribute.
    fn migrate_image_paths(&mut self) {
        if self.project_root.is_none() {
            return;
        }
        let images: Vec<(usize, String)> = self
            .doc
            .blocks()
            .into_iter()
            .enumerate()
            .filter(|(_, block)| block.kind == BlockKind::Diagram)
            .filter_map(|(ix, block)| block.image.map(|path| (ix, path)))
            .filter(|(_, path)| Path::new(path).is_absolute() && Path::new(path).exists())
            .collect();
        for (ix, path) in images {
            let Some(stored) = self.store_image(&path) else {
                continue;
            };
            let blocks = self.doc.blocks();
            let Some(block) = blocks.get(ix) else {
                continue;
            };
            let _ = self.doc.set_block_image(
                block.range.end..block.range.end,
                Some(&stored),
                Origin::Import,
            );
        }
    }

    pub fn style(&self) -> &EditorStyle {
        &self.style
    }

    pub fn set_style(&mut self, style: EditorStyle, cx: &mut Context<Self>) {
        self.style = style;
        self.layout = None;
        cx.notify();
    }

    pub fn set_input_rules(&mut self, rules: InputRules) {
        self.rules = rules;
    }

    pub fn set_spell_checker(
        &mut self,
        checker: Option<Rc<dyn SpellChecker>>,
        cx: &mut Context<Self>,
    ) {
        self.spell = checker;
        self.spell_cache.clear();
        self.deco_doc_version = 0;
        cx.notify();
    }

    /// Extra highlights from outside the editor (search hits, AI suggestions).
    pub fn set_highlights(&mut self, decorations: Vec<Decoration>, cx: &mut Context<Self>) {
        self.extra_decorations = decorations;
        self.deco_doc_version = 0;
        cx.notify();
    }

    pub fn selected_range(&self) -> Range<usize> {
        self.selection.clone()
    }

    pub fn selected_text(&self) -> String {
        self.doc.slice(self.selection.clone())
    }

    /// Copies the selection to the system clipboard.
    pub fn copy_selection(&mut self, cx: &mut Context<Self>) {
        if !self.selection.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.selected_text()));
        }
    }

    /// Copies the selection to the clipboard and removes it.
    pub fn cut_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selection.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.selected_text()));
            self.edit(self.selection.clone(), "", Origin::User, window, cx);
        }
    }

    /// Replaces the selection with the clipboard's text.
    pub fn paste_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = input_rules::normalize_paste(&text, self.rules.remove_paste_markers);
            if text.is_empty() {
                return;
            }
            self.doc.break_undo_group();
            self.edit(self.selection.clone(), &text, Origin::Paste, window, cx);
            self.doc.break_undo_group();
        }
    }

    /// The window-space box around `range`, for anchoring a floating toolbar
    /// above a selection. `None` before the first layout pass.
    pub fn selection_bounds(&self, range: &Range<usize>) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        let origin = self.bounds?.origin;
        let mut rects = layout.selection_rects(range).into_iter();
        let first = rects.next()?;
        let union = rects.fold(first, |acc, rect| acc.union(&rect));
        Some(Bounds::new(union.origin + origin, union.size))
    }

    pub fn cursor_offset(&self) -> usize {
        if self.reversed {
            self.selection.start
        } else {
            self.selection.end
        }
    }

    pub fn word_count(&self) -> usize {
        self.doc.word_count()
    }

    pub fn selection_word_count(&self) -> usize {
        count_words(&self.selected_text())
    }

    /// Block kind under the caret, for toolbar state.
    pub fn current_block_kind(&self) -> BlockKind {
        self.doc.block_at(self.cursor_offset()).kind
    }

    /// The shared kind of every block the selection touches, or `None` when
    /// the selection is empty or spans mixed kinds. The toolbar uses this so a
    /// mixed multi-block selection shows no block button as active.
    pub fn active_block_kind(&self) -> Option<BlockKind> {
        shared_block_kind(&self.doc.touched_block_kinds(self.selection.clone()))
    }

    /// Kinds of every block the selection touches, in document order.
    pub fn touched_block_kinds(&self) -> Vec<BlockKind> {
        self.doc.touched_block_kinds(self.selection.clone())
    }

    /// Whether the selection (or the caret's formatting) has `key`.
    pub fn has_mark(&self, key: MarkKey) -> bool {
        self.doc.range_has_mark(self.selection.clone(), key)
    }

    /// The URL of the link on the current selection, if every selected
    /// character is linked.
    pub fn selection_link(&self) -> Option<String> {
        let range = self.selection.clone();
        if range.is_empty() || !self.doc.range_has_mark(range.clone(), MarkKey::Link) {
            return None;
        }
        self.doc.marks_at((range.start + 1).min(range.end)).link
    }

    pub fn set_selection(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        let max = self.doc.max_offset();
        self.selection = range.start.min(max)..range.end.min(max);
        self.reversed = false;
        self.goal_x = None;
        self.autoscroll = true;
        self.blink_on = true;
        cx.emit(EditorEvent::SelectionChanged);
        cx.notify();
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        self.start_blinking(cx);
    }

    pub(crate) fn start_blinking(&mut self, cx: &mut Context<Self>) {
        self.blink_active = true;
        self.blink_on = true;
        self.blink_generation = self.blink_generation.wrapping_add(1);
        let generation = self.blink_generation;
        self.blink_task = Some(cx.spawn(async move |editor, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(530))
                    .await;
                let keep_going = editor
                    .update(cx, |editor, cx| {
                        if !editor.blink_active || editor.blink_generation != generation {
                            return false;
                        }
                        editor.blink_on = !editor.blink_on;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }

    pub(crate) fn stop_blinking(&mut self, cx: &mut Context<Self>) {
        self.blink_active = false;
        self.blink_on = false;
        self.blink_generation = self.blink_generation.wrapping_add(1);
        self.blink_task = None;
        cx.notify();
    }

    /// Applies an AI suggestion as one undoable step, tagged as AI-made.
    /// Returns true when the edit was accepted by the document.
    pub fn apply_suggestion(
        &mut self,
        range: Range<usize>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.doc.break_undo_group();
        let applied = self.edit(range, text, Origin::Ai, window, cx);
        self.doc.break_undo_group();
        applied
    }

    /// Applies several AI suggestions as a single undoable step.
    pub fn apply_suggestions(
        &mut self,
        edits: Vec<(Range<usize>, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if edits.is_empty() {
            return false;
        }
        self.doc.break_undo_group();
        let applied = report(self.doc.replace_many(edits, Origin::Ai)).is_some();
        if applied {
            self.clamp_selection();
            self.changed(window, cx);
        }
        self.doc.break_undo_group();
        applied
    }

    pub fn toggle_mark(&mut self, key: MarkKey, window: &mut Window, cx: &mut Context<Self>) {
        let range = self.selection.clone();
        if range.is_empty() {
            return;
        }
        if report(self.doc.toggle_mark(range, key, Origin::User)).is_some() {
            self.changed(window, cx);
        }
    }

    pub fn set_block_kind(&mut self, kind: BlockKind, window: &mut Window, cx: &mut Context<Self>) {
        let range = self.selection.clone();
        let kinds = self.doc.touched_block_kinds(range.clone());
        let Some(target) = conversion_target(&kinds, kind) else {
            return;
        };
        if report(self.doc.set_block_kind(range, target, Origin::User)).is_some() {
            self.changed(window, cx);
        }
    }

    /// Links the selection to its own text (or to a slug of it), or removes
    /// the link when the selection is already linked.
    pub fn set_link_from_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let range = self.selection.clone();
        if range.is_empty() {
            return;
        }
        if self.doc.range_has_mark(range.clone(), MarkKey::Link) {
            if report(self.doc.set_link(range, None, Origin::User)).is_some() {
                self.changed(window, cx);
            }
            return;
        }
        let text = self.doc.slice(range.clone()).trim().to_string();
        if text.is_empty() {
            return;
        }
        let url = if text.starts_with("http://")
            || text.starts_with("https://")
            || text.starts_with("mailto:")
        {
            text
        } else {
            format!("https://{}", text.to_lowercase().replace(' ', "-"))
        };
        if report(self.doc.set_link(range, Some(&url), Origin::User)).is_some() {
            self.changed(window, cx);
        }
    }

    /// Applies a validated link to the current selection.
    pub fn set_link_url(&mut self, url: &str, cx: &mut Context<Self>) {
        let range = self.selection.clone();
        if range.is_empty() {
            return;
        }
        if report(self.doc.set_link(range, Some(url), Origin::User)).is_some() {
            self.formatting_changed(cx);
        }
    }

    /// Removes the link from the current selection.
    pub fn remove_link(&mut self, cx: &mut Context<Self>) {
        let range = self.selection.clone();
        if range.is_empty() {
            return;
        }
        if report(self.doc.set_link(range, None, Origin::User)).is_some() {
            self.formatting_changed(cx);
        }
    }

    /// Indents the current list item one level (or the selection's blocks).
    pub fn indent_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if report(
            self.doc
                .change_indent(self.selection.clone(), 1, Origin::User),
        )
        .is_some()
        {
            self.changed(window, cx);
        }
    }

    /// Outdents the current list item one level (or the selection's blocks).
    pub fn outdent_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if report(
            self.doc
                .change_indent(self.selection.clone(), -1, Origin::User),
        )
        .is_some()
        {
            self.changed(window, cx);
        }
    }

    /// Inserts a horizontal rule on its own line.
    pub fn insert_horizontal_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.insert_special_block(BlockKind::Rule, None, None, window, cx);
    }

    /// Removes empty paragraphs from the whole chapter as one undo step.
    pub fn remove_empty_paragraphs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.doc.break_undo_group();
        if let Some(true) = report(self.doc.remove_empty_paragraphs(Origin::User)) {
            self.clamp_selection();
            self.changed(window, cx);
        }
        self.doc.break_undo_group();
    }

    /// Replaces the selection with plain text as a normal user edit.
    pub fn insert_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !text.is_empty() {
            self.edit(self.selection.clone(), text, Origin::User, window, cx);
        }
    }

    /// Replaces the selection with text, optionally linked.
    pub fn insert_link(
        &mut self,
        text: &str,
        url: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.is_empty() {
            return;
        }
        let start = self.selection.start.min(self.selection.end);
        self.edit(self.selection.clone(), text, Origin::User, window, cx);
        if let Some(url) = url
            && report(
                self.doc
                    .set_link(start..start + text.len(), Some(url), Origin::User),
            )
            .is_some()
        {
            self.formatting_changed(cx);
        }
    }

    /// Inserts a 2-column, 3-row table (first row header) at the caret,
    /// splitting the paragraph when the caret is inside one.
    pub fn insert_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const TABLE: &str = "Column 1\tColumn 2\nCell\tCell\nCell\tCell\n";
        let caret = self.cursor_offset();
        let block = self.doc.block_at(caret);
        self.doc.break_undo_group();
        let empty = block.text.trim().is_empty();
        let (at, text, table_offset) = if empty {
            (block.range.start, TABLE.to_string(), 0)
        } else {
            (caret, format!("\n{TABLE}"), 1)
        };
        let Some(end) = report(self.doc.replace(at..at, &text, Origin::User)) else {
            return;
        };
        let table_start = at + table_offset;
        let table_end = table_start + TABLE.len().saturating_sub(1);
        let _ = self
            .doc
            .set_block_kind(table_start..table_end, BlockKind::Table, Origin::User);
        self.selection = end..end;
        self.changed(window, cx);
    }

    /// Whether the caret is inside a table row.
    pub fn table_active(&self) -> bool {
        self.current_block_kind() == BlockKind::Table
    }

    /// The table run around the caret: all row blocks, the run's first index,
    /// and the caret's row index.
    fn table_run(&self) -> Option<(Vec<Block>, usize, usize)> {
        let blocks = self.doc.blocks();
        let caret = self.cursor_offset();
        let row = self
            .doc
            .touched_block_indices(caret..caret)
            .first()
            .copied()?;
        if blocks.get(row)?.kind != BlockKind::Table {
            return None;
        }
        let mut start = row;
        while start > 0 && blocks[start - 1].kind == BlockKind::Table {
            start -= 1;
        }
        let mut end = row;
        while end + 1 < blocks.len() && blocks[end + 1].kind == BlockKind::Table {
            end += 1;
        }
        Some((blocks, start, row))
    }

    fn table_columns(blocks: &[Block], start: usize, end: usize) -> usize {
        blocks[start..=end]
            .iter()
            .map(|block| table_cell_ranges(&block.text).len())
            .max()
            .unwrap_or(1)
    }

    fn table_cell_index(&self, block: &Block) -> usize {
        let ranges = table_cell_ranges(&block.text);
        let local = self.cursor_offset().saturating_sub(block.range.start);
        ranges
            .iter()
            .position(|range| local <= range.end)
            .unwrap_or(ranges.len().saturating_sub(1))
    }

    pub fn table_add_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((blocks, start, row)) = self.table_run() else {
            return;
        };
        let mut end = row;
        while end + 1 < blocks.len() && blocks[end + 1].kind == BlockKind::Table {
            end += 1;
        }
        let columns = Self::table_columns(&blocks, start, end);
        let at = blocks[end].range.end;
        let row_text = "\t".repeat(columns.saturating_sub(1));
        self.doc.break_undo_group();
        let Some(new_end) = report(self.doc.replace(
            at..at,
            &format!("\n{row_text}"),
            Origin::User,
        )) else {
            return;
        };
        let _ = self
            .doc
            .set_block_kind(at + 1..new_end, BlockKind::Table, Origin::User);
        self.selection = (at + 1)..(at + 1);
        self.changed(window, cx);
    }

    pub fn table_delete_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((blocks, start, row)) = self.table_run() else {
            return;
        };
        let mut end = row;
        while end + 1 < blocks.len() && blocks[end + 1].kind == BlockKind::Table {
            end += 1;
        }
        // Keep at least one row; a table is removed with Delete table.
        if end == start {
            return;
        }
        let block = &blocks[row];
        let range = if row == end {
            block.range.start.saturating_sub(1)..block.range.end
        } else {
            block.range.start..(block.range.end + 1).min(self.doc.len())
        };
        self.doc.break_undo_group();
        if report(self.doc.delete(range, Origin::User)).is_some() {
            self.clamp_selection();
            self.changed(window, cx);
        }
    }

    pub fn table_add_column(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((blocks, start, row)) = self.table_run() else {
            return;
        };
        let mut end = row;
        while end + 1 < blocks.len() && blocks[end + 1].kind == BlockKind::Table {
            end += 1;
        }
        if Self::table_columns(&blocks, start, end) >= 4 {
            return;
        }
        let edits: Vec<(Range<usize>, String)> = blocks[start..=end]
            .iter()
            .map(|block| (block.range.end..block.range.end, "\t".to_string()))
            .collect();
        self.doc.break_undo_group();
        if report(self.doc.replace_many(edits, Origin::User)).is_some() {
            self.changed(window, cx);
        }
    }

    pub fn table_delete_column(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((blocks, start, row)) = self.table_run() else {
            return;
        };
        let mut end = row;
        while end + 1 < blocks.len() && blocks[end + 1].kind == BlockKind::Table {
            end += 1;
        }
        if Self::table_columns(&blocks, start, end) <= 1 {
            return;
        }
        let cell = self.table_cell_index(&blocks[row]);
        let mut edits = Vec::new();
        for block in &blocks[start..=end] {
            let ranges = table_cell_ranges(&block.text);
            let Some(range) = ranges.get(cell) else {
                continue;
            };
            let remove = if cell + 1 < ranges.len() {
                range.start..ranges[cell + 1].start
            } else if cell > 0 {
                ranges[cell - 1].end..range.end
            } else {
                range.clone()
            };
            edits.push((
                block.range.start + remove.start..block.range.start + remove.end,
                String::new(),
            ));
        }
        self.doc.break_undo_group();
        if report(self.doc.replace_many(edits, Origin::User)).is_some() {
            self.clamp_selection();
            self.changed(window, cx);
        }
    }

    pub fn table_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((blocks, start, _row)) = self.table_run() else {
            return;
        };
        let mut end = start;
        while end + 1 < blocks.len() && blocks[end + 1].kind == BlockKind::Table {
            end += 1;
        }
        let first = &blocks[start];
        let last = &blocks[end];
        self.doc.break_undo_group();
        if end + 1 < blocks.len() {
            let range = first.range.start..(last.range.end + 1).min(self.doc.len());
            if report(self.doc.delete(range.clone(), Origin::User)).is_some() {
                let _ = self.doc.set_block_kind(
                    range.start..range.start,
                    BlockKind::Paragraph,
                    Origin::User,
                );
                self.selection = range.start..range.start;
                self.changed(window, cx);
            }
        } else if first.range.start > 0 {
            let range = first.range.start - 1..last.range.end;
            if report(self.doc.delete(range, Origin::User)).is_some() {
                self.clamp_selection();
                self.changed(window, cx);
            }
        } else if report(
            self.doc
                .delete(first.range.start..last.range.end, Origin::User),
        )
        .is_some()
        {
            let _ = self
                .doc
                .set_block_kind(0..0, BlockKind::Paragraph, Origin::User);
            self.selection = 0..0;
            self.changed(window, cx);
        }
    }

    /// The first row is the header unless its indent flag is set to 1.
    pub fn table_toggle_header(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((blocks, start, _row)) = self.table_run() else {
            return;
        };
        let first = &blocks[start];
        let on = first.indent == 0;
        let delta = if on { 1 } else { -1 };
        self.doc.break_undo_group();
        if report(
            self.doc
                .change_indent(first.range.start..first.range.start, delta, Origin::User),
        )
        .is_some()
        {
            self.changed(window, cx);
        }
    }

    /// Opens a file picker and inserts the chosen image as a diagram block.
    pub fn pick_diagram(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a diagram (PNG or SVG)".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let _ = cx.update(|window, cx| {
                let _ = this.update(cx, |editor, cx| {
                    if let Some(path) = picked {
                        editor.insert_diagram_path(&path.to_string_lossy(), window, cx);
                    }
                });
            });
        })
        .detach();
    }

    pub fn insert_diagram_path(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let stored = self.store_image(path).unwrap_or_else(|| path.to_string());
        self.insert_special_block(BlockKind::Diagram, Some(&stored), None, window, cx);
    }

    /// Inserts a picture with an optional caption. The caption is the block's
    /// text and can be edited in place below the image.
    pub fn insert_diagram(
        &mut self,
        path: &str,
        caption: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caption = caption.trim().replace(['\n', '\r'], " ");
        let caption = (!caption.is_empty()).then_some(caption.as_str());
        let stored = self.store_image(path).unwrap_or_else(|| path.to_string());
        self.insert_special_block(BlockKind::Diagram, Some(&stored), caption, window, cx);
    }

    fn insert_special_block(
        &mut self,
        kind: BlockKind,
        image: Option<&str>,
        caption: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caret = self.cursor_offset();
        let block = self.doc.block_at(caret);
        self.doc.break_undo_group();
        // Insert at the caret, splitting a non-empty paragraph so text after
        // the caret moves below the new block.
        let empty = block.text.trim().is_empty();
        let base = if empty { block.range.start } else { caret };
        if !empty && report(self.doc.insert(base, "\n", Origin::User)).is_none() {
            return;
        }
        let text_start = base + if empty { 0 } else { 1 };
        let text_end = if let Some(caption) = caption {
            report(self.doc.insert(text_start, caption, Origin::User)).unwrap_or(text_start)
        } else {
            text_start
        };
        if report(self.doc.insert(text_end, "\n", Origin::User)).is_none() {
            return;
        }
        // After the newline is inserted, the block ending at `text_end` is the
        // new special block; tag that newline, not the following one.
        let _ = self
            .doc
            .set_block_kind(text_end..text_end, kind, Origin::User);
        let _ = self
            .doc
            .set_block_image(text_end..text_end, image, Origin::User);
        let next = (text_end + 1).min(self.doc.max_offset());
        let _ = self
            .doc
            .set_block_kind(next..next, BlockKind::Paragraph, Origin::User);
        let _ = self.doc.set_block_image(next..next, None, Origin::User);
        self.selection = next..next;
        self.changed(window, cx);
    }

    pub fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(true) = report(self.doc.undo()) {
            self.clamp_selection();
            self.changed(window, cx);
        }
    }

    pub fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(true) = report(self.doc.redo()) {
            self.clamp_selection();
            self.changed(window, cx);
        }
    }

    // ------------------------------------------------- crate-internal hooks

    pub(crate) fn focus_handle_ref(&self) -> &FocusHandle {
        &self.focus_handle
    }

    pub(crate) fn wants_autoscroll(&self) -> bool {
        self.autoscroll
    }

    pub(crate) fn set_bounds(&mut self, bounds: Bounds<Pixels>) {
        self.bounds = Some(bounds);
        self.bounds_scroll = self.scroll.offset();
    }

    /// Scrolls so `caret` (window coordinates) is visible. Returns true if
    /// the scroll position changed.
    pub(crate) fn scroll_caret_into_view(&mut self, caret: Bounds<Pixels>) -> bool {
        self.autoscroll = false;
        let viewport = self.scroll.bounds();
        if viewport.size.height <= px(0.) {
            return false;
        }
        let margin = px(48.);
        let mut offset = self.scroll.offset();
        let before = offset;
        if caret.bottom() + margin > viewport.bottom() {
            offset.y -= caret.bottom() + margin - viewport.bottom();
        } else if caret.top() - margin < viewport.top() {
            offset.y += viewport.top() - (caret.top() - margin);
        }
        offset.y = offset.y.min(px(0.));
        if offset != before {
            self.scroll.set_offset(offset);
            true
        } else {
            false
        }
    }

    /// Loads the pixel size of each diagram once, so layout can use the real
    /// aspect ratio. New sizes invalidate the layout cache.
    fn refresh_image_sizes(&mut self, window: &mut Window, cx: &mut App) {
        let paths: Vec<String> = self
            .doc
            .snapshot()
            .blocks
            .iter()
            .filter(|block| block.kind == BlockKind::Diagram)
            .filter_map(|block| block.image.clone())
            .collect();
        let mut added = false;
        for path in paths {
            if self.image_sizes.contains_key(&path) {
                continue;
            }
            let resource = gpui::Resource::from(self.image_path(&path));
            // `get_asset`, not `use_asset`: this also runs inside the layout
            // measure callback, where no view is being rendered and
            // `use_asset` panics. The paint path's `use_asset` already
            // schedules the redraw once the image has loaded.
            let size = match window.get_asset::<gpui::ImageAssetLoader>(&resource, cx) {
                Some(Ok(image)) if image.frame_count() > 0 => {
                    let size = image.size(0);
                    Some((size.width.0 as f32, size.height.0 as f32))
                }
                _ => None,
            };
            // Don't cache a failed/loading result: an image that finishes
            // decoding later should trigger a fresh layout with its real size.
            if let Some(size) = size {
                self.image_sizes.insert(path, Some(size));
                added = true;
            }
        }
        if added {
            self.layout = None;
        }
    }

    fn resolved_image_sizes(&self) -> HashMap<String, (f32, f32)> {
        self.image_sizes
            .iter()
            .filter_map(|(path, size)| size.map(|size| (path.clone(), size)))
            .collect()
    }

    pub(crate) fn ensure_layout(
        &mut self,
        width: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> Rc<DocLayout> {
        self.refresh_image_sizes(window, cx);
        self.refresh_decorations();
        let version = self.doc.version();
        if let Some(layout) = &self.layout
            && layout.width == width
            && layout.doc_version == version
            && layout.deco_version == self.deco_version
        {
            return layout.clone();
        }
        let snapshot = self.doc.snapshot();
        let mut decorations = self.decorations.clone();
        decorations.extend(self.extra_decorations.iter().cloned());
        if let Some(marked) = &self.marked {
            decorations.push(Decoration {
                range: marked.clone(),
                kind: DecorationKind::Marked,
            });
        }
        let blocks = layout_document(
            &snapshot.blocks,
            &decorations,
            &self.style,
            width,
            window,
            &self.resolved_image_sizes(),
        );
        let (column_left, column_width) = column_geometry(&self.style, width);
        // Keep a little air below the last line so the end of the text stays
        // readable instead of sitting flush against the viewport edge.
        let bottom_breathing_room = px(56.);
        let height = blocks.last().map(|b| b.bottom()).unwrap_or(px(0.))
            + px(self.style.padding_y * 2.)
            + bottom_breathing_room;
        let layout = Rc::new(DocLayout {
            width,
            doc_version: version,
            deco_version: self.deco_version,
            column_left,
            column_width,
            blocks,
            height,
        });
        self.layout = Some(layout.clone());
        layout
    }

    /// Recomputes spellcheck squiggles when the text changed. Results are
    /// cached per block text, so only edited blocks are re-checked.
    fn refresh_decorations(&mut self) {
        let version = self.doc.version();
        if self.deco_doc_version == version {
            return;
        }
        self.deco_doc_version = version;
        self.deco_version += 1;
        self.decorations.clear();
        let Some(spell) = self.spell.clone() else {
            return;
        };
        let caret = self.cursor_offset();
        let snapshot = self.doc.snapshot();
        let mut next_cache = HashMap::new();
        for block in &snapshot.blocks {
            if block.text.trim().is_empty() || block.kind == BlockKind::SceneBreak {
                continue;
            }
            let ranges = self
                .spell_cache
                .remove(&block.text)
                .unwrap_or_else(|| spell.misspelled(&block.text));
            for range in &ranges {
                let abs = block.range.start + range.start..block.range.start + range.end;
                // Don't flag the word being typed.
                if abs.start <= caret && caret <= abs.end {
                    continue;
                }
                self.decorations.push(Decoration {
                    range: abs,
                    kind: DecorationKind::Misspelling,
                });
            }
            next_cache.insert(block.text.clone(), ranges);
        }
        self.spell_cache = next_cache;
    }

    // ------------------------------------------------------------- editing

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.autoscroll = true;
        self.blink_on = true;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }

    /// Emits a change for a marks-only edit, which doesn't affect the platform
    /// text input contents.
    fn formatting_changed(&mut self, cx: &mut Context<Self>) {
        self.goal_x = None;
        self.autoscroll = true;
        self.blink_on = true;
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }

    fn clamp_selection(&mut self) {
        let max = self.doc.max_offset();
        let text = self.doc.text();
        let fix = |mut o: usize| {
            o = o.min(max);
            while !text.is_char_boundary(o) {
                o -= 1;
            }
            o
        };
        self.selection = fix(self.selection.start)..fix(self.selection.end);
        self.marked = None;
    }

    fn edit(
        &mut self,
        range: Range<usize>,
        text: &str,
        origin: Origin,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.selected_image = None;
        let max = self.doc.max_offset();
        let range = range.start.min(max)..range.end.min(max);
        if let Some(end) = report(self.doc.replace(range, text, origin)) {
            self.selection = end..end;
            self.reversed = false;
            self.changed(window, cx);
            true
        } else {
            false
        }
    }

    /// Typing, with input rules applied.
    fn type_text(
        &mut self,
        range: Range<usize>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let flat = self.doc.text();
        let previous = flat[..range.start].chars().next_back();

        if text == " " && range.is_empty() && self.rules.block_prefixes {
            let block = self.doc.block_at(range.start);
            let before = &block.text[..range.start - block.range.start];
            if block.kind == BlockKind::Paragraph
                && let Some(kind) = input_rules::block_prefix(before)
            {
                self.doc.break_undo_group();
                let prefix = block.range.start..range.start;
                if report(self.doc.delete(prefix, Origin::User)).is_some()
                    && report(self.doc.set_block_kind(
                        block.range.start..block.range.start,
                        kind,
                        Origin::User,
                    ))
                    .is_some()
                {
                    self.selection = block.range.start..block.range.start;
                    self.changed(window, cx);
                }
                return;
            }
        }
        if self.rules.smart_dashes && input_rules::is_dash_pair(text, previous) && range.is_empty()
        {
            self.edit(
                range.start - 1..range.end,
                "\u{2014}",
                Origin::User,
                window,
                cx,
            );
            return;
        }
        if self.rules.smart_quotes
            && let Some(curly) = input_rules::smart_quote(text, previous)
        {
            self.edit(range, curly, Origin::User, window, cx);
            return;
        }
        self.edit(range, text, Origin::User, window, cx);
    }

    fn move_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        let offset = offset.min(self.doc.max_offset());
        self.selection = offset..offset;
        self.reversed = false;
        self.marked = None;
        self.selected_image = None;
        // A new caret position starts a fresh vertical goal. Up/Down save and
        // restore their column around this call.
        self.goal_x = None;
        self.autoscroll = true;
        self.doc.break_undo_group();
        window.notify_text_selection_changed(&self.focus_handle);
        cx.emit(EditorEvent::SelectionChanged);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        let offset = offset.min(self.doc.max_offset());
        self.selected_image = None;
        self.goal_x = None;
        if self.reversed {
            self.selection.start = offset;
        } else {
            self.selection.end = offset;
        }
        if self.selection.end < self.selection.start {
            self.reversed = !self.reversed;
            self.selection = self.selection.end..self.selection.start;
        }
        self.autoscroll = true;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.emit(EditorEvent::SelectionChanged);
        cx.notify();
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        let text = self.doc.text();
        text.grapheme_indices(true)
            .rev()
            .find_map(|(ix, _)| (ix < offset).then_some(ix))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        let text = self.doc.text();
        text.grapheme_indices(true)
            .find_map(|(ix, _)| (ix > offset).then_some(ix))
            .unwrap_or(text.len())
            .min(self.doc.max_offset())
    }

    fn vertical_target(&mut self, offset: usize, down: bool) -> usize {
        let Some(layout) = self.layout.clone() else {
            return offset;
        };
        let ix = layout.block_index_for_offset(offset);
        let block = &layout.blocks[ix];
        let local = offset - block.range.start;
        let here = block.point_for(local);
        // Tables move inside the caret's cell using that cell's wrapped lines.
        if let Some(table) = &block.table
            && let Some(cell) = table.cell_containing(local)
        {
            let sub = local.saturating_sub(cell.range.start);
            let line = cell
                .line_starts
                .iter()
                .rposition(|start| *start <= sub)
                .unwrap_or(0);
            let lines = cell.line_starts.len();
            let cell_left = block.origin.x + cell.x;
            let goal = *self.goal_x.get_or_insert(here.x);
            let lh = block.metrics.line_height;
            let target_y = if down && line + 1 < lines {
                Some(lh * (line as f32 + 1.5))
            } else if !down && line > 0 {
                Some(lh * (line as f32 - 0.5))
            } else {
                None
            };
            if let Some(y) = target_y {
                let ix = cell
                    .line
                    .closest_index_for_position(point(goal - cell_left, y), lh)
                    .unwrap_or_else(|ix| ix)
                    .min(cell.range.len());
                return block.range.start + cell.range.start + ix;
            }
        }
        // Preserve the absolute element-space column across blocks. Each
        // block's `offset_for` subtracts its own text inset, so moving from a
        // list or quote to a paragraph keeps the caret in the same visual
        // column instead of shifting it by the inset.
        let goal = *self.goal_x.get_or_insert(here.x);
        let line = block.visual_line_of(local);
        let target_block_ix;
        let y;
        if down {
            if line + 1 < block.line_starts.len() {
                target_block_ix = ix;
                y = block.origin.y + block.metrics.line_height * (line as f32 + 1.5);
            } else if ix + 1 < layout.blocks.len() {
                target_block_ix = ix + 1;
                y = layout.blocks[ix + 1].origin.y + px(1.);
            } else {
                return self.doc.max_offset();
            }
        } else if line > 0 {
            target_block_ix = ix;
            y = block.origin.y + block.metrics.line_height * (line as f32 - 0.5);
        } else if ix > 0 {
            target_block_ix = ix - 1;
            y = layout.blocks[ix - 1].bottom() - px(1.);
        } else {
            return 0;
        }
        let target = &layout.blocks[target_block_ix];
        target.range.start + target.offset_for(point(goal, y))
    }

    fn line_bounds(&self, offset: usize) -> Range<usize> {
        let Some(layout) = self.layout.as_ref() else {
            let block = self.doc.block_at(offset);
            return block.range;
        };
        let block = &layout.blocks[layout.block_index_for_offset(offset)];
        let local = offset - block.range.start;
        if let Some(table) = &block.table
            && let Some(cell) = table.cell_containing(local)
        {
            let sub = local.saturating_sub(cell.range.start);
            let line = cell
                .line_starts
                .iter()
                .rposition(|start| *start <= sub)
                .unwrap_or(0);
            let start = cell.line_starts.get(line).copied().unwrap_or(0);
            let end = cell
                .line_starts
                .get(line + 1)
                .copied()
                .unwrap_or(cell.range.len());
            let base = block.range.start + cell.range.start;
            return base + start..base + end;
        }
        let line = block.visual_line_of(local);
        let lr = block.visual_line_range(line);
        let mut end = block.range.start + lr.end;
        // At a wrap, the line's last character is the space before the wrap.
        if line + 1 < block.line_starts.len() {
            end = self
                .previous_boundary(end)
                .max(block.range.start + lr.start);
        }
        block.range.start + lr.start..end
    }

    fn offset_for_window_point(&self, position: Point<Pixels>) -> usize {
        match (&self.layout, self.bounds) {
            (Some(layout), Some(bounds)) => {
                // `bounds` was captured at `bounds_scroll`; add the scroll delta
                // so a click after scrolling maps into the text under the
                // pointer, not the previous frame's position.
                let adjust = self.scroll.offset() - self.bounds_scroll;
                layout.offset_for_point(position - bounds.origin + adjust)
            }
            _ => self.cursor_offset(),
        }
    }

    /// Block index of an image whose picture contains `position`.
    fn image_at_point(&self, position: Point<Pixels>) -> Option<usize> {
        let layout = self.layout.as_ref()?;
        let bounds = self.bounds?;
        let adjust = self.scroll.offset() - self.bounds_scroll;
        let local = position - bounds.origin + adjust;
        for (ix, block) in layout.blocks.iter().enumerate() {
            let Some(height) = block.image_height else {
                continue;
            };
            let rect = Bounds::new(
                point(block.origin.x, block.top),
                size(block.column_width - block.metrics.inset, height),
            );
            if local.x >= rect.origin.x
                && local.x <= rect.origin.x + rect.size.width
                && local.y >= rect.origin.y
                && local.y <= rect.origin.y + rect.size.height
            {
                return Some(ix);
            }
        }
        None
    }

    /// True when the selection covers at least two whole table rows, which
    /// Delete/Backspace should remove as a table rather than merge rows.
    fn selection_covers_table(&self) -> bool {
        if self.selection.is_empty() {
            return false;
        }
        let blocks = self.doc.blocks();
        let touched = self.doc.touched_block_indices(self.selection.clone());
        touched.len() >= 2
            && touched
                .iter()
                .all(|ix| blocks.get(*ix).is_some_and(|b| b.kind == BlockKind::Table))
    }

    fn delete_selected_image(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(ix) = self.selected_image.take() else {
            return false;
        };
        self.remove_image_at(ix, window, cx);
        true
    }

    /// Removes the picture block at `index` as one undo step.
    pub fn remove_image_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let blocks = self.doc.blocks();
        let Some(block) = blocks.get(index) else {
            return;
        };
        let range = if index + 1 < blocks.len() {
            block.range.start..(block.range.end + 1).min(self.doc.len())
        } else if block.range.start > 0 {
            block.range.start - 1..block.range.end
        } else {
            block.range.clone()
        };
        self.doc.break_undo_group();
        if report(self.doc.delete(range, Origin::User)).is_some() {
            self.selected_image = None;
            self.clamp_selection();
            self.changed(window, cx);
        }
    }

    /// Replaces a missing picture at `index`, keeping its caption.
    pub fn replace_image_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let blocks = self.doc.blocks();
        let Some(block) = blocks.get(index) else {
            return;
        };
        if block.kind != BlockKind::Diagram {
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a replacement image".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                _ => None,
            };
            let _ = cx.update(|window, cx| {
                let _ = this.update(cx, |editor, cx| {
                    let Some(path) = picked else {
                        return;
                    };
                    let Some(stored) = editor.store_image(&path.to_string_lossy()) else {
                        return;
                    };
                    let blocks = editor.doc.blocks();
                    let Some(block) = blocks.get(index) else {
                        return;
                    };
                    let at = block.range.end;
                    let old_path = block.image.clone();
                    if report(
                        editor
                            .doc
                            .set_block_image(at..at, Some(&stored), Origin::User),
                    )
                    .is_some()
                    {
                        if let Some(old) = old_path {
                            editor.image_sizes.remove(&old);
                        }
                        editor.image_sizes.remove(&stored);
                        editor.layout = None;
                        editor.changed(window, cx);
                    }
                });
            });
        })
        .detach();
    }

    // ------------------------------------------------------------ actions

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.delete_selected_image(window, cx) {
            return;
        }
        if self.selection_covers_table() {
            self.table_delete(window, cx);
            return;
        }
        if self.selection.is_empty() {
            let caret = self.cursor_offset();
            let block = self.doc.block_at(caret);
            // Backspace at a table row's start never merges rows.
            if block.kind == BlockKind::Table && caret == block.range.start {
                return;
            }
            // At the start of a list item, quote or heading, Backspace first
            // removes the formatting (or indent) rather than merging blocks.
            if caret == block.range.start
                && (block.kind != BlockKind::Paragraph || block.indent > 0)
            {
                let result = if block.indent > 0 {
                    self.doc.change_indent(caret..caret, -1, Origin::User)
                } else {
                    self.doc
                        .set_block_kind(caret..caret, BlockKind::Paragraph, Origin::User)
                };
                if report(result).is_some() {
                    self.changed(window, cx);
                }
                return;
            }
            let prev = self.previous_boundary(caret);
            if prev == caret {
                return;
            }
            self.edit(prev..caret, "", Origin::User, window, cx);
        } else {
            self.edit(self.selection.clone(), "", Origin::User, window, cx);
        }
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.delete_selected_image(window, cx) {
            return;
        }
        if self.selection_covers_table() {
            self.table_delete(window, cx);
            return;
        }
        if self.selection.is_empty() {
            let caret = self.cursor_offset();
            let block = self.doc.block_at(caret);
            // Delete at a table row's end never merges rows.
            if block.kind == BlockKind::Table && caret == block.range.end {
                return;
            }
            let next = self.next_boundary(caret);
            if next == caret {
                return;
            }
            self.edit(caret..next, "", Origin::User, window, cx);
        } else {
            self.edit(self.selection.clone(), "", Origin::User, window, cx);
        }
    }

    fn delete_word_left(
        &mut self,
        _: &DeleteWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selection.is_empty() {
            let caret = self.cursor_offset();
            let start = previous_word_boundary(&self.doc.text(), caret);
            self.edit(start..caret, "", Origin::User, window, cx);
        } else {
            self.edit(self.selection.clone(), "", Origin::User, window, cx);
        }
    }

    fn delete_word_right(
        &mut self,
        _: &DeleteWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selection.is_empty() {
            let caret = self.cursor_offset();
            let end = next_word_boundary(&self.doc.text(), caret).min(self.doc.max_offset());
            self.edit(caret..end, "", Origin::User, window, cx);
        } else {
            self.edit(self.selection.clone(), "", Origin::User, window, cx);
        }
    }

    fn delete_to_line_start(
        &mut self,
        _: &DeleteToLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caret = self.cursor_offset();
        let start = self.line_bounds(caret).start;
        let range = if self.selection.is_empty() {
            start..caret
        } else {
            self.selection.clone()
        };
        self.edit(range, "", Origin::User, window, cx);
    }

    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        self.split_line(window, cx);
    }

    /// Inserts a soft line break inside the current block (Shift+Enter).
    pub fn insert_soft_break(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(
            self.selection.clone(),
            &LINE_BREAK.to_string(),
            Origin::User,
            window,
            cx,
        );
    }

    fn soft_break(&mut self, _: &SoftBreak, window: &mut Window, cx: &mut Context<Self>) {
        self.insert_soft_break(window, cx);
    }

    /// Splits the block at the caret: a line break that keeps the block kind.
    pub fn split_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let caret = self.cursor_offset();
        let block = self.doc.block_at(caret);
        // Enter with an image selected adds a paragraph after it.
        if let Some(ix) = self.selected_image.take() {
            let blocks = self.doc.blocks();
            if let Some(image_block) = blocks.get(ix) {
                let at = (image_block.range.end + 1).min(self.doc.max_offset());
                self.doc.break_undo_group();
                if report(self.doc.insert(at, "\n", Origin::User)).is_some() {
                    let _ = self
                        .doc
                        .set_block_kind(at..at, BlockKind::Paragraph, Origin::User);
                    self.selection = at..at;
                    self.changed(window, cx);
                }
            }
            return;
        }
        // Enter inside a table cell stays in the cell as a soft line break.
        if block.kind == BlockKind::Table && self.selection.is_empty() {
            self.insert_soft_break(window, cx);
            return;
        }
        if self.selection.is_empty() {
            // Enter in an empty list item leaves the list.
            if block.kind.is_list() && block.text.is_empty() {
                if report(
                    self.doc
                        .set_block_kind(caret..caret, BlockKind::Paragraph, Origin::User),
                )
                .is_some()
                {
                    if block.indent > 0 {
                        let _ = self.doc.change_indent(
                            caret..caret,
                            -(block.indent as i8),
                            Origin::User,
                        );
                    }
                    self.changed(window, cx);
                }
                return;
            }
            // "***" or "---" then Enter makes a scene break.
            if block.kind == BlockKind::Paragraph && input_rules::is_scene_break_text(&block.text) {
                self.doc.break_undo_group();
                let ok = report(self.doc.delete(block.range.clone(), Origin::User)).is_some()
                    && report(self.doc.set_block_kind(
                        block.range.start..block.range.start,
                        BlockKind::SceneBreak,
                        Origin::User,
                    ))
                    .is_some();
                if ok {
                    self.selection = block.range.start..block.range.start;
                    self.edit(
                        block.range.start..block.range.start,
                        "\n",
                        Origin::User,
                        window,
                        cx,
                    );
                }
                return;
            }
        }
        self.doc.break_undo_group();
        let splits = matches!(
            block.kind,
            BlockKind::Bullet
                | BlockKind::Ordered
                | BlockKind::Task
                | BlockKind::TaskDone
                | BlockKind::Poem
                | BlockKind::Quote
        );
        let next_kind = if block.kind == BlockKind::TaskDone {
            BlockKind::Task
        } else {
            block.kind
        };
        let indent = block.indent;
        if self.edit(self.selection.clone(), "\n", Origin::User, window, cx) && splits {
            // A newline inherits inline marks but not the block kind, so carry
            // the list, poem line or quote into the new block by hand.
            let at = self.cursor_offset();
            let _ = self.doc.set_block_kind(at..at, next_kind, Origin::User);
            if indent > 0 {
                let _ = self.doc.change_indent(at..at, indent as i8, Origin::User);
            }
            self.formatting_changed(cx);
        }
    }

    fn tab(&mut self, _: &Tab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((blocks, _start, row)) = self.table_run() {
            let block = &blocks[row];
            let ranges = table_cell_ranges(&block.text);
            let cell = self.table_cell_index(block);
            if cell + 1 < ranges.len() {
                let target = block.range.start + ranges[cell + 1].start;
                self.move_to(target, window, cx);
            } else {
                // Tab in the last cell adds a row and lands in its first cell.
                self.table_add_row(window, cx);
            }
            return;
        }
        let kind = self.current_block_kind();
        if kind.is_list() {
            if report(
                self.doc
                    .change_indent(self.selection.clone(), 1, Origin::User),
            )
            .is_some()
            {
                self.changed(window, cx);
            }
        } else if kind == BlockKind::Poem {
            self.edit(self.selection.clone(), "    ", Origin::User, window, cx);
        } else {
            self.edit(self.selection.clone(), "\t", Origin::User, window, cx);
        }
    }

    fn outdent(&mut self, _: &Outdent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((blocks, _start, row)) = self.table_run() {
            let block = &blocks[row];
            let ranges = table_cell_ranges(&block.text);
            let cell = self.table_cell_index(block);
            if cell > 0 {
                let target = block.range.start + ranges[cell - 1].start;
                self.move_to(target, window, cx);
            }
            return;
        }
        if report(
            self.doc
                .change_indent(self.selection.clone(), -1, Origin::User),
        )
        .is_some()
        {
            self.changed(window, cx);
        }
    }

    fn indent(&mut self, _: &Indent, window: &mut Window, cx: &mut Context<Self>) {
        if report(
            self.doc
                .change_indent(self.selection.clone(), 1, Origin::User),
        )
        .is_some()
        {
            self.changed(window, cx);
        }
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selection.start, window, cx);
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            self.move_to(self.next_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selection.end, window, cx);
        }
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(self.selection.start, false);
        let goal = self.goal_x;
        self.move_to(target, window, cx);
        self.goal_x = goal;
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(self.selection.end, true);
        let goal = self.goal_x;
        self.move_to(target, window, cx);
        self.goal_x = goal;
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(self.cursor_offset(), false);
        let goal = self.goal_x;
        self.select_to(target, window, cx);
        self.goal_x = goal;
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(self.cursor_offset(), true);
        let goal = self.goal_x;
        self.select_to(target, window, cx);
        self.goal_x = goal;
    }

    fn word_left(&mut self, _: &WordLeft, window: &mut Window, cx: &mut Context<Self>) {
        let target = previous_word_boundary(&self.doc.text(), self.cursor_offset());
        self.move_to(target, window, cx);
    }

    fn word_right(&mut self, _: &WordRight, window: &mut Window, cx: &mut Context<Self>) {
        let target = next_word_boundary(&self.doc.text(), self.cursor_offset());
        self.move_to(target, window, cx);
    }

    fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = previous_word_boundary(&self.doc.text(), self.cursor_offset());
        self.select_to(target, window, cx);
    }

    fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = next_word_boundary(&self.doc.text(), self.cursor_offset());
        self.select_to(target, window, cx);
    }

    fn line_start(&mut self, _: &LineStart, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.line_bounds(self.cursor_offset()).start;
        self.move_to(target, window, cx);
    }

    fn line_end(&mut self, _: &LineEnd, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.line_bounds(self.cursor_offset()).end;
        self.move_to(target, window, cx);
    }

    fn select_line_start(
        &mut self,
        _: &SelectLineStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = self.line_bounds(self.cursor_offset()).start;
        self.select_to(target, window, cx);
    }

    fn select_line_end(&mut self, _: &SelectLineEnd, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.line_bounds(self.cursor_offset()).end;
        self.select_to(target, window, cx);
    }

    fn doc_start(&mut self, _: &DocStart, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn doc_end(&mut self, _: &DocEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.doc.max_offset(), window, cx);
    }

    fn select_doc_start(
        &mut self,
        _: &SelectDocStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(0, window, cx);
    }

    fn select_doc_end(&mut self, _: &SelectDocEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.doc.max_offset(), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.selection = 0..self.doc.max_offset();
        self.reversed = false;
        self.goal_x = None;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.emit(EditorEvent::SelectionChanged);
        cx.notify();
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_selection(cx);
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        self.cut_selection(window, cx);
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_clipboard(window, cx);
    }

    fn undo_action(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        self.undo(window, cx);
    }

    fn redo_action(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        self.redo(window, cx);
    }

    fn bold(&mut self, _: &ToggleBold, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(MarkKey::Bold, window, cx);
    }

    fn italic(&mut self, _: &ToggleItalic, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(MarkKey::Italic, window, cx);
    }

    fn underline(&mut self, _: &ToggleUnderline, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(MarkKey::Underline, window, cx);
    }

    fn strike(&mut self, _: &ToggleStrike, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(MarkKey::Strike, window, cx);
    }

    fn code(&mut self, _: &ToggleCode, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(MarkKey::Code, window, cx);
    }

    fn set_link(&mut self, _: &SetLink, window: &mut Window, cx: &mut Context<Self>) {
        self.set_link_from_selection(window, cx);
    }

    fn horizontal_rule(
        &mut self,
        _: &InsertHorizontalRule,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.insert_horizontal_rule(window, cx);
    }

    fn insert_table_action(
        &mut self,
        _: &InsertTable,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.insert_table(window, cx);
    }

    fn insert_diagram_action(
        &mut self,
        _: &InsertDiagram,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick_diagram(window, cx);
    }

    fn paragraph(&mut self, _: &Paragraph, window: &mut Window, cx: &mut Context<Self>) {
        self.set_block_kind(BlockKind::Paragraph, window, cx);
    }

    fn heading1(&mut self, _: &Heading1, window: &mut Window, cx: &mut Context<Self>) {
        self.set_block_kind(BlockKind::Heading1, window, cx);
    }

    fn heading2(&mut self, _: &Heading2, window: &mut Window, cx: &mut Context<Self>) {
        self.set_block_kind(BlockKind::Heading2, window, cx);
    }

    fn heading3(&mut self, _: &Heading3, window: &mut Window, cx: &mut Context<Self>) {
        self.set_block_kind(BlockKind::Heading3, window, cx);
    }

    fn quote(&mut self, _: &Quote, window: &mut Window, cx: &mut Context<Self>) {
        self.set_block_kind(BlockKind::Quote, window, cx);
    }

    fn bullet_list(&mut self, _: &BulletList, window: &mut Window, cx: &mut Context<Self>) {
        self.set_block_kind(BlockKind::Bullet, window, cx);
    }

    fn ordered_list(&mut self, _: &OrderedList, window: &mut Window, cx: &mut Context<Self>) {
        self.set_block_kind(BlockKind::Ordered, window, cx);
    }

    fn task_list(&mut self, _: &TaskList, window: &mut Window, cx: &mut Context<Self>) {
        self.set_block_kind(BlockKind::Task, window, cx);
    }

    fn toggle_task(&mut self, _: &ToggleTaskDone, window: &mut Window, cx: &mut Context<Self>) {
        let kind = match self.current_block_kind() {
            BlockKind::Task => BlockKind::TaskDone,
            BlockKind::TaskDone => BlockKind::Task,
            _ => return,
        };
        let range = self.selection.clone();
        if report(self.doc.set_block_kind(range, kind, Origin::User)).is_some() {
            self.changed(window, cx);
        }
    }

    fn poem(&mut self, _: &PoemLines, window: &mut Window, cx: &mut Context<Self>) {
        self.set_block_kind(BlockKind::Poem, window, cx);
    }

    fn scene_break(&mut self, _: &InsertSceneBreak, window: &mut Window, cx: &mut Context<Self>) {
        let caret = self.cursor_offset();
        let block = self.doc.block_at(caret);
        self.doc.break_undo_group();
        let at = block.range.end;
        if report(self.doc.insert(at, "\n", Origin::User)).is_some()
            && report(
                self.doc
                    .set_block_kind(at + 1..at + 1, BlockKind::SceneBreak, Origin::User),
            )
            .is_some()
        {
            let after = (at + 1).min(self.doc.max_offset());
            if report(self.doc.insert(after, "\n", Origin::User)).is_some() {
                let next = (after + 1).min(self.doc.max_offset());
                let _ = self
                    .doc
                    .set_block_kind(next..next, BlockKind::Paragraph, Origin::User);
                self.selection = next..next;
            }
            self.changed(window, cx);
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn show_context_menu(&mut self, _: &ShowContextMenu, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(at) = self.menu_anchor() {
            cx.emit(EditorEvent::ContextMenu { at });
            cx.notify();
        }
    }

    fn menu_anchor(&self) -> Option<Point<Pixels>> {
        if !self.selection.is_empty()
            && let Some(bounds) = self.selection_bounds(&self.selection)
        {
            return Some(bounds.origin);
        }
        let layout = self.layout.as_ref()?;
        let bounds = self.bounds?;
        let (point, _) = layout.point_for_offset(self.cursor_offset())?;
        Some(bounds.origin + point)
    }

    /// Content coordinates for the table bar: just above the table's first row
    /// and aligned with the text column.
    fn table_bar_anchor(&self) -> Option<(Pixels, Pixels)> {
        let (_blocks, start, _row) = self.table_run()?;
        let layout = self.layout.as_ref()?;
        let block = layout.blocks.get(start)?;
        Some(((block.top - px(26.)).max(px(0.)), layout.column_left))
    }

    /// A compact bar for table structure, shown above the table while the caret
    /// is inside it. It lives in the scroll content, so it scrolls with the table.
    fn table_bar(&self, top: Pixels, left: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.style.theme.clone();
        let columns = self
            .table_run()
            .map(|(blocks, start, _row)| {
                let mut end = start;
                while end + 1 < blocks.len() && blocks[end + 1].kind == BlockKind::Table {
                    end += 1;
                }
                Self::table_columns(&blocks, start, end)
            })
            .unwrap_or(1);
        div()
            .id("editor-table-bar")
            .absolute()
            .top(top)
            .left(left)
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(3.))
            .rounded(px(8.))
            .border_1()
            .border_color(theme.quote_bar)
            .bg(theme.code_background)
            .occlude()
            .child(table_button(
                "table-add-row",
                "Add row",
                true,
                &theme,
                cx,
                ChapterEditor::table_add_row,
            ))
            .child(table_button(
                "table-add-column",
                "Add column",
                columns < 4,
                &theme,
                cx,
                ChapterEditor::table_add_column,
            ))
            .child(table_button(
                "table-delete-row",
                "Delete row",
                true,
                &theme,
                cx,
                ChapterEditor::table_delete_row,
            ))
            .child(table_button(
                "table-delete-column",
                "Delete column",
                true,
                &theme,
                cx,
                ChapterEditor::table_delete_column,
            ))
            .child(table_button(
                "table-header",
                "Header row",
                true,
                &theme,
                cx,
                ChapterEditor::table_toggle_header,
            ))
            .child(table_button(
                "table-delete",
                "Delete table",
                true,
                &theme,
                cx,
                ChapterEditor::table_delete,
            ))
            .into_any_element()
    }

    /// Layout boxes (index, top, left, width, height) for diagram blocks whose
    /// file is gone, in scroll-content coordinates.
    fn missing_image_boxes(&self) -> Vec<(usize, Pixels, Pixels, Pixels, Pixels)> {
        let Some(layout) = self.layout.as_ref() else {
            return Vec::new();
        };
        layout
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(ix, block)| {
                if block.kind != BlockKind::Diagram {
                    return None;
                }
                let path = block.image.as_ref()?;
                if std::fs::metadata(self.image_path(path)).is_ok() {
                    return None;
                }
                let height = block.image_height.unwrap_or(px(160.));
                let width = (block.column_width - block.metrics.inset).max(px(60.));
                Some((ix, block.top, block.origin.x, width, height))
            })
            .collect()
    }

    fn missing_image_overlay(
        &self,
        index: usize,
        top: Pixels,
        left: Pixels,
        width: Pixels,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.style.theme.clone();
        div()
            .absolute()
            .top(top)
            .left(left)
            .w(width)
            .h(height)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .rounded(px(6.))
            .bg(theme.code_background)
            .border_1()
            .border_color(theme.quote_bar)
            // Keep clicks on Replace/Remove from also reaching the editor.
            .occlude()
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(theme.muted)
                    .child("Image not found"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(overlay_button(
                        ("image-replace", index),
                        "Replace",
                        &theme,
                        cx,
                        move |editor, window, cx| editor.replace_image_at(index, window, cx),
                    ))
                    .child(overlay_button(
                        ("image-remove", index),
                        "Remove",
                        &theme,
                        cx,
                        move |editor, window, cx| editor.remove_image_at(index, window, cx),
                    )),
            )
            .into_any_element()
    }

    // -------------------------------------------------------------- mouse

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        self.start_blinking(cx);
        // Clicking a picture selects the image object rather than placing the
        // caret in its caption.
        if let Some(ix) = self.image_at_point(event.position) {
            self.selected_image = Some(ix);
            if let Some(block) = self.doc.blocks().get(ix) {
                self.selection = block.range.start..block.range.start;
            }
            self.reversed = false;
            self.goal_x = None;
            window.notify_text_selection_changed(&self.focus_handle);
            cx.emit(EditorEvent::SelectionChanged);
            cx.notify();
            return;
        }
        self.selected_image = None;
        let offset = self.offset_for_window_point(event.position);
        if event.modifiers.platform
            && let Some(url) = self
                .doc
                .marks_at((offset + 1).min(self.doc.max_offset()))
                .link
        {
            cx.open_url(&url);
            self.blink_on = true;
            cx.notify();
            return;
        }
        self.goal_x = None;
        match event.click_count {
            2 => {
                let text = self.doc.text();
                let start = previous_word_boundary(&text, offset + 1).min(offset);
                let end = next_word_boundary(&text, offset).min(self.doc.max_offset());
                self.selection = start..end.max(start);
                self.reversed = false;
                cx.notify();
            }
            3 => {
                let block = self.doc.block_at(offset);
                self.selection = block.range.clone();
                self.reversed = false;
                cx.notify();
            }
            _ => {
                self.selecting = true;
                if event.modifiers.shift {
                    self.select_to(offset, window, cx);
                } else {
                    self.move_to(offset, window, cx);
                }
            }
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn on_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        self.start_blinking(cx);
        let offset = self.offset_for_window_point(event.position);
        let in_selection = !self.selection.is_empty()
            && offset >= self.selection.start
            && offset <= self.selection.end;
        if !in_selection {
            // A right-click outside the selection places the caret. The menu
            // still opens, but with only the actions that work without a
            // selection (Ask question).
            self.move_to(offset, window, cx);
        }
        cx.emit(EditorEvent::ContextMenu { at: event.position });
        cx.notify();
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selecting {
            let offset = self.offset_for_window_point(event.position);
            self.select_to(offset, window, cx);
        }
    }

    // ------------------------------------------------------ utf16 helpers

    fn to_utf16(&self, offset: usize) -> usize {
        let text = self.doc.text();
        text[..offset.min(text.len())].encode_utf16().count()
    }

    fn from_utf16(&self, offset: usize) -> usize {
        let text = self.doc.text();
        let mut utf16 = 0;
        for (ix, ch) in text.char_indices() {
            if utf16 >= offset {
                return ix;
            }
            utf16 += ch.len_utf16();
        }
        text.len()
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.to_utf16(range.start)..self.to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.from_utf16(range.start)..self.from_utf16(range.end)
    }
}

impl EntityInputHandler for ChapterEditor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.doc.slice(range))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selection),
            reversed: self.reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        self.layout = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked.clone())
            .unwrap_or(self.selection.clone());
        let was_composing = self.marked.take().is_some();
        if was_composing {
            self.edit(range, text, Origin::User, window, cx);
        } else {
            self.type_text(range, text, window, cx);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked.clone())
            .unwrap_or(self.selection.clone());
        let max = self.doc.max_offset();
        let range = range.start.min(max)..range.end.min(max);
        let Some(end) = report(self.doc.replace(range.clone(), new_text, Origin::User)) else {
            return;
        };
        self.marked = (!new_text.is_empty()).then(|| range.start..end);
        let start_utf16 = self.to_utf16(range.start);
        let len_utf16 = new_text.encode_utf16().count();
        self.selection = new_selected_range_utf16
            .map(|sel| {
                self.range_from_utf16(
                    &(start_utf16 + sel.start.min(len_utf16)..start_utf16 + sel.end.min(len_utf16)),
                )
            })
            .unwrap_or(end..end);
        self.reversed = false;
        self.layout = None;
        self.changed(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        let (start, lh) = layout.point_for_offset(range.start)?;
        let (end, _) = layout.point_for_offset(range.end)?;
        let width = if end.y == start.y {
            (end.x - start.x).max(px(2.))
        } else {
            px(2.)
        };
        Some(Bounds::new(
            element_bounds.origin + start,
            gpui::size(width, lh),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let offset = self.offset_for_window_point(point);
        Some(self.to_utf16(offset))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.range_from_utf16(&range_utf16);
        let max = self.doc.max_offset();
        self.selection = range.start.min(max)..range.end.min(max);
        self.reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.to_utf16(self.doc.max_offset()))
    }
}

impl Render for ChapterEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let background = self.style.theme.background;
        let mut content = div().relative().w_full().child(DocumentElement {
            editor: cx.entity(),
        });
        for (index, top, left, width, height) in self.missing_image_boxes() {
            content =
                content.child(self.missing_image_overlay(index, top, left, width, height, cx));
        }
        if let Some((top, left)) = self.table_bar_anchor() {
            content = content.child(self.table_bar(top, left, cx));
        }
        let editor = div()
            .id("nugget-chapter-editor")
            .key_context("ChapterEditor")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .bg(background)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::delete_to_line_start))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::soft_break))
            .on_action(cx.listener(Self::tab))
            .on_action(cx.listener(Self::indent))
            .on_action(cx.listener(Self::outdent))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::line_start))
            .on_action(cx.listener(Self::line_end))
            .on_action(cx.listener(Self::select_line_start))
            .on_action(cx.listener(Self::select_line_end))
            .on_action(cx.listener(Self::doc_start))
            .on_action(cx.listener(Self::doc_end))
            .on_action(cx.listener(Self::select_doc_start))
            .on_action(cx.listener(Self::select_doc_end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::undo_action))
            .on_action(cx.listener(Self::redo_action))
            .on_action(cx.listener(Self::bold))
            .on_action(cx.listener(Self::italic))
            .on_action(cx.listener(Self::underline))
            .on_action(cx.listener(Self::strike))
            .on_action(cx.listener(Self::code))
            .on_action(cx.listener(Self::set_link))
            .on_action(cx.listener(Self::horizontal_rule))
            .on_action(cx.listener(Self::insert_table_action))
            .on_action(cx.listener(Self::insert_diagram_action))
            .on_action(cx.listener(Self::paragraph))
            .on_action(cx.listener(Self::heading1))
            .on_action(cx.listener(Self::heading2))
            .on_action(cx.listener(Self::heading3))
            .on_action(cx.listener(Self::quote))
            .on_action(cx.listener(Self::bullet_list))
            .on_action(cx.listener(Self::ordered_list))
            .on_action(cx.listener(Self::task_list))
            .on_action(cx.listener(Self::toggle_task))
            .on_action(cx.listener(Self::poem))
            .on_action(cx.listener(Self::scene_break))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::show_context_menu))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(content);
        let mut root = div().relative().size_full().child(editor);
        // A short fade at the top of the scroll area so a clipped first line
        // reads as a scroll edge rather than broken text. It is painted, not
        // interactive, so clicks still reach the document.
        let mut clear = background;
        clear.a = 0.0;
        root = root.child(div().absolute().top_0().left_0().right_0().h(px(12.)).bg(
            linear_gradient(
                180.0,
                linear_color_stop(background, 0.0),
                linear_color_stop(clear, 1.0),
            ),
        ));
        root
    }
}

/// FNV-1a hash of image bytes, for a stable content-based file name.
fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn table_button(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    theme: &EditorTheme,
    cx: &mut Context<ChapterEditor>,
    action: fn(&mut ChapterEditor, &mut Window, &mut Context<ChapterEditor>),
) -> AnyElement {
    let mut button = div()
        .id(id)
        .px(px(7.))
        .py(px(3.))
        .rounded(px(5.))
        .text_size(px(11.));
    if enabled {
        button = button
            .text_color(theme.text)
            .cursor_pointer()
            .hover(|this| this.bg(theme.background))
            .on_click(cx.listener(move |editor, _, window, cx| {
                action(editor, window, cx);
                editor.focus(window, cx);
            }));
    } else {
        let mut faint = theme.muted;
        faint.a *= 0.6;
        button = button.text_color(faint);
    }
    button.child(label).into_any_element()
}

fn overlay_button(
    id: (&'static str, usize),
    label: &'static str,
    theme: &EditorTheme,
    cx: &mut Context<ChapterEditor>,
    action: impl Fn(&mut ChapterEditor, &mut Window, &mut Context<ChapterEditor>) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .px(px(9.))
        .py(px(4.))
        .rounded(px(6.))
        .border_1()
        .border_color(theme.quote_bar)
        .bg(theme.background)
        .text_size(px(11.5))
        .text_color(theme.text)
        .cursor_pointer()
        .hover(move |this| this.bg(theme.code_background))
        .on_click(cx.listener(move |editor, _, window, cx| {
            action(editor, window, cx);
        }))
        .child(label)
        .into_any_element()
}

/// The kind a block-conversion action should apply to every touched block.
/// Clicking the kind they all already have converts them back to paragraphs;
/// clicking Paragraph on paragraphs is a no-op. Images are never converted.
fn conversion_target(kinds: &[BlockKind], kind: BlockKind) -> Option<BlockKind> {
    if kinds.is_empty() || kinds.contains(&BlockKind::Diagram) {
        return None;
    }
    let all_chosen = kinds.iter().all(|current| *current == kind);
    let target = if all_chosen {
        BlockKind::Paragraph
    } else {
        kind
    };
    if target == BlockKind::Paragraph && kinds.iter().all(|k| *k == BlockKind::Paragraph) {
        return None;
    }
    Some(target)
}

/// Logs a rejected edit instead of failing; the document stays unchanged.
fn report<T>(result: Result<T, DocError>) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(err) => {
            tracing::warn!("edit rejected: {err}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_toggles_all_selected_blocks() {
        use BlockKind::*;
        assert_eq!(conversion_target(&[Paragraph, Paragraph], Paragraph), None);
        assert_eq!(
            conversion_target(&[Paragraph, Paragraph], Ordered),
            Some(Ordered)
        );
        assert_eq!(
            conversion_target(&[Ordered, Ordered], Ordered),
            Some(Paragraph)
        );
        // A mixed selection always moves to the chosen kind.
        assert_eq!(conversion_target(&[Paragraph, Quote], Quote), Some(Quote));
        assert_eq!(conversion_target(&[Diagram], Paragraph), None);
        assert_eq!(conversion_target(&[], Paragraph), None);
    }

    #[test]
    fn table_columns_are_counted_from_tabs() {
        fn row(text: &str) -> Block {
            Block {
                kind: BlockKind::Table,
                indent: 0,
                text: text.into(),
                spans: Vec::new(),
                range: 0..text.len(),
                image: None,
            }
        }
        let blocks = vec![row("a\tb"), row("a\tb\tc"), row("a")];
        assert_eq!(ChapterEditor::table_columns(&blocks, 0, 2), 3);
        let four = vec![row("a\tb\tc\td")];
        assert_eq!(ChapterEditor::table_columns(&four, 0, 0), 4);
        assert!(ChapterEditor::table_columns(&four, 0, 0) >= 4);
    }
}
