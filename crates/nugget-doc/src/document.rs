use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use loro::{
    ExpandType, ExportMode, LoroDoc, LoroText, LoroValue, StyleConfig, StyleConfigMap, TextDelta,
    UndoManager,
};

use crate::schema::{
    BLOCK_KEY, Block, BlockKind, IMAGE_KEY, INDENT_KEY, MarkKey, Marks, Span,
    block_index_for_offset, block_indices_for_range,
};
use crate::words::count_words;

/// One block for [`ChapterDoc::from_blocks`]: kind, indent, text runs with
/// their marks, and an optional image path for diagram blocks.
pub type BlockSpec = (BlockKind, u8, Vec<(String, Marks)>, Option<String>);

const TEXT_ID: &str = "body";
/// Typing with pauses shorter than this is grouped into one undo step.
const UNDO_GROUP_IDLE: Duration = Duration::from_millis(800);
const MAX_INDENT: u8 = 6;

/// Where an edit came from. Stored as the Loro commit origin so the AI-use
/// log and history views can tell user edits from AI-applied ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    User,
    Paste,
    Ai,
    Import,
    FindReplace,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::User => "nugget:user",
            Origin::Paste => "nugget:paste",
            Origin::Ai => "nugget:ai",
            Origin::Import => "nugget:import",
            Origin::FindReplace => "nugget:find",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DocError {
    #[error("document storage error: {0}")]
    Storage(String),
    #[error("offset {offset} is outside the chapter (length {len})")]
    OutOfRange { offset: usize, len: usize },
    #[error("offset {0} is not on a character boundary")]
    NotCharBoundary(usize),
}

impl From<loro::LoroError> for DocError {
    fn from(err: loro::LoroError) -> Self {
        DocError::Storage(err.to_string())
    }
}

/// A cheap, immutable view of the chapter at one version.
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// Flat text: blocks separated by `\n`, always ending in `\n`.
    pub text: String,
    pub blocks: Vec<Block>,
    pub version: u64,
}

/// One chapter's document.
pub struct ChapterDoc {
    doc: LoroDoc,
    text: LoroText,
    undo: UndoManager,
    /// Typing is grouped into undo steps by us, not by Loro's timer, so a
    /// caret jump or a formatting change always starts a fresh step.
    group_open: bool,
    /// A multi-commit undo step opened by [`ChapterDoc::start_undo_step`].
    step_open: bool,
    last_edit: Option<Instant>,
    version: Cell<u64>,
    cache: RefCell<Option<Rc<Snapshot>>>,
}

impl std::fmt::Debug for ChapterDoc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChapterDoc")
            .field("version", &self.version.get())
            .field("len", &self.len())
            .finish()
    }
}

impl Default for ChapterDoc {
    fn default() -> Self {
        Self::new()
    }
}

impl ChapterDoc {
    /// An empty chapter: one empty paragraph.
    pub fn new() -> Self {
        let doc = LoroDoc::new();
        configure_styles(&doc);
        let text = doc.get_text(TEXT_ID);
        // A fresh text container cannot fail to accept an insert at 0.
        let _ = text.insert(0, "\n");
        doc.commit();
        Self::wrap(doc, text)
    }

    /// Loads a chapter saved with [`ChapterDoc::export_snapshot`].
    pub fn from_snapshot(bytes: &[u8]) -> Result<Self, DocError> {
        let doc = LoroDoc::from_snapshot(bytes)?;
        configure_styles(&doc);
        let text = doc.get_text(TEXT_ID);
        if !text.to_string().ends_with('\n') {
            text.insert_utf8(text.len_utf8(), "\n")?;
            doc.commit();
        }
        Ok(Self::wrap(doc, text))
    }

    fn wrap(doc: LoroDoc, text: LoroText) -> Self {
        let mut undo = UndoManager::new(&doc);
        undo.set_merge_interval(0);
        undo.set_max_undo_steps(2_000);
        Self {
            doc,
            text,
            undo,
            group_open: false,
            step_open: false,
            last_edit: None,
            version: Cell::new(1),
            cache: RefCell::new(None),
        }
    }

    /// Full history plus state, for saving to disk.
    pub fn export_snapshot(&self) -> Result<Vec<u8>, DocError> {
        self.doc
            .export(ExportMode::Snapshot)
            .map_err(|e| DocError::Storage(e.to_string()))
    }

    /// The underlying Loro document, for sync and version history.
    pub fn loro(&self) -> &LoroDoc {
        &self.doc
    }

    // ---------------------------------------------------------------- reading

    /// Increments on every change; use it to key layout caches.
    pub fn version(&self) -> u64 {
        self.version.get()
    }

    /// The current text and blocks. Cached until the next edit.
    pub fn snapshot(&self) -> Rc<Snapshot> {
        if let Some(snap) = self.cache.borrow().as_ref() {
            return snap.clone();
        }
        let snap = Rc::new(self.build_snapshot());
        *self.cache.borrow_mut() = Some(snap.clone());
        snap
    }

    /// Flat text of the chapter, ending with `\n`.
    pub fn text(&self) -> String {
        self.snapshot().text.clone()
    }

    /// Length in bytes, including the final newline.
    pub fn len(&self) -> usize {
        self.text.len_utf8()
    }

    /// True when the chapter holds a single empty paragraph.
    pub fn is_empty(&self) -> bool {
        self.len() <= 1
    }

    /// The last offset where the caret may sit (just before the final newline).
    pub fn max_offset(&self) -> usize {
        self.len().saturating_sub(1)
    }

    pub fn blocks(&self) -> Vec<Block> {
        self.snapshot().blocks.clone()
    }

    pub fn block_count(&self) -> usize {
        self.snapshot().blocks.len()
    }

    /// Index of the block containing `offset` (a caret at the end of a block
    /// belongs to that block).
    pub fn block_index_at(&self, offset: usize) -> usize {
        let snap = self.snapshot();
        block_index_for_offset(&snap.blocks, offset)
    }

