//! Nugget's document model.
//!
//! One [`ChapterDoc`] per chapter, backed by a Loro CRDT. Everything here is
//! plain Rust with no UI dependency, so it is fast to test and is shared by
//! the editor, the exporters and (later) the iPhone companion.
//!
//! All offsets in the public API are UTF-8 byte offsets into the chapter's
//! flat text, where blocks are separated by `\n` and the text always ends
//! with `\n`.

pub mod convert;
mod document;
mod schema;
mod spelling;
pub mod tags;
mod words;

pub use document::{BlockSpec, ChapterDoc, DocError, Origin, Snapshot};
pub use schema::{
    BLOCK_KEY, Block, BlockKind, INDENT_KEY, LINE_BREAK, MarkKey, Marks, Span, shared_block_kind,
    table_cell_ranges,
};
pub use spelling::Spelling;
pub use tags::{EXPRESSION_TAGS, ExpressionTag, TagExportMode, TagGroup, TagOccurrence};
pub use words::{count_words, next_word_boundary, previous_word_boundary};
