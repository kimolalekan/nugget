//! The author's own narration of a poem or chapter: one audio file per node
//! in `audio/`, and a sidecar with the start time of each line or paragraph.
//!
//! ```text
//! audio/<node id>.wav|mp3|m4a   the recording or uploaded file
//! audio/<node id>.toml          source, length and sync marks
//! ```
//!
//! Marks point at a block index and carry a fingerprint of that block's text,
//! so an edited line shows as "Out of sync" and a moved line is found again.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use nugget_doc::{Block, BlockKind};
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::error::{CoreError, IoContext};
use crate::project::write_atomic;

pub const AUDIO_DIR: &str = "audio";

/// Formats an author may upload.
pub const AUDIO_EXTENSIONS: &[&str] = &["wav", "mp3", "m4a"];

/// Whether the reader hears the author's voice or a generated one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NarratorVoice {
    #[default]
    Female,
    Male,
}

impl NarratorVoice {
    pub fn label(self) -> &'static str {
        match self {
            NarratorVoice::Female => "Female",
            NarratorVoice::Male => "Male",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NarrationSource {
    Recorded,
    Uploaded,
}

/// When one line or paragraph starts in the audio.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncMark {
    /// Block index in the chapter when the mark was made.
    pub block: usize,
    /// [`fingerprint`] of the block's text when the mark was made.
    pub text: String,
    pub start_ms: u64,
}

/// A line or paragraph that can be synced: every block with something to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncUnit {
    pub block: usize,
    pub range: std::ops::Range<usize>,
    pub fingerprint: String,
    /// A short label for lists ("I keep a jar…").
    pub preview: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Narration {
    /// File name inside `audio/`.
    pub file: String,
    pub source: NarrationSource,
    #[serde(default)]
    pub duration_ms: u64,
    pub updated: DateTime<Utc>,
    #[serde(default)]
    pub marks: Vec<SyncMark>,
}

/// State of one mark against the current text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkState {
    InSync,
    /// The line was edited after it was synced.
    OutOfSync,
}

impl Narration {
    pub fn new(file: String, source: NarrationSource, duration_ms: u64) -> Self {
        Self {
            file,
            source,
            duration_ms,
            updated: Utc::now(),
            marks: Vec::new(),
        }
    }

    pub fn audio_dir(root: &Path) -> PathBuf {
        root.join(AUDIO_DIR)
    }

    fn sidecar(root: &Path, node: Ulid) -> PathBuf {
        Self::audio_dir(root).join(format!("{node}.toml"))
    }

    /// Where a new recording for `node` is written.
    pub fn recording_path(root: &Path, node: Ulid) -> PathBuf {
        Self::audio_dir(root).join(format!("{node}.wav"))
    }

    pub fn audio_path(&self, root: &Path) -> PathBuf {
        Self::audio_dir(root).join(&self.file)
    }

    pub fn load(root: &Path, node: Ulid) -> Option<Self> {
        let text = fs::read_to_string(Self::sidecar(root, node)).ok()?;
        match toml::from_str(&text) {
            Ok(narration) => Some(narration),
            Err(err) => {
                tracing::warn!("couldn't read the narration for {node}: {err}");
                None
            }
        }
    }

    pub fn save(&self, root: &Path, node: Ulid) -> Result<(), CoreError> {
        let text = toml::to_string_pretty(self)?;
        write_atomic(&Self::sidecar(root, node), text.as_bytes())
    }

    /// Deletes the narration and its audio.
    pub fn remove(root: &Path, node: Ulid) -> Result<(), CoreError> {
        if let Some(narration) = Self::load(root, node) {
            let audio = narration.audio_path(root);
            if audio.exists() {
                fs::remove_file(&audio).at(&audio)?;
            }
        }
        let sidecar = Self::sidecar(root, node);
        if sidecar.exists() {
            fs::remove_file(&sidecar).at(&sidecar)?;
        }
        Ok(())
    }