    /// Indices of every block `range` touches, using the shared rule.
    pub fn touched_block_indices(&self, range: Range<usize>) -> Vec<usize> {
        let snap = self.snapshot();
        block_indices_for_range(&snap.blocks, &range).collect()
    }

    /// Kinds of every block `range` touches, in document order.
    pub fn touched_block_kinds(&self, range: Range<usize>) -> Vec<BlockKind> {
        let snap = self.snapshot();
        block_indices_for_range(&snap.blocks, &range)
            .filter_map(|ix| snap.blocks.get(ix).map(|block| block.kind))
            .collect()
    }

    pub fn block_at(&self, offset: usize) -> Block {
        let snap = self.snapshot();
        snap.blocks[block_index_for_offset(&snap.blocks, offset)].clone()
    }

    /// Marks that typing at `offset` would continue.
    pub fn marks_at(&self, offset: usize) -> Marks {
        let snap = self.snapshot();
        let block = &snap.blocks[block_index_for_offset(&snap.blocks, offset)];
        block.marks_at(offset - block.range.start)
    }

    /// True when every character in `range` (newlines aside) carries `key`.
    pub fn range_has_mark(&self, range: Range<usize>, key: MarkKey) -> bool {
        if range.is_empty() {
            return self.marks_at(range.start).has(key);
        }
        let snap = self.snapshot();
        let mut saw_text = false;
        for block in &snap.blocks {
            for span in &block.spans {
                let abs = block.range.start + span.range.start..block.range.start + span.range.end;
                if abs.end <= range.start || abs.start >= range.end {
                    continue;
                }
                saw_text = true;
                if !span.marks.has(key) {
                    return false;
                }
            }
        }
        saw_text
    }

    pub fn word_count(&self) -> usize {
        count_words(&self.snapshot().text)
    }

    pub fn slice(&self, range: Range<usize>) -> String {
        let snap = self.snapshot();
        let end = range.end.min(snap.text.len());
        let start = range.start.min(end);
        snap.text[start..end].to_string()
    }

    // ---------------------------------------------------------------- editing

    /// Inserts `text` at `offset`. Newlines split blocks. Returns the offset
    /// just after the inserted text.
    pub fn insert(&mut self, offset: usize, text: &str, origin: Origin) -> Result<usize, DocError> {
        self.begin_edit(origin == Origin::User && !text.contains('\n'));
        let end = self.insert_raw(offset, text)?;
        self.commit(origin);
        Ok(end)
    }

    /// Deletes `range`. Merging blocks keeps the first block's kind.
    pub fn delete(&mut self, range: Range<usize>, origin: Origin) -> Result<(), DocError> {
        self.begin_edit(origin == Origin::User);
        self.delete_raw(range)?;
        self.commit(origin);
        Ok(())
    }

    /// Replaces `range` with `text` as one undoable step. Returns the offset
    /// after the inserted text.
    pub fn replace(
        &mut self,
        range: Range<usize>,
        text: &str,
        origin: Origin,
    ) -> Result<usize, DocError> {
        let start = range.start;
        self.begin_edit(origin == Origin::User && !text.contains('\n'));
        self.delete_raw(range)?;
        let end = self.insert_raw(start, text)?;
        self.commit(origin);
        Ok(end)
    }

    /// Applies several non-overlapping replacements as one undo step.
    pub fn replace_many(
        &mut self,
        mut edits: Vec<(Range<usize>, String)>,
        origin: Origin,
    ) -> Result<(), DocError> {
        self.begin_edit(false);
        edits.sort_by_key(|(range, _)| range.start);
        for (range, text) in edits.into_iter().rev() {
            self.delete_raw(range.clone())?;
            self.insert_raw(range.start, &text)?;
        }
        self.commit(origin);
        Ok(())
    }

    /// Sets the kind of every block that `range` touches.
    pub fn set_block_kind(
        &mut self,
        range: Range<usize>,
        kind: BlockKind,
        origin: Origin,
    ) -> Result<(), DocError> {
        self.begin_edit(false);
        let indices = self.block_indices_touching(range);
        for ix in indices {
            self.set_block_attrs_raw(ix, Some(kind), None)?;
        }
        self.commit(origin);
        Ok(())
    }

    /// Changes the indent of every block `range` touches by `delta` levels.
    pub fn change_indent(
        &mut self,
        range: Range<usize>,
        delta: i8,
        origin: Origin,
    ) -> Result<(), DocError> {
        self.begin_edit(false);
        let snap = self.snapshot();
        let indices = self.block_indices_touching(range);
        for ix in indices {
            let current = snap.blocks[ix].indent as i16;
            let next = (current + delta as i16).clamp(0, MAX_INDENT as i16) as u8;
            self.set_block_attrs_raw(ix, None, Some(next))?;
        }
        self.commit(origin);
        Ok(())
    }

    /// Removes every empty paragraph in one undo step, always leaving at
    /// least one block. Non-paragraph empty blocks (list items, poem gaps)
    /// are left alone.
    pub fn remove_empty_paragraphs(&mut self, origin: Origin) -> Result<bool, DocError> {
        let snap = self.snapshot();
        if snap.blocks.len() <= 1 {
            return Ok(false);
        }
        let all_empty = snap
            .blocks
            .iter()
            .all(|b| b.kind == BlockKind::Paragraph && b.text.trim().is_empty());
        let last = snap.blocks.len() - 1;
        let mut ranges = Vec::new();
        for (ix, block) in snap.blocks.iter().enumerate() {
            if block.kind != BlockKind::Paragraph || !block.text.trim().is_empty() {
                continue;
            }
            // Keep one block when the chapter is entirely empty.
            if all_empty && ix == 0 {
                continue;
            }
            if ix == last {
                // The last block has no following newline; fold it into the
                // block above by deleting the newline before it.
                if block.range.start > 0 {
                    ranges.push(block.range.start - 1..block.range.end);
                }
            } else {
                ranges.push(block.range.start..(block.range.end + 1).min(snap.text.len()));
            }
        }
        if ranges.is_empty() {
            return Ok(false);
        }
        self.begin_edit(false);
        for range in ranges.into_iter().rev() {
            self.delete_raw(range)?;
        }
        self.commit(origin);
        Ok(true)
    }

