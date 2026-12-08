//! Block kinds and inline marks, and how they are stored in Loro.
//!
//! A chapter is one Loro rich-text container. Blocks are separated by `\n`,
//! and the text always ends with a `\n`. A block's kind and indent live as
//! marks on the newline that ends it (the same model Quill and Peritext use),
//! which keeps every edit a plain text edit and makes undo and merging trivial.

use serde::{Deserialize, Serialize};

/// A soft line break inside one block (Shift+Enter).
///
/// It is one byte so layout offsets stay identical when the editor draws it as
/// `\n`, and it never splits a block the way a real newline does.
pub const LINE_BREAK: char = '\u{000B}';

/// Mark key for a block's kind, set on its terminating newline.
pub const BLOCK_KEY: &str = "block";
/// Mark key for a block's indent level (lists, poem lines), on the newline.
pub const INDENT_KEY: &str = "indent";
/// Mark key for a diagram block's image path, on the newline.
pub const IMAGE_KEY: &str = "image";

/// What kind of block a line of the chapter is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    #[default]
    Paragraph,
    Heading1,
    Heading2,
    Heading3,
    Quote,
    Bullet,
    Ordered,
    Task,
    TaskDone,
    /// A poem line: whitespace is kept exactly; an empty poem line is a stanza gap.
    Poem,
    SceneBreak,
    Epigraph,
    /// A horizontal rule (thematic break).
    Rule,
    /// One row of a pipe-delimited table; consecutive rows form a table.
    Table,
    /// An image/diagram whose path is stored in the block's `image` attribute.
    Diagram,
    // Screenplay elements.
    /// `INT. KITCHEN – NIGHT`
    SceneHeading,
    /// What we see.
    Action,
    /// The speaker's name above dialogue (`ADA (V.O.)`).
    Character,
    /// `(whispering)`, between a character and their line.
    Parenthetical,
    Dialogue,
    /// `CUT TO:`
    Transition,
    /// `CLOSE ON THE CUP`
    Shot,
}

impl BlockKind {
    pub const ALL: [BlockKind; 22] = [
        BlockKind::Paragraph,
        BlockKind::Heading1,
        BlockKind::Heading2,
        BlockKind::Heading3,
        BlockKind::Quote,
        BlockKind::Bullet,
        BlockKind::Ordered,
        BlockKind::Task,
        BlockKind::TaskDone,
        BlockKind::Poem,
        BlockKind::SceneBreak,
        BlockKind::Epigraph,
        BlockKind::Rule,
        BlockKind::Table,
        BlockKind::Diagram,
        BlockKind::SceneHeading,
        BlockKind::Action,
        BlockKind::Character,
        BlockKind::Parenthetical,
        BlockKind::Dialogue,
        BlockKind::Transition,
        BlockKind::Shot,
    ];

    /// The screenplay elements, in menu order (⌘1–⌘7 in a screenplay).
    pub const SCREENPLAY: [BlockKind; 7] = [
        BlockKind::SceneHeading,
        BlockKind::Action,
        BlockKind::Character,
        BlockKind::Parenthetical,
        BlockKind::Dialogue,
        BlockKind::Transition,
        BlockKind::Shot,
    ];