    /// Copies an uploaded file into the project, replacing any earlier
    /// narration for `node`. The caller fills in the length.
    pub fn import(root: &Path, node: Ulid, source: &Path) -> Result<Self, CoreError> {
        let ext = source
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase)
            .filter(|ext| AUDIO_EXTENSIONS.contains(&ext.as_str()))
            .ok_or_else(|| CoreError::Io {
                path: source.to_path_buf(),
                source: std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "choose a WAV, MP3 or M4A file",
                ),
            })?;
        let dir = Self::audio_dir(root);
        fs::create_dir_all(&dir).at(&dir)?;
        // Remove a previous file with another extension.
        Self::remove(root, node)?;
        let file = format!("{node}.{ext}");
        let target = dir.join(&file);
        fs::copy(source, &target).at(&target)?;
        Ok(Self::new(file, NarrationSource::Uploaded, 0))
    }

    /// The mark playing at `position_ms`: the last one that has started.
    pub fn mark_at(&self, position_ms: u64) -> Option<&SyncMark> {
        self.marks
            .iter()
            .filter(|mark| mark.start_ms <= position_ms)
            .max_by_key(|mark| mark.start_ms)
    }

    /// Adds or replaces the mark for `unit`, keeping marks in time order.
    pub fn set_mark(&mut self, unit: &SyncUnit, start_ms: u64) {
        self.marks.retain(|mark| mark.block != unit.block);
        self.marks.push(SyncMark {
            block: unit.block,
            text: unit.fingerprint.clone(),
            start_ms,
        });
        self.marks.sort_by_key(|mark| mark.start_ms);
        self.updated = Utc::now();
    }

    /// Moves marks whose line moved (inserted or deleted lines above) to the
    /// line's new index, matching by fingerprint.
    pub fn follow_moved_lines(&mut self, units: &[SyncUnit]) -> bool {
        let mut changed = false;
        for mark in &mut self.marks {
            let here = units
                .iter()
                .any(|unit| unit.block == mark.block && unit.fingerprint == mark.text);
            if here {
                continue;
            }
            // The nearest unit with the same text.
            if let Some(unit) = units
                .iter()
                .filter(|unit| unit.fingerprint == mark.text)
                .min_by_key(|unit| unit.block.abs_diff(mark.block))
            {
                mark.block = unit.block;
                changed = true;
            }
        }
        changed
    }

    pub fn state(&self, mark: &SyncMark, units: &[SyncUnit]) -> MarkState {
        let matches = units
            .iter()
            .any(|unit| unit.block == mark.block && unit.fingerprint == mark.text);
        if matches {
            MarkState::InSync
        } else {
            MarkState::OutOfSync
        }
    }

    /// Number of marks whose line was edited since syncing.
    pub fn out_of_sync(&self, units: &[SyncUnit]) -> usize {
        self.marks
            .iter()
            .filter(|mark| self.state(mark, units) == MarkState::OutOfSync)
            .count()
    }

    pub fn is_synced(&self) -> bool {
        !self.marks.is_empty()
    }
}

/// The lines (poems) or paragraphs (prose) of a chapter, in order.
pub fn sync_units(blocks: &[Block]) -> Vec<SyncUnit> {
    blocks
        .iter()
        .enumerate()
        .filter(|(_, block)| {
            !matches!(
                block.kind,
                BlockKind::Diagram | BlockKind::Rule | BlockKind::SceneBreak
            ) && !block.text.replace('\u{FFFC}', "").trim().is_empty()
        })
        .map(|(index, block)| {
            let clean = block.text.replace('\u{FFFC}', " ");
            let words: Vec<&str> = clean.split_whitespace().collect();
            let mut preview = words.iter().take(8).copied().collect::<Vec<_>>().join(" ");
            if words.len() > 8 {
                preview.push('…');
            }
            SyncUnit {
                block: index,
                range: block.range.clone(),
                fingerprint: fingerprint(&block.text),
                preview,
            }
        })
        .collect()
}