    /// Rewrites legacy pipe-delimited table rows to tab separators.
    /// Runs once when a chapter opens; same-byte separators keep offsets stable.
    pub fn migrate_pipe_tables(&mut self) -> Result<bool, DocError> {
        let snap = self.snapshot();
        let mut edits = Vec::new();
        for block in &snap.blocks {
            if block.kind == BlockKind::Table && block.text.contains('|') {
                edits.push((block.range.clone(), block.text.replace('|', "\t")));
            }
        }
        if edits.is_empty() {
            return Ok(false);
        }
        self.begin_edit(false);
        for (range, text) in edits.into_iter().rev() {
            self.delete_raw(range.clone())?;
            self.insert_raw(range.start, &text)?;
        }
        self.commit(Origin::Import);
        Ok(true)
    }

    /// Turns `key` on for `range`, or off if the whole range already has it.
    /// Returns whether the mark is now on.
    pub fn toggle_mark(
        &mut self,
        range: Range<usize>,
        key: MarkKey,
        origin: Origin,
    ) -> Result<bool, DocError> {
        if range.is_empty() || key.is_value_mark() {
            return Ok(false);
        }
        self.begin_edit(false);
        let on = !self.range_has_mark(range.clone(), key);
        self.set_mark_raw(range, key, on.then_some(LoroValue::Bool(true)))?;
        self.commit(origin);
        Ok(on)
    }

    /// Sets or clears a link on `range`.
    pub fn set_link(
        &mut self,
        range: Range<usize>,
        url: Option<&str>,
        origin: Origin,
    ) -> Result<(), DocError> {
        if range.is_empty() {
            return Ok(());
        }
        self.begin_edit(false);
        self.set_mark_raw(range, MarkKey::Link, url.map(LoroValue::from))?;
        self.commit(origin);
        Ok(())
    }

    /// Sets or clears a reference id (codex entry or research source) on
    /// `range`. Other value marks are ignored.
    pub fn set_reference(
        &mut self,
        range: Range<usize>,
        key: MarkKey,
        id: Option<&str>,
        origin: Origin,
    ) -> Result<(), DocError> {
        if range.is_empty() || !matches!(key, MarkKey::CodexRef | MarkKey::CiteRef) {
            return Ok(());
        }
        self.begin_edit(false);
        self.set_mark_raw(range, key, id.map(LoroValue::from))?;
        self.commit(origin);
        Ok(())
    }

    /// Sets or clears the image path on every block `range` touches.
    pub fn set_block_image(
        &mut self,
        range: Range<usize>,
        path: Option<&str>,
        origin: Origin,
    ) -> Result<(), DocError> {
        self.begin_edit(false);
        let indices = self.block_indices_touching(range);
        let ends: Vec<usize> = {
            let snapshot = self.snapshot();
            indices
                .into_iter()
                .filter_map(|ix| snapshot.blocks.get(ix).map(|block| block.range.end))
                .collect()
        };
        for end in ends {
            self.set_newline_image(end, path)?;
        }
        self.commit(origin);
        Ok(())
    }

    /// Removes every inline mark from `range`.
    pub fn clear_marks(&mut self, range: Range<usize>, origin: Origin) -> Result<(), DocError> {
        if range.is_empty() {
            return Ok(());
        }
        self.begin_edit(false);
        for key in MarkKey::ALL {
            self.set_mark_raw(range.clone(), key, None)?;
        }
        self.commit(origin);
        Ok(())
    }

    // ------------------------------------------------------------------- undo

    pub fn can_undo(&self) -> bool {
        self.undo.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.undo.can_redo()
    }

    pub fn undo(&mut self) -> Result<bool, DocError> {
        self.break_undo_group();
        let done = self.undo.undo()?;
        self.invalidate();
        Ok(done)
    }

    pub fn redo(&mut self) -> Result<bool, DocError> {
        self.break_undo_group();
        let done = self.undo.redo()?;
        self.invalidate();
        Ok(done)
    }

    /// Ends the current undo group, so the next edit starts a new step
    /// (call it when the caret jumps, or before an AI edit).
    pub fn break_undo_group(&mut self) {
        if self.step_open {
            self.undo.group_end();
            self.step_open = false;
        }
        if self.group_open {
            self.undo.group_end();
            self.group_open = false;
        }
        self.last_edit = None;
    }

    /// Opens one undo step that spans several commits (an insert followed by
    /// its link or reference mark). Close it with [`ChapterDoc::end_undo_step`].
    pub fn start_undo_step(&mut self) {
        self.break_undo_group();
        if self.undo.group_start().is_ok() {
            self.step_open = true;
        }
    }

    pub fn end_undo_step(&mut self) {
        if self.step_open {
            self.undo.group_end();
            self.step_open = false;
        }
        self.last_edit = None;
    }

