//! An append-only record of AI assistance, so authors can answer publisher
//! disclosure questions accurately ("which parts were AI-assisted?").

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::error::{CoreError, IoContext};
use crate::project::Project;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiLogEntry {
    pub at: DateTime<Utc>,
    /// The node the request was about, if any.
    pub node: Option<Ulid>,
    /// What was asked: "tighten", "ask_questions", "cover_art"...
    pub action: String,
    pub provider: String,
    pub model: String,
    /// Characters sent and received (not the text itself).
    pub chars_sent: usize,
    pub chars_received: usize,
    /// True when the output was applied to the manuscript or cover.
    pub applied: bool,
}

pub struct AiLog {
    path: PathBuf,
}

impl AiLog {
    pub fn for_project(project: &Project) -> Self {
        Self::at(project.root())
    }

    /// The log inside the project folder at `root`.
    pub fn at(root: &std::path::Path) -> Self {
        Self {
            path: root.join("ai-log.jsonl"),
        }
    }

    pub fn append(&self, entry: &AiLogEntry) -> Result<(), CoreError> {
        let mut line = serde_json::to_string(entry)?;
        line.push('\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .at(&self.path)?;
        file.write_all(line.as_bytes()).at(&self.path)
    }

    pub fn entries(&self) -> Result<Vec<AiLogEntry>, CoreError> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let text = fs::read_to_string(&self.path).at(&self.path)?;
        Ok(text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect())
    }

    /// Nodes where AI output was applied, for the disclosure summary.
    pub fn nodes_with_applied_output(&self) -> Result<Vec<Ulid>, CoreError> {
        let mut nodes: Vec<Ulid> = self
            .entries()?
            .into_iter()
            .filter(|e| e.applied)
            .filter_map(|e| e.node)
            .collect();
        nodes.sort();
        nodes.dedup();
        Ok(nodes)
    }
}
