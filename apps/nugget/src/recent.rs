//! The "Recent" list on the welcome screen.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use chrono::Utc;
use nugget_core::{NodeKind, Project};
use serde::{Deserialize, Serialize};

use crate::util::{format_count, relative_time};

const MAX_RECENTS: usize = 8;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecentProject {
    pub path: PathBuf,
    pub title: String,
    /// Display name of the template, e.g. "Non-fiction".
    pub template: String,
    /// e.g. "14,930 words" or "8 poems".
    pub detail: String,
    pub opened_at: i64,
}

impl RecentProject {
    pub fn subtitle(&self) -> String {
        format!("{} · {}", self.template, self.detail)
    }

    pub fn when(&self) -> String {
        relative_time(self.opened_at)
    }
}

#[derive(Default, Serialize, Deserialize)]
struct RecentsFile {
    #[serde(default)]
    projects: Vec<RecentProject>,
}

pub fn load() -> Vec<RecentProject> {
    let mut projects = read_file();
    projects.retain(|p| p.path.join("book.toml").exists());
    if projects.is_empty() {
        projects = scan_documents();
    }
    projects.sort_by(|a, b| b.opened_at.cmp(&a.opened_at));
    projects.truncate(MAX_RECENTS);
    projects
}

/// Every book in the library (plus anything opened from elsewhere), newest
/// first. Used by the workspace's book switcher.
pub fn all() -> Vec<RecentProject> {
    let mut projects = read_file();
    projects.retain(|p| p.path.join("book.toml").exists());
    for entry in scan_documents() {
        if !projects.iter().any(|p| p.path == entry.path) {
            projects.push(entry);
        }
    }
    projects.sort_by(|a, b| b.opened_at.cmp(&a.opened_at));
    projects
}

/// Records a project as the most recently opened one and returns the new list.
pub fn record(project: &Project) -> Vec<RecentProject> {
    let mut projects = load();
    let path = project.root().to_path_buf();
    projects.retain(|p| p.path != path);
    projects.insert(0, recent_entry(project, Utc::now().timestamp()));
    projects.truncate(MAX_RECENTS);
    write_file(&projects);
    projects
}

/// Removes a project from the recent list (e.g. after deleting it).
pub fn forget(path: &Path) {
    let mut projects = read_file();
    projects.retain(|project| project.path != path);
    write_file(&projects);
}

fn recent_entry(project: &Project, opened_at: i64) -> RecentProject {
    let detail = if project.template.id == "poem" {
        let poems = project
            .outline()
            .iter()
            .filter(|(_, node)| node.kind == NodeKind::Poem)
            .count();
        format!("{poems} poem{}", if poems == 1 { "" } else { "s" })
    } else {
        format!("{} words", format_count(project.total_words()))
    };
    RecentProject {
        path: project.root().to_path_buf(),
        title: project.book.title.clone(),
        template: project.template.name.clone(),
        detail,
        opened_at,
    }
}

/// Existing `.nugget` packages in `~/Documents/Nugget`.
fn scan_documents() -> Vec<RecentProject> {
    let dir = crate::paths::documents_dir().join("Nugget");
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut projects = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("nugget") {
            continue;
        }
        if !path.join("book.toml").exists() {
            continue;
        }
        let Ok(project) = Project::open(&path) else {
            continue;
        };
        let opened_at = fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or_else(|| Utc::now().timestamp());
        projects.push(recent_entry(&project, opened_at));
    }
    projects
}

fn read_file() -> Vec<RecentProject> {
    fs::read_to_string(path())
        .ok()
        .and_then(|text| serde_json::from_str::<RecentsFile>(&text).ok())
        .map(|file| file.projects)
        .unwrap_or_default()
}

fn write_file(projects: &[RecentProject]) {
    let file = RecentsFile {
        projects: projects.to_vec(),
    };
    if let Ok(text) = serde_json::to_string_pretty(&file) {
        let _ = fs::write(path(), text);
    }
}

fn path() -> PathBuf {
    crate::paths::config_dir().join("recent.json")
}

/// How many `.nugget` packages are in the library folder.
pub fn library_count() -> usize {
    let directory = crate::paths::documents_dir().join("Nugget");
    let Ok(entries) = fs::read_dir(directory) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| {
            let path = entry.path();
            path.extension().and_then(|ext| ext.to_str()) == Some("nugget")
                && path.join("book.toml").exists()
        })
        .count()
}