    /// Builds a chapter from blocks in one step, with no undo history.
    /// Used by importers.
    pub fn from_blocks(blocks: &[BlockSpec]) -> Result<Self, DocError> {
        let doc = LoroDoc::new();
        configure_styles(&doc);
        let text = doc.get_text(TEXT_ID);
        let mut source = if blocks.is_empty() {
            vec![(BlockKind::Paragraph, 0, Vec::new(), None)]
        } else {
            blocks.to_vec()
        };
        // Insert all text first, then apply marks, so expanding marks can't
        // spill onto the runs that follow them.
        let mut flat = String::new();
        let mut inline: Vec<(Range<usize>, Marks)> = Vec::new();
        let mut newlines: Vec<(usize, BlockKind, u8, Option<String>)> = Vec::new();
        for (kind, indent, runs, image) in source.drain(..) {
            for (run, marks) in runs {
                let run = run.replace(['\n', '\r'], " ");
                if run.is_empty() {
                    continue;
                }
                let start = flat.len();
                flat.push_str(&run);
                if !marks.is_plain() {
                    inline.push((start..flat.len(), marks));
                }
            }
            newlines.push((flat.len(), kind, indent, image));
            flat.push('\n');
        }
        text.insert_utf8(0, &flat)?;
        for (range, marks) in inline {
            for key in MarkKey::ALL {
                if !marks.has(key) {
                    continue;
                }
                let value = match key {
                    MarkKey::Link => marks.link.clone().map(LoroValue::from),
                    MarkKey::CodexRef => marks.codex_ref.clone().map(LoroValue::from),
                    MarkKey::CiteRef => marks.cite_ref.clone().map(LoroValue::from),
                    _ => None,
                }
                .unwrap_or(LoroValue::Bool(true));
                text.mark_utf8(range.clone(), key.as_str(), value)?;
            }
        }
        for (pos, kind, indent, image) in newlines {
            if kind != BlockKind::Paragraph {
                text.mark_utf8(pos..pos + 1, BLOCK_KEY, kind.as_str())?;
            }
            if indent > 0 {
                text.mark_utf8(pos..pos + 1, INDENT_KEY, indent as i64)?;
            }
            if let Some(path) = image.filter(|path| !path.is_empty()) {
                text.mark_utf8(pos..pos + 1, IMAGE_KEY, path)?;
            }
        }
        doc.set_next_commit_origin(Origin::Import.as_str());
        doc.commit();
        Ok(Self::wrap(doc, text))
    }

    // --------------------------------------------------------------- internal

    /// Decides whether this edit joins the current undo step. Plain typing
    /// joins while the pauses stay short; everything else is its own step.
    fn begin_edit(&mut self, coalesce: bool) {
        if self.step_open {
            self.last_edit = None;
            return;
        }
        let now = Instant::now();
        let idle = self
            .last_edit
            .is_none_or(|last| now.duration_since(last) > UNDO_GROUP_IDLE);
        if self.group_open && (!coalesce || idle) {
            self.undo.group_end();
            self.group_open = false;
        }
        if coalesce && !self.group_open && self.undo.group_start().is_ok() {
            self.group_open = true;
        }
        self.last_edit = coalesce.then_some(now);
    }

    fn commit(&mut self, origin: Origin) {
        self.doc.set_next_commit_origin(origin.as_str());
        self.doc.commit();
        self.invalidate();
    }

    fn invalidate(&self) {
        self.cache.borrow_mut().take();
        self.version.set(self.version.get() + 1);
    }

    fn check_offset(&self, flat: &str, offset: usize, allow_end: bool) -> Result<(), DocError> {
        let max = if allow_end {
            flat.len()
        } else {
            flat.len().saturating_sub(1)
        };
        if offset > max {
            return Err(DocError::OutOfRange {
                offset,
                len: flat.len(),
            });
        }
        if !flat.is_char_boundary(offset) {
            return Err(DocError::NotCharBoundary(offset));
        }
        Ok(())
    }

    fn insert_raw(&mut self, offset: usize, text: &str) -> Result<usize, DocError> {
        let flat = self.text.to_string();
        self.check_offset(&flat, offset, false)?;
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut pos = offset;
        for (ix, part) in normalized.split('\n').enumerate() {
            if ix > 0 {
                self.split_raw(pos)?;
                pos += 1;
            }
            if !part.is_empty() {
                self.text.insert_utf8(pos, part)?;
                self.invalidate();
                pos += part.len();
            }
        }
        Ok(pos)
    }

    /// Inserts a newline at `pos`, splitting the block there.
    fn split_raw(&mut self, pos: usize) -> Result<(), DocError> {
        let snap = self.snapshot();
        let ix = block_index_for_offset(&snap.blocks, pos);
        let block = snap.blocks[ix].clone();
        let at_end = pos == block.range.end;
        self.text.insert_utf8(pos, "\n")?;
        self.invalidate();
        // The new newline at `pos` now ends the first half; the old newline
        // (shifted by one) ends the second half.
        self.set_newline_attrs(pos, Some(block.kind), Some(block.indent))?;
        let second_kind = if at_end {
            block.kind.continuation()
        } else {
            block.kind
        };
        self.set_newline_attrs(block.range.end + 1, Some(second_kind), Some(block.indent))?;
        // Inline marks may have expanded onto the new newline; clear them so
        // they don't leak into the next block.
        for key in MarkKey::ALL {
            self.text
                .unmark(self.char_ix(pos)..self.char_ix(pos) + 1, key.as_str())?;
        }
        Ok(())
    }

    fn delete_raw(&mut self, range: Range<usize>) -> Result<(), DocError> {
        let flat = self.text.to_string();
        let end = range.end.min(flat.len().saturating_sub(1));
        let start = range.start.min(end);
        self.check_offset(&flat, start, false)?;
        self.check_offset(&flat, end, false)?;
        if start == end {
            return Ok(());
        }
        let crosses = flat[start..end].contains('\n');
        let keep = if crosses {
            let snap = self.snapshot();
            let b = &snap.blocks[block_index_for_offset(&snap.blocks, start)];
            Some((b.kind, b.indent))
        } else {
            None
        };
        self.text.delete_utf8(start, end - start)?;
        self.invalidate();
        if let Some((kind, indent)) = keep {
            let ix = self.block_index_at(start);
            self.set_block_attrs_raw(ix, Some(kind), Some(indent))?;
        }
        Ok(())
    }

