//! Project notes stored under `notes/`: free-form ideas and the fiction codex.

use std::collections::BTreeMap;
use std::fs;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::error::{CoreError, IoContext};
use crate::project::{Project, write_atomic};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct IdeaEntry {
    pub id: Ulid,
    /// Markdown content written in the idea editor; may span several paragraphs.
    pub text: String,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct IdeaBoard {
    #[serde(default)]
    pub ideas: Vec<IdeaEntry>,
}

impl IdeaBoard {
    pub fn load(project: &Project) -> Result<Self, CoreError> {
        let path = project.root().join("notes").join("ideas.json");
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(&path).at(&path)?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn save(&self, project: &Project) -> Result<(), CoreError> {
        let path = project.root().join("notes").join("ideas.json");
        let text = serde_json::to_string_pretty(self)?;
        write_atomic(&path, text.as_bytes())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodexKind {
    Character,
    Place,
    /// An important item, motif or object (stored as "symbol" by older books).
    #[serde(alias = "symbol")]
    Object,
}

impl CodexKind {
    pub const ALL: [CodexKind; 3] = [CodexKind::Character, CodexKind::Place, CodexKind::Object];

    pub fn label(self) -> &'static str {
        match self {
            CodexKind::Character => "Character",
            CodexKind::Place => "Place",
            CodexKind::Object => "Object",
        }
    }

    pub fn plural(self) -> &'static str {
        match self {
            CodexKind::Character => "Characters",
            CodexKind::Place => "Places",
            CodexKind::Object => "Objects",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CodexEntry {
    pub id: Ulid,
    pub kind: CodexKind,
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub description: String,
    /// Optional picture stored under `figures/`, relative to the project root.
    #[serde(default)]
    pub image: Option<String>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct Codex {
    #[serde(default)]
    pub entries: Vec<CodexEntry>,
}

impl Codex {
    pub fn load(project: &Project) -> Result<Self, CoreError> {
        let path = project.root().join("notes").join("codex.json");
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(&path).at(&path)?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn save(&self, project: &Project) -> Result<(), CoreError> {
        let path = project.root().join("notes").join("codex.json");
        let text = serde_json::to_string_pretty(self)?;
        write_atomic(&path, text.as_bytes())
    }

    pub fn entries_of(&self, kind: CodexKind) -> impl Iterator<Item = &CodexEntry> {
        self.entries.iter().filter(move |entry| entry.kind == kind)
    }

    pub fn count_of(&self, kind: CodexKind) -> usize {
        self.entries_of(kind).count()
    }
}

/// Total book word count at the start and latest save of one day.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WordDay {
    /// Word total when the day began.
    pub start: u32,
    /// Word total at the latest save.
    pub end: u32,
}

/// Total book word count per day, used by the daily-progress modal.
#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct WordLog {
    #[serde(default)]
    pub days: BTreeMap<NaiveDate, WordDay>,
}

impl WordLog {
    pub fn load(project: &Project) -> Result<Self, CoreError> {
        let path = project.root().join("notes").join("progress.json");
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = fs::read_to_string(&path).at(&path)?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn save(&self, project: &Project) -> Result<(), CoreError> {
        let path = project.root().join("notes").join("progress.json");
        let text = serde_json::to_string_pretty(self)?;
        write_atomic(&path, text.as_bytes())
    }

    /// Records the latest total for `date`. The first save of a day fixes the
    /// day's starting total at the previous day's end, so writing today is not
    /// mistaken for the baseline.
    pub fn record(&mut self, date: NaiveDate, total: u32) {
        let previous_end = self.days.range(..date).next_back().map(|(_, day)| day.end);
        match self.days.get_mut(&date) {
            Some(day) => day.end = total,
            None => {
                let start = previous_end.unwrap_or(total).min(total);
                self.days.insert(date, WordDay { start, end: total });
            }
        }
    }

    /// Words written per day, newest first. Today's end is replaced by
    /// `current_total` so unsaved editor content is reflected.
    pub fn daily_words(&self, today: NaiveDate, current_total: u32) -> Vec<(NaiveDate, u32)> {
        let mut days = self.days.clone();
        match days.get_mut(&today) {
            Some(day) => day.end = current_total.max(day.start),
            None => {
                let start = days
                    .range(..today)
                    .next_back()
                    .map(|(_, day)| day.end)
                    .unwrap_or(current_total)
                    .min(current_total);
                days.insert(
                    today,
                    WordDay {
                        start,
                        end: current_total,
                    },
                );
            }
        }
        let mut out: Vec<(NaiveDate, u32)> = days
            .into_iter()
            .map(|(date, day)| (date, day.end.saturating_sub(day.start)))
            .collect();
        out.reverse();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_entries_without_images_still_load() {
        let json = r#"{
            "entries": [{
                "id": "01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "kind": "character",
                "name": "Mara",
                "aliases": ["Rae"],
                "description": "A pilot."
            }]
        }"#;
        let codex: Codex = serde_json::from_str(json).unwrap();
        assert_eq!(codex.entries.len(), 1);
        assert_eq!(codex.entries[0].name, "Mara");
        assert_eq!(codex.entries[0].image, None);
    }

    #[test]
    fn codex_entries_keep_their_image() {
        let json = r#"{
            "entries": [{
                "id": "01ARZ3NDEKTSV4RRFFQ69G5FAV",
                "kind": "place",
                "name": "The Reach",
                "image": "figures/fig-0123456789abcdef.png"
            }]
        }"#;
        let codex: Codex = serde_json::from_str(json).unwrap();
        assert_eq!(
            codex.entries[0].image.as_deref(),
            Some("figures/fig-0123456789abcdef.png")
        );
    }
}