    /// The value stored in Loro. Paragraph is stored as "no mark".
    pub fn as_str(self) -> &'static str {
        match self {
            BlockKind::Paragraph => "p",
            BlockKind::Heading1 => "h1",
            BlockKind::Heading2 => "h2",
            BlockKind::Heading3 => "h3",
            BlockKind::Quote => "quote",
            BlockKind::Bullet => "bullet",
            BlockKind::Ordered => "ordered",
            BlockKind::Task => "task",
            BlockKind::TaskDone => "task_done",
            BlockKind::Poem => "poem",
            BlockKind::SceneBreak => "scene_break",
            BlockKind::Epigraph => "epigraph",
            BlockKind::Rule => "rule",
            BlockKind::Table => "table",
            BlockKind::Diagram => "diagram",
            BlockKind::SceneHeading => "scene_heading",
            BlockKind::Action => "action",
            BlockKind::Character => "character",
            BlockKind::Parenthetical => "parenthetical",
            BlockKind::Dialogue => "dialogue",
            BlockKind::Transition => "transition",
            BlockKind::Shot => "shot",
        }
    }

    pub fn is_screenplay(self) -> bool {
        BlockKind::SCREENPLAY.contains(&self)
    }

    /// The element's name in menus and the status bar.
    pub fn screenplay_label(self) -> &'static str {
        match self {
            BlockKind::SceneHeading => "Scene heading",
            BlockKind::Action => "Action",
            BlockKind::Character => "Character",
            BlockKind::Parenthetical => "Parenthetical",
            BlockKind::Dialogue => "Dialogue",
            BlockKind::Transition => "Transition",
            BlockKind::Shot => "Shot",
            _ => "",
        }
    }

    /// Screenplay: the element Tab switches an empty or current line to.
    pub fn screenplay_tab(self) -> Option<BlockKind> {
        match self {
            BlockKind::Action => Some(BlockKind::Character),
            BlockKind::Character => Some(BlockKind::Parenthetical),
            BlockKind::Dialogue => Some(BlockKind::Parenthetical),
            BlockKind::Parenthetical => Some(BlockKind::Dialogue),
            BlockKind::SceneHeading => Some(BlockKind::Action),
            BlockKind::Transition => Some(BlockKind::SceneHeading),
            BlockKind::Shot => Some(BlockKind::Action),
            _ => None,
        }
    }

    /// Screenplay elements shown in capitals.
    pub fn is_upper(self) -> bool {
        matches!(
            self,
            BlockKind::SceneHeading
                | BlockKind::Character
                | BlockKind::Transition
                | BlockKind::Shot
        )
    }

    pub fn parse(s: &str) -> Option<BlockKind> {
        BlockKind::ALL.into_iter().find(|k| k.as_str() == s)
    }

    pub fn is_heading(self) -> bool {
        matches!(
            self,
            BlockKind::Heading1 | BlockKind::Heading2 | BlockKind::Heading3
        )
    }

    pub fn is_list(self) -> bool {
        matches!(
            self,
            BlockKind::Bullet | BlockKind::Ordered | BlockKind::Task | BlockKind::TaskDone
        )
    }

    /// The kind a new block gets when Enter splits a block of this kind.
    pub fn continuation(self) -> BlockKind {
        match self {
            BlockKind::Heading1
            | BlockKind::Heading2
            | BlockKind::Heading3
            | BlockKind::SceneBreak
            | BlockKind::Epigraph
            | BlockKind::Rule
            | BlockKind::Diagram => BlockKind::Paragraph,
            BlockKind::TaskDone => BlockKind::Task,
            // Screenplay: Enter moves to the element that usually follows.
            BlockKind::SceneHeading | BlockKind::Shot => BlockKind::Action,
            BlockKind::Action => BlockKind::Action,
            BlockKind::Character | BlockKind::Parenthetical => BlockKind::Dialogue,
            BlockKind::Dialogue => BlockKind::Character,
            BlockKind::Transition => BlockKind::SceneHeading,
            other => other,
        }
    }
}

/// Inline formatting keys stored as Loro text marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkKey {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    SmallCaps,
    Superscript,
    Subscript,
    Link,
    /// The ULID of the codex entry this run refers to (for hover cards).
    CodexRef,
    /// The ULID of the research source this run cites (for hover cards).
    CiteRef,
}