    fn set_block_attrs_raw(
        &mut self,
        ix: usize,
        kind: Option<BlockKind>,
        indent: Option<u8>,
    ) -> Result<(), DocError> {
        let snap = self.snapshot();
        let Some(block) = snap.blocks.get(ix) else {
            return Ok(());
        };
        self.set_newline_attrs(block.range.end, kind, indent)
    }

    fn set_newline_image(&mut self, nl: usize, path: Option<&str>) -> Result<(), DocError> {
        let c = self.char_ix(nl);
        match path {
            Some(path) => self.text.mark(c..c + 1, IMAGE_KEY, path)?,
            None => self.text.unmark(c..c + 1, IMAGE_KEY)?,
        }
        self.invalidate();
        Ok(())
    }

    fn set_newline_attrs(
        &mut self,
        nl: usize,
        kind: Option<BlockKind>,
        indent: Option<u8>,
    ) -> Result<(), DocError> {
        let c = self.char_ix(nl);
        if let Some(kind) = kind {
            if kind == BlockKind::Paragraph {
                self.text.unmark(c..c + 1, BLOCK_KEY)?;
            } else {
                self.text.mark(c..c + 1, BLOCK_KEY, kind.as_str())?;
            }
        }
        if let Some(indent) = indent {
            if indent == 0 {
                self.text.unmark(c..c + 1, INDENT_KEY)?;
            } else {
                self.text.mark(c..c + 1, INDENT_KEY, indent as i64)?;
            }
        }
        self.invalidate();
        Ok(())
    }

    fn set_mark_raw(
        &mut self,
        range: Range<usize>,
        key: MarkKey,
        value: Option<LoroValue>,
    ) -> Result<(), DocError> {
        let flat = self.text.to_string();
        let end = range.end.min(flat.len().saturating_sub(1));
        let start = range.start.min(end);
        self.check_offset(&flat, start, false)?;
        self.check_offset(&flat, end, false)?;
        if start == end {
            return Ok(());
        }
        match value {
            Some(value) => self.text.mark_utf8(start..end, key.as_str(), value)?,
            None => {
                let cs = flat[..start].chars().count();
                let ce = cs + flat[start..end].chars().count();
                self.text.unmark(cs..ce, key.as_str())?;
            }
        }
        self.invalidate();
        Ok(())
    }

    fn char_ix(&self, byte: usize) -> usize {
        let flat = self.text.to_string();
        flat[..byte.min(flat.len())].chars().count()
    }

    fn block_indices_touching(&self, range: Range<usize>) -> Vec<usize> {
        let snap = self.snapshot();
        block_indices_for_range(&snap.blocks, &range).collect()
    }

    fn build_snapshot(&self) -> Snapshot {
        let mut blocks = Vec::new();
        let mut cur_text = String::new();
        let mut cur_spans: Vec<Span> = Vec::new();
        let mut block_start = 0usize;
        let mut flat = String::new();

        for delta in self.text.to_delta() {
            let TextDelta::Insert { insert, attributes } = delta else {
                continue;
            };
            let attrs = attributes.unwrap_or_default();
            let marks = marks_from_attrs(&attrs);
            for (ix, piece) in insert.split('\n').enumerate() {
                if ix > 0 {
                    // A newline ends the current block; its attributes carry
                    // the block kind and indent.
                    let (kind, indent) = block_attrs_from(&attrs);
                    let image = image_from_attrs(&attrs);
                    let range = block_start..block_start + cur_text.len();
                    blocks.push(Block {
                        kind,
                        indent,
                        text: std::mem::take(&mut cur_text),
                        spans: std::mem::take(&mut cur_spans),
                        range: range.clone(),
                        image,
                    });
                    flat.push('\n');
                    block_start = range.end + 1;
                }
                if !piece.is_empty() {
                    let start = cur_text.len();
                    cur_text.push_str(piece);
                    flat.push_str(piece);
                    match cur_spans.last_mut() {
                        Some(last) if last.marks == marks && last.range.end == start => {
                            last.range.end = cur_text.len();
                        }
                        _ => cur_spans.push(Span {
                            range: start..cur_text.len(),
                            marks: marks.clone(),
                        }),
                    }
                }
            }
        }
        // Text should always end with a newline; tolerate a missing one.
        if !cur_text.is_empty() || blocks.is_empty() {
            let range = block_start..block_start + cur_text.len();
            blocks.push(Block {
                kind: BlockKind::Paragraph,
                indent: 0,
                text: cur_text,
                spans: cur_spans,
                range,
                image: None,
            });
        }
        Snapshot {
            text: flat,
            blocks,
            version: self.version.get(),
        }
    }
}

fn configure_styles(doc: &LoroDoc) {
    let mut map = StyleConfigMap::new();
    for key in MarkKey::ALL {
        let expand = if key.expands() {
            ExpandType::After
        } else {
            ExpandType::None
        };
        map.insert(key.as_str().into(), StyleConfig { expand });
    }
    map.insert(
        BLOCK_KEY.into(),
        StyleConfig {
            expand: ExpandType::None,
        },
    );
    map.insert(
        INDENT_KEY.into(),
        StyleConfig {
            expand: ExpandType::None,
        },
    );
    map.insert(
        IMAGE_KEY.into(),
        StyleConfig {
            expand: ExpandType::None,
        },
    );
    doc.config_text_style(map);
}

fn marks_from_attrs(attrs: &HashMap<String, LoroValue, impl std::hash::BuildHasher>) -> Marks {
    let mut marks = Marks::default();
    for (key, value) in attrs {
        let Some(mark) = MarkKey::parse(key) else {
            continue;
        };
        match (mark, value) {
            (_, LoroValue::Null) | (_, LoroValue::Bool(false)) => {}
            (MarkKey::Link, LoroValue::String(url)) => marks.link = Some(url.to_string()),
            (MarkKey::CodexRef, LoroValue::String(id)) => marks.codex_ref = Some(id.to_string()),
            (MarkKey::CiteRef, LoroValue::String(id)) => marks.cite_ref = Some(id.to_string()),
            (MarkKey::Link | MarkKey::CodexRef | MarkKey::CiteRef, _) => {}
            (other, _) => marks.set(other, true),
        }
    }
    marks
}