/// A stable fingerprint of a line's words (whitespace differences ignored).
pub fn fingerprint(text: &str) -> String {
    let normal = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in normal.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Extension point for automatic sync: a local speech aligner (for example
/// Whisper) that returns the start time of each unit in the audio. Nugget
/// ships without one; tap sync works fully offline.
pub trait Aligner: Send + Sync {
    fn align(&self, audio: &Path, units: &[String]) -> Result<Vec<u64>, String>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(lines: &[&str]) -> Vec<Block> {
        let mut out = Vec::new();
        let mut offset = 0;
        for line in lines {
            out.push(Block {
                kind: BlockKind::Poem,
                indent: 0,
                text: line.to_string(),
                spans: Vec::new(),
                range: offset..offset + line.len(),
                image: None,
            });
            offset += line.len() + 1;
        }
        out
    }

    fn temp_root() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nugget-narration-{}", Ulid::generate()));
        fs::create_dir_all(&dir).expect("temp");
        dir
    }

    #[test]
    fn units_skip_stanza_gaps() {
        let units = sync_units(&blocks(&["one", "", "two"]));
        assert_eq!(
            units.iter().map(|u| u.block).collect::<Vec<_>>(),
            vec![0, 2]
        );
    }

    #[test]
    fn marks_track_edits_and_moves() {
        let doc = blocks(&["I keep a jar", "of questions", "", "Each one rattles"]);
        let units = sync_units(&doc);
        let mut narration = Narration::new("x.wav".into(), NarrationSource::Recorded, 9_000);
        narration.set_mark(&units[0], 0);
        narration.set_mark(&units[1], 2_400);
        narration.set_mark(&units[2], 5_100);
        assert_eq!(narration.mark_at(3_000).map(|m| m.block), Some(1));
        assert_eq!(narration.mark_at(0).map(|m| m.block), Some(0));
        assert_eq!(narration.out_of_sync(&units), 0);

        // Edit the second line.
        let edited = sync_units(&blocks(&[
            "I keep a jar",
            "of answers",
            "",
            "Each one rattles",
        ]));
        assert_eq!(narration.out_of_sync(&edited), 1);

        // Insert a line at the top: marks follow their text.
        let moved = sync_units(&blocks(&[
            "New first line",
            "I keep a jar",
            "of questions",
            "",
            "Each one rattles",
        ]));
        assert!(narration.follow_moved_lines(&moved));
        assert_eq!(
            narration.marks.iter().map(|m| m.block).collect::<Vec<_>>(),
            vec![1, 2, 4]
        );
        assert_eq!(narration.out_of_sync(&moved), 0);
    }

    #[test]
    fn resetting_a_mark_replaces_it() {
        let units = sync_units(&blocks(&["a", "b"]));
        let mut narration = Narration::new("x.wav".into(), NarrationSource::Recorded, 0);
        narration.set_mark(&units[1], 4_000);
        narration.set_mark(&units[0], 1_000);
        narration.set_mark(&units[1], 3_000);
        assert_eq!(narration.marks.len(), 2);
        assert_eq!(narration.marks[1].start_ms, 3_000);
    }

    #[test]
    fn sidecar_round_trips_and_import_copies_the_file() {
        let root = temp_root();
        let node = Ulid::generate();
        let source = root.join("reading.MP3");
        fs::write(&source, b"fake mp3").expect("write");
        let mut narration = Narration::import(&root, node, &source).expect("import");
        assert_eq!(narration.file, format!("{node}.mp3"));
        assert!(narration.audio_path(&root).exists());
        narration.duration_ms = 1234;
        narration.save(&root, node).expect("save");
        assert_eq!(Narration::load(&root, node), Some(narration));
        Narration::remove(&root, node).expect("remove");
        assert!(Narration::load(&root, node).is_none());
        assert!(!root.join(AUDIO_DIR).join(format!("{node}.mp3")).exists());

        let bad = root.join("notes.txt");
        fs::write(&bad, b"x").expect("write");
        assert!(Narration::import(&root, node, &bad).is_err());
    }
}