impl MarkKey {
    pub const ALL: [MarkKey; 11] = [
        MarkKey::Bold,
        MarkKey::Italic,
        MarkKey::Underline,
        MarkKey::Strike,
        MarkKey::Code,
        MarkKey::SmallCaps,
        MarkKey::Superscript,
        MarkKey::Subscript,
        MarkKey::Link,
        MarkKey::CodexRef,
        MarkKey::CiteRef,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            MarkKey::Bold => "bold",
            MarkKey::Italic => "italic",
            MarkKey::Underline => "underline",
            MarkKey::Strike => "strike",
            MarkKey::Code => "code",
            MarkKey::SmallCaps => "small_caps",
            MarkKey::Superscript => "sup",
            MarkKey::Subscript => "sub",
            MarkKey::Link => "link",
            MarkKey::CodexRef => "codex_ref",
            MarkKey::CiteRef => "cite_ref",
        }
    }

    pub fn parse(s: &str) -> Option<MarkKey> {
        MarkKey::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// Whether typing at the end of a marked range extends the mark.
    /// Formatting does (keep typing in bold); links don't.
    pub fn expands(self) -> bool {
        !matches!(
            self,
            MarkKey::Link | MarkKey::Code | MarkKey::CodexRef | MarkKey::CiteRef
        )
    }

    /// Whether the mark stores an id (a link URL or a reference id) instead of
    /// a plain on/off flag.
    pub fn is_value_mark(self) -> bool {
        matches!(self, MarkKey::Link | MarkKey::CodexRef | MarkKey::CiteRef)
    }
}

/// The single kind shared by every block in `kinds`, or `None` when the set is
/// empty or mixed. Used by the toolbar so mixed selections show no active
/// block button.
pub fn shared_block_kind(kinds: &[BlockKind]) -> Option<BlockKind> {
    let first = *kinds.first()?;
    kinds.iter().all(|kind| *kind == first).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_kind_is_none_for_a_mixed_selection() {
        assert_eq!(shared_block_kind(&[]), None);
        assert_eq!(
            shared_block_kind(&[BlockKind::Paragraph, BlockKind::Paragraph]),
            Some(BlockKind::Paragraph)
        );
        assert_eq!(
            shared_block_kind(&[BlockKind::Paragraph, BlockKind::Quote]),
            None
        );
    }
}

/// The set of inline marks on a run of text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Marks {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
    pub small_caps: bool,
    pub superscript: bool,
    pub subscript: bool,
    pub link: Option<String>,
    /// Codex entry ULID for inserted codex names.
    pub codex_ref: Option<String>,
    /// Research source ULID for inserted citations.
    pub cite_ref: Option<String>,
}

impl Marks {
    pub fn has(&self, key: MarkKey) -> bool {
        match key {
            MarkKey::Bold => self.bold,
            MarkKey::Italic => self.italic,
            MarkKey::Underline => self.underline,
            MarkKey::Strike => self.strike,
            MarkKey::Code => self.code,
            MarkKey::SmallCaps => self.small_caps,
            MarkKey::Superscript => self.superscript,
            MarkKey::Subscript => self.subscript,
            MarkKey::Link => self.link.is_some(),
            MarkKey::CodexRef => self.codex_ref.is_some(),
            MarkKey::CiteRef => self.cite_ref.is_some(),
        }
    }

    pub fn set(&mut self, key: MarkKey, on: bool) {
        match key {
            MarkKey::Bold => self.bold = on,
            MarkKey::Italic => self.italic = on,
            MarkKey::Underline => self.underline = on,
            MarkKey::Strike => self.strike = on,
            MarkKey::Code => self.code = on,
            MarkKey::SmallCaps => self.small_caps = on,
            MarkKey::Superscript => self.superscript = on,
            MarkKey::Subscript => self.subscript = on,
            MarkKey::Link => {
                if !on {
                    self.link = None;
                }
            }
            MarkKey::CodexRef => {
                if !on {
                    self.codex_ref = None;
                }
            }
            MarkKey::CiteRef => {
                if !on {
                    self.cite_ref = None;
                }
            }
        }
    }