fn block_attrs_from(
    attrs: &HashMap<String, LoroValue, impl std::hash::BuildHasher>,
) -> (BlockKind, u8) {
    let kind = match attrs.get(BLOCK_KEY) {
        Some(LoroValue::String(s)) => BlockKind::parse(s).unwrap_or_default(),
        _ => BlockKind::Paragraph,
    };
    let indent = match attrs.get(INDENT_KEY) {
        Some(LoroValue::I64(n)) => (*n).clamp(0, MAX_INDENT as i64) as u8,
        _ => 0,
    };
    (kind, indent)
}

fn image_from_attrs(
    attrs: &HashMap<String, LoroValue, impl std::hash::BuildHasher>,
) -> Option<String> {
    match attrs.get(IMAGE_KEY) {
        Some(LoroValue::String(path)) if !path.is_empty() => Some(path.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_with(text: &str) -> ChapterDoc {
        let mut doc = ChapterDoc::new();
        doc.insert(0, text, Origin::User).unwrap();
        doc
    }

    #[test]
    fn new_doc_is_one_empty_paragraph() {
        let doc = ChapterDoc::new();
        assert_eq!(doc.text(), "\n");
        assert_eq!(doc.block_count(), 1);
        assert!(doc.is_empty());
    }

    #[test]
    fn insert_splits_blocks() {
        let doc = doc_with("one\ntwo\nthree");
        assert_eq!(doc.text(), "one\ntwo\nthree\n");
        let blocks = doc.blocks();
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[1].text, "two");
        assert_eq!(blocks[1].range, 4..7);
    }

    #[test]
    fn heading_split_at_end_continues_as_paragraph() {
        let mut doc = doc_with("Title");
        doc.set_block_kind(0..0, BlockKind::Heading1, Origin::User)
            .unwrap();
        doc.insert(5, "\nBody", Origin::User).unwrap();
        let blocks = doc.blocks();
        assert_eq!(blocks[0].kind, BlockKind::Heading1);
        assert_eq!(blocks[1].kind, BlockKind::Paragraph);
        assert_eq!(blocks[1].text, "Body");
    }

    #[test]
    fn list_split_continues_list() {
        let mut doc = doc_with("item");
        doc.set_block_kind(0..0, BlockKind::Bullet, Origin::User)
            .unwrap();
        doc.insert(4, "\nnext", Origin::User).unwrap();
        assert!(doc.blocks().iter().all(|b| b.kind == BlockKind::Bullet));
    }

    #[test]
    fn merging_keeps_first_block_kind() {
        let mut doc = doc_with("Title\nbody");
        doc.set_block_kind(0..0, BlockKind::Heading2, Origin::User)
            .unwrap();
        doc.delete(5..6, Origin::User).unwrap();
        let blocks = doc.blocks();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].text, "Titlebody");
        assert_eq!(blocks[0].kind, BlockKind::Heading2);
    }

    #[test]
    fn final_newline_cannot_be_deleted() {
        let mut doc = doc_with("abc");
        doc.delete(0..4, Origin::User).unwrap();
        assert_eq!(doc.text(), "\n");
    }

    #[test]
    fn toggle_bold_on_and_off() {
        let mut doc = doc_with("hello world");
        assert!(doc.toggle_mark(0..5, MarkKey::Bold, Origin::User).unwrap());
        let block = &doc.blocks()[0];
        assert_eq!(block.spans.len(), 2);
        assert!(block.spans[0].marks.bold);
        assert!(!block.spans[1].marks.bold);
        assert!(!doc.toggle_mark(0..5, MarkKey::Bold, Origin::User).unwrap());
        assert_eq!(doc.blocks()[0].spans.len(), 1);
    }

    #[test]
    fn typing_after_bold_continues_bold() {
        let mut doc = doc_with("bold");
        doc.toggle_mark(0..4, MarkKey::Bold, Origin::User).unwrap();
        doc.insert(4, "er", Origin::User).unwrap();
        let block = &doc.blocks()[0];
        assert_eq!(block.spans.len(), 1);
        assert!(block.spans[0].marks.bold);
    }

    #[test]
    fn links_do_not_expand() {
        let mut doc = doc_with("link");
        doc.set_link(0..4, Some("https://example.com"), Origin::User)
            .unwrap();
        doc.insert(4, " text", Origin::User).unwrap();
        let block = &doc.blocks()[0];
        assert_eq!(
            block.spans[0].marks.link.as_deref(),
            Some("https://example.com")
        );
        assert_eq!(block.spans[1].marks.link, None);
    }

    #[test]
    fn reference_marks_round_trip_and_clear() {
        let mut doc = doc_with("Mara and Smith");
        doc.set_reference(0..4, MarkKey::CodexRef, Some("01ABC"), Origin::User)
            .unwrap();
        doc.set_reference(9..14, MarkKey::CiteRef, Some("01DEF"), Origin::User)
            .unwrap();
        let block = &doc.blocks()[0];
        assert_eq!(block.spans[0].marks.codex_ref.as_deref(), Some("01ABC"));
        assert_eq!(block.spans[2].marks.cite_ref.as_deref(), Some("01DEF"));
        // Typing after a reference must not extend it or lose the id.
        doc.insert(4, " ", Origin::User).unwrap();
        let block = &doc.blocks()[0];
        assert_eq!(block.spans[0].marks.codex_ref.as_deref(), Some("01ABC"));
        assert_eq!(block.spans[1].marks.codex_ref, None);
        doc.set_reference(0..4, MarkKey::CodexRef, None, Origin::User)
            .unwrap();
        assert_eq!(doc.blocks()[0].spans[0].marks.codex_ref, None);
    }

    #[test]
    fn reference_marks_survive_from_blocks() {
        let mut marks = Marks::default();
        marks.codex_ref = Some("01ABC".into());
        let doc = ChapterDoc::from_blocks(&[(
            BlockKind::Paragraph,
            0,
            vec![("Mara".to_string(), marks)],
            None,
        )])
        .unwrap();
        assert_eq!(
            doc.blocks()[0].spans[0].marks.codex_ref.as_deref(),
            Some("01ABC")
        );
    }

    #[test]
    fn marks_covering_reads_the_character_under_the_pointer() {
        let mut doc = doc_with("Mara waves");
        doc.set_reference(0..4, MarkKey::CodexRef, Some("01ABC"), Origin::User)
            .unwrap();
        let block = &doc.blocks()[0];
        assert_eq!(block.marks_covering(1).codex_ref.as_deref(), Some("01ABC"));
        assert_eq!(block.marks_covering(6).codex_ref, None);
    }

    #[test]
    fn reference_insert_and_mark_are_separate_unless_grouped() {
        let mut doc = doc_with("hello ");
        doc.break_undo_group();
        doc.insert(6, "Mara", Origin::User).unwrap();
        doc.set_reference(6..10, MarkKey::CodexRef, Some("id"), Origin::User)
            .unwrap();
        doc.break_undo_group();
        // Undo the mark, then the text.
        assert!(doc.undo().unwrap());
        assert_eq!(doc.text(), "hello Mara\n");
        assert!(doc.undo().unwrap());
        assert_eq!(doc.text(), "hello \n");
    }

    #[test]
    fn grouped_insert_and_reference_undo_as_one_step() {
        let mut doc = doc_with("hello ");
        doc.start_undo_step();
        doc.insert(6, "Mara", Origin::User).unwrap();
        doc.set_reference(6..10, MarkKey::CodexRef, Some("id"), Origin::User)
            .unwrap();
        doc.end_undo_step();
        assert!(doc.undo().unwrap());
        assert_eq!(doc.text(), "hello \n");
    }

    #[test]
    fn undo_and_redo() {
        let mut doc = ChapterDoc::new();
        doc.insert(0, "hello", Origin::User).unwrap();
        doc.break_undo_group();
        doc.insert(5, " world", Origin::User).unwrap();
        assert!(doc.undo().unwrap());
        assert_eq!(doc.text(), "hello\n");
        assert!(doc.redo().unwrap());
        assert_eq!(doc.text(), "hello world\n");
    }

    #[test]
    fn snapshot_round_trip() {
        let mut doc = doc_with("Title\nBody text");
        doc.set_block_kind(0..0, BlockKind::Heading1, Origin::User)
            .unwrap();
        doc.toggle_mark(6..10, MarkKey::Italic, Origin::User)
            .unwrap();
        let bytes = doc.export_snapshot().unwrap();
        let loaded = ChapterDoc::from_snapshot(&bytes).unwrap();
        assert_eq!(loaded.blocks(), doc.blocks());
    }

    #[test]
    fn unicode_offsets() {
        let mut doc = doc_with("Ọlá ́ wonders");
        let len = doc.max_offset();
        doc.toggle_mark(0..len, MarkKey::Bold, Origin::User)
            .unwrap();
        assert!(doc.blocks()[0].spans[0].marks.bold);
        assert!(doc.insert(1, "x", Origin::User).is_err());
    }

    #[test]
    fn indent_changes_clamp() {
        let mut doc = doc_with("a");
        doc.set_block_kind(0..0, BlockKind::Bullet, Origin::User)
            .unwrap();
        doc.change_indent(0..0, 1, Origin::User).unwrap();
        doc.change_indent(0..0, 1, Origin::User).unwrap();
        assert_eq!(doc.blocks()[0].indent, 2);
        doc.change_indent(0..0, -5, Origin::User).unwrap();
        assert_eq!(doc.blocks()[0].indent, 0);
    }

    // ------------------------------------------------- touched blocks

    fn block_ranges(doc: &ChapterDoc) -> Vec<std::ops::Range<usize>> {
        doc.blocks().into_iter().map(|b| b.range).collect()
    }

    #[test]
    fn collapsed_caret_picks_the_containing_block() {
        let doc = doc_with("one\ntwo\nthree");
        let ranges = block_ranges(&doc);
        assert_eq!(ranges, vec![0..3, 4..7, 8..13]);
        assert_eq!(doc.touched_block_indices(1..1), vec![0]);
        // A caret at the end of a block belongs to that block, not the next.
        assert_eq!(doc.touched_block_indices(3..3), vec![0]);
        assert_eq!(doc.touched_block_indices(4..4), vec![1]);
        assert_eq!(doc.touched_block_indices(13..13), vec![2]);
    }

    #[test]
    fn selection_excludes_a_block_starting_at_its_end() {
        let doc = doc_with("one\ntwo\nthree");
        // End on the newline after `one`: still only the first block.
        assert_eq!(doc.touched_block_indices(0..4), vec![0]);
        // End exactly at the start of the second block's text: only the first.
        assert_eq!(doc.touched_block_indices(0..4), vec![0]);
        // Include one character of the second block.
        assert_eq!(doc.touched_block_indices(0..5), vec![0, 1]);
    }

    #[test]
    fn selection_ending_after_a_blocks_last_character_includes_it() {
        let doc = doc_with("one\ntwo\nthree");
        // 0..3 ends right after `one`; the next block starts at 4.
        assert_eq!(doc.touched_block_indices(0..3), vec![0]);
        // 4..7 covers exactly `two` and not `three` at 8.
        assert_eq!(doc.touched_block_indices(4..7), vec![1]);
        assert_eq!(doc.touched_block_indices(4..8), vec![1]);
    }

    #[test]
    fn selection_covering_one_whole_block_and_empty_blocks() {
        let doc = doc_with("a\n\nb");
        let ranges = block_ranges(&doc);
        assert_eq!(ranges, vec![0..1, 2..2, 3..4]);
        // Selecting the empty middle block exactly.
        assert_eq!(doc.touched_block_indices(2..2), vec![1]);
        // Selecting from the empty block through `b`'s first char.
        assert_eq!(doc.touched_block_indices(2..4), vec![1, 2]);
    }

    #[test]
    fn first_and_last_blocks_are_included() {
        let doc = doc_with("one\ntwo");
        assert_eq!(doc.touched_block_indices(0..0), vec![0]);
        let end = doc.max_offset();
        assert_eq!(doc.touched_block_indices(end..end), vec![1]);
    }

    #[test]
    fn workspace_inserts_at_start_middle_and_end() {
        let mut start = doc_with("hello world");
        start.replace(0..0, "Name", Origin::User).unwrap();
        assert_eq!(start.blocks()[0].text, "Namehello world");

        let mut middle = doc_with("hello world");
        middle.replace(5..5, "Name", Origin::User).unwrap();
        assert_eq!(middle.blocks()[0].text, "helloName world");

        let mut end = doc_with("hello world");
        end.replace(11..11, "Name", Origin::User).unwrap();
        assert_eq!(end.blocks()[0].text, "hello worldName");
    }

    #[test]
    fn workspace_insert_replaces_a_selection() {
        let mut doc = doc_with("hello world");
        doc.replace(0..5, "Name", Origin::User).unwrap();
        assert_eq!(doc.blocks()[0].text, "Name world");
    }

    #[test]
    fn multi_paragraph_idea_splits_at_the_insert_point() {
        let mut doc = doc_with("abc def");
        doc.replace(3..3, "One\nTwo", Origin::User).unwrap();
        let blocks = doc.blocks();
        assert_eq!(
            blocks
                .iter()
                .map(|block| block.text.clone())
                .collect::<Vec<_>>(),
            vec!["abcOne".to_string(), "Two def".to_string()]
        );
    }

    #[test]
    fn block_conversion_keeps_text_and_offsets() {
        let mut doc = doc_with("one\ntwo\nthree");
        let text = doc.text();
        let len = doc.max_offset();
        doc.set_block_kind(0..8, BlockKind::Ordered, Origin::User)
            .unwrap();
        assert_eq!(doc.text(), text);
        assert_eq!(doc.max_offset(), len);
        assert_eq!(doc.blocks()[0].kind, BlockKind::Ordered);
        assert_eq!(doc.blocks()[1].kind, BlockKind::Ordered);
    }

    #[test]
    fn converting_a_mixed_selection_uses_the_touched_blocks() {
        let mut doc = doc_with("one\ntwo\nthree");
        doc.set_block_kind(4..4, BlockKind::Quote, Origin::User)
            .unwrap();
        // 0..4 ends on the newline after `one`, so only block 0 changes.
        doc.set_block_kind(0..4, BlockKind::Bullet, Origin::User)
            .unwrap();
        let blocks = doc.blocks();
        assert_eq!(blocks[0].kind, BlockKind::Bullet);
        assert_eq!(blocks[1].kind, BlockKind::Quote);
        // 0..5 reaches into block 1.
        doc.set_block_kind(0..5, BlockKind::Bullet, Origin::User)
            .unwrap();
        let blocks = doc.blocks();
        assert_eq!(blocks[0].kind, BlockKind::Bullet);
        assert_eq!(blocks[1].kind, BlockKind::Bullet);
        assert_eq!(blocks[2].kind, BlockKind::Paragraph);
    }

    #[test]
    fn remove_empty_paragraphs_leaves_one_block_and_one_undo_step() {
        let mut doc = doc_with("one\n\ntwo");
        assert_eq!(doc.blocks().len(), 3);
        assert!(doc.remove_empty_paragraphs(Origin::User).unwrap());
        assert_eq!(doc.text(), "one\ntwo\n");
        assert_eq!(doc.blocks().len(), 2);
        // One undo restores every removed paragraph.
        assert!(doc.undo().unwrap());
        assert_eq!(doc.blocks().len(), 3);
    }

    #[test]
    fn remove_empty_paragraphs_keeps_an_empty_chapter() {
        let mut doc = ChapterDoc::new();
        assert!(!doc.remove_empty_paragraphs(Origin::User).unwrap());
        assert_eq!(doc.text(), "\n");
    }

    #[test]
    fn pipe_tables_migrate_to_tabs() {
        let mut doc = doc_with("A | B\nC | D");
        doc.set_block_kind(0..9, BlockKind::Table, Origin::User)
            .unwrap();
        assert!(doc.migrate_pipe_tables().unwrap());
        let blocks = doc.blocks();
        assert_eq!(blocks[0].text, "A \t B");
        assert_eq!(blocks[1].text, "C \t D");
        assert!(blocks.iter().all(|b| b.kind == BlockKind::Table));
        // A second run is a no-op.
        assert!(!doc.migrate_pipe_tables().unwrap());
    }

    #[test]
    fn table_cells_split_on_tabs_not_pipes() {
        let text = "a|b\tc\td";
        let cells = crate::schema::table_cell_ranges(text);
        assert_eq!(cells.len(), 3);
        assert_eq!(&text[cells[0].clone()], "a|b");
        assert_eq!(&text[cells[1].clone()], "c");
        assert_eq!(&text[cells[2].clone()], "d");
    }

    #[test]
    fn soft_line_break_stays_in_the_same_block() {
        let mut doc = doc_with("ab");
        doc.insert(1, &crate::schema::LINE_BREAK.to_string(), Origin::User)
            .unwrap();
        assert_eq!(doc.blocks().len(), 1);
        assert!(doc.blocks()[0].text.contains(crate::schema::LINE_BREAK));
    }
}
