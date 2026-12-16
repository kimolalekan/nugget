//! Nugget projects: the book's structure, templates, chapter storage,
//! snapshots, search and the AI-use log. No UI dependency.
//!
//! A project is a folder (a macOS package named `*.nugget`):
//!
//! ```text
//! Why We Wonder.nugget/
//! ├── book.toml              metadata, template, structure (ids, titles, order)
//! ├── docs/<ulid>.loro       one Loro document per node that has text
//! ├── notes/                 research and idea notes
//! ├── audio/                 author narration (<node>.wav|mp3|m4a + sync .toml)
//! ├── ai-log.jsonl           append-only AI-use log
//! ├── exports/               compiled PDF / EPUB / DOCX / Markdown
//! └── .git/                  coarse snapshots (via git2)
//! ```

mod ai_log;
mod error;
mod font_catalogue;
mod matter;
mod narration;
mod notes;
mod project;
mod publishing;
mod search;
mod snapshot;
mod template;

pub use ai_log::{AiLog, AiLogEntry};
pub use error::CoreError;
pub use font_catalogue::{
    CATALOGUE_URL, Catalogue, CatalogueFont, FontCategory, FontFiles, FontLicense, FontRole,
    FontStyle, family_slug, files_from_map, is_static_ttf_url, preview_url_for, role_family,
};
pub use matter::{
    GeneratedPage, GeneratedPages, MATTER_FIELD, MatterChoice, MatterDefaults, MatterPage,
};
pub use narration::{
    AUDIO_DIR, AUDIO_EXTENSIONS, Aligner, MarkState, Narration, NarrationSource, NarratorVoice,
    SyncMark, SyncUnit, fingerprint, sync_units,
};
pub use notes::{Codex, CodexEntry, CodexKind, IdeaBoard, IdeaEntry, WordDay, WordLog};
pub use project::{
    Book, BookTypography, CreateOptions, FONT_MANIFEST, FONTS_DIR, Node, NodeKind, Project, Status,
    write_atomic,
};
pub use publishing::{IsbnError, Publishing, copyright_lines, normalize_isbn};
pub use search::{SearchHit, search};
pub use snapshot::{SnapshotInfo, Snapshots};
pub use template::{
    AUDIO_VIDEO, AUDIO_VIDEO_FORMATS, AssistantConfig, ExportDefaults, InputRuleConfig,
    SCREENPLAY_FORMATS, SPOKEN_WORDS_PER_MINUTE, ScriptFormat, StarterNode, Template,
    default_format, format_starter, format_target, formats_for, is_script, screenplay_starter,
    screenplay_target_pages,
};
pub use ulid::Ulid;