    /// The reference id stored under `key`, when present.
    pub fn reference(&self, key: MarkKey) -> Option<&str> {
        match key {
            MarkKey::Link => self.link.as_deref(),
            MarkKey::CodexRef => self.codex_ref.as_deref(),
            MarkKey::CiteRef => self.cite_ref.as_deref(),
            _ => None,
        }
    }

    pub fn is_plain(&self) -> bool {
        *self == Marks::default()
    }
}

/// A run of text inside a block with uniform marks. `range` is in UTF-8
/// bytes, relative to the start of the block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub range: std::ops::Range<usize>,
    pub marks: Marks,
}

/// A read-only view of one block, built from the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub indent: u8,
    /// The block's text, without its terminating newline.
    pub text: String,
    /// Runs covering `text` exactly, in order.
    pub spans: Vec<Span>,
    /// Byte range of `text` within the whole chapter (excludes the newline).
    pub range: std::ops::Range<usize>,
    /// Image/diagram path for a [`BlockKind::Diagram`] block.
    pub image: Option<String>,
}

/// Splits a tab-delimited table row into trimmed byte ranges.
///
/// The editor stores a table row as plain text with tab separators; both the
/// layout and the exporters use this to recover the cells. Tabs (not pipes)
/// are used so authors can type `|` inside a cell.
pub fn table_cell_ranges(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut cells = Vec::new();
    let mut offset = 0usize;
    for part in text.split('\t') {
        let start = offset;
        offset += part.len() + 1; // the skipped byte is the `\t` separator
        let lead = part.len() - part.trim_start().len();
        let end = start + part.trim_end().len();
        let begin = (start + lead).min(end);
        cells.push(begin..end);
    }
    cells
}

impl Block {
    /// Marks at a block-local byte offset (the marks of the character before it,
    /// matching how typing continues formatting).
    pub fn marks_at(&self, local: usize) -> Marks {
        let probe = local.saturating_sub(1);
        self.spans
            .iter()
            .find(|s| s.range.start <= probe && probe < s.range.end)
            .map(|s| s.marks.clone())
            .unwrap_or_default()
    }

    /// Marks of the character under `local`, falling back to the character
    /// before it at the very start of the block. Used for hover cards, where
    /// the pointer sits on the run rather than after it.
    pub fn marks_covering(&self, local: usize) -> Marks {
        self.spans
            .iter()
            .find(|s| s.range.start <= local && local < s.range.end)
            .map(|s| s.marks.clone())
            .unwrap_or_else(|| self.marks_at(local))
    }
}

/// Index of the block containing `offset`.
///
/// A caret at the end of a block belongs to that block, not the next one.
/// This is the single rule used by the toolbar, block conversion, indent,
/// lists, quotes and headings.
pub fn block_index_for_offset(blocks: &[Block], offset: usize) -> usize {
    if blocks.is_empty() {
        return 0;
    }
    match blocks.binary_search_by(|b| {
        if offset < b.range.start {
            std::cmp::Ordering::Greater
        } else if offset > b.range.end {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Equal
        }
    }) {
        Ok(ix) => ix,
        Err(ix) => ix.min(blocks.len().saturating_sub(1)),
    }
}

/// The contiguous block indices touched by `range`.
///
/// - A collapsed range is the block containing the caret.
/// - A non-empty selection includes every block it overlaps.
/// - A block whose start is exactly at `range.end` is **not** included, so a
///   selection ending on a block's newline does not pick up the next block.
/// - A selection ending right after a block's last character includes that
///   block but not the next.
///
/// Returns an exclusive index range (`start..end`).
pub fn block_indices_for_range(
    blocks: &[Block],
    range: &std::ops::Range<usize>,
) -> std::ops::Range<usize> {
    if blocks.is_empty() {
        return 0..0;
    }
    let first = block_index_for_offset(blocks, range.start);
    let last = if range.end > range.start {
        block_index_for_offset(blocks, range.end - 1)
    } else {
        first
    };
    first..last + 1
}
