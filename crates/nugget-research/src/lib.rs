//! The research library: sources with citation data, linked to chapters,
//! imported from Zotero (CSL-JSON export, which Better BibTeX and Zotero's
//! own "Export Library…" both produce) and formatted for citations.

use std::fs;
use std::path::PathBuf;

use nugget_core::{CoreError, Project, Ulid, write_atomic};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Author {
    pub family: String,
    #[serde(default)]
    pub given: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Source {
    pub id: Ulid,
    /// "book", "article", "web", "chapter"...
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub authors: Vec<Author>,
    #[serde(default)]
    pub year: Option<i32>,
    #[serde(default)]
    pub container: String,
    #[serde(default)]
    pub publisher: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub doi: String,
    /// The Zotero/CSL item key this came from, for re-syncing.
    #[serde(default)]
    pub citation_key: String,
    /// Chapters this source supports.
    #[serde(default)]
    pub linked_nodes: Vec<Ulid>,
    #[serde(default)]
    pub notes: String,
}

impl Source {
    /// "Loewenstein 1994" style label for inline citations.
    pub fn short_label(&self) -> String {
        let names = match self.authors.as_slice() {
            [] => self.title.clone(),
            [a] => a.family.clone(),
            [a, b] => format!("{} and {}", a.family, b.family),
            [a, ..] => format!("{} et al.", a.family),
        };
        match self.year {
            Some(y) => format!("{names} {y}"),
            None => names,
        }
    }

    /// A bibliography entry in a Chicago-like author–date style.
    pub fn bibliography_entry(&self) -> String {
        let authors = match self.authors.as_slice() {
            [] => String::new(),
            [first, rest @ ..] => {
                let mut s = if first.given.is_empty() {
                    first.family.clone()
                } else {
                    format!("{}, {}", first.family, first.given)
                };
                for (i, a) in rest.iter().enumerate() {
                    let sep = if i + 1 == rest.len() { ", and " } else { ", " };
                    s.push_str(sep);
                    s.push_str(format!("{} {}", a.given, a.family).trim());
                }
                let mut s = s.trim_end_matches('.').to_string();
                s.push_str(". ");
                s
            }
        };
        let year = self.year.map(|y| format!("{y}. ")).unwrap_or_default();
        let mut entry = format!("{authors}{year}");
        if self.container.is_empty() {
            entry.push_str(&format!("*{}*.", self.title));
        } else {
            entry.push_str(&format!("“{}.” *{}*.", self.title, self.container));
        }
        if !self.publisher.is_empty() {
            entry.push_str(&format!(" {}.", self.publisher));
        }
        if !self.doi.is_empty() {
            entry.push_str(&format!(" https://doi.org/{}.", self.doi));
        } else if !self.url.is_empty() {
            entry.push_str(&format!(" {}.", self.url));
        }
        entry
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Library {
    pub sources: Vec<Source>,
    #[serde(skip)]
    path: PathBuf,
}

impl Library {
    pub fn load(project: &Project) -> Result<Self, CoreError> {
        let path = project.root().join("notes").join("library.json");
        let mut lib: Library = if path.exists() {
            let text = fs::read_to_string(&path).map_err(|source| CoreError::Io {
                path: path.clone(),
                source,
            })?;
            serde_json::from_str(&text)?
        } else {
            Library::default()
        };
        lib.path = path;
        Ok(lib)
    }

    pub fn save(&self) -> Result<(), CoreError> {
        let text = serde_json::to_string_pretty(self)?;
        write_atomic(&self.path, text.as_bytes())
    }

    pub fn for_node(&self, node: Ulid) -> Vec<&Source> {
        self.sources
            .iter()
            .filter(|s| s.linked_nodes.contains(&node))
            .collect()
    }

    /// Imports a CSL-JSON array, skipping items already present (by key).
    /// Returns how many were added.
    pub fn import_csl_json(&mut self, json: &str) -> Result<usize, CoreError> {
        let items: Vec<CslItem> = serde_json::from_str(json)?;
        let mut added = 0;
        for item in items {
            if !item.id.is_empty() && self.sources.iter().any(|s| s.citation_key == item.id) {
                continue;
            }
            self.sources.push(item.into_source());
            added += 1;
        }
        Ok(added)
    }

    /// The bibliography for the whole book, sorted by author.
    pub fn bibliography(&self) -> Vec<String> {
        let mut entries: Vec<String> = self
            .sources
            .iter()
            .map(Source::bibliography_entry)
            .collect();
        entries.sort_by_key(|e| e.to_lowercase());
        entries
    }
}

#[derive(Debug, Deserialize)]
struct CslItem {
    #[serde(default)]
    id: String,
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    author: Vec<CslName>,
    #[serde(default)]
    issued: Option<CslDate>,
    #[serde(rename = "container-title", default)]
    container: String,
    #[serde(default)]
    publisher: String,
    #[serde(rename = "URL", default)]
    url: String,
    #[serde(rename = "DOI", default)]
    doi: String,
}

#[derive(Debug, Deserialize)]
struct CslName {
    #[serde(default)]
    family: String,
    #[serde(default)]
    given: String,
    #[serde(default)]
    literal: String,
}

#[derive(Debug, Deserialize)]
struct CslDate {
    #[serde(rename = "date-parts", default)]
    date_parts: Vec<Vec<serde_json::Value>>,
}

impl CslItem {
    fn into_source(self) -> Source {
        let year = self
            .issued
            .and_then(|d| d.date_parts.into_iter().next())
            .and_then(|parts| parts.into_iter().next())
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            })
            .map(|y| y as i32);
        Source {
            id: Ulid::generate(),
            kind: self.kind,
            title: self.title,
            authors: self
                .author
                .into_iter()
                .map(|n| Author {
                    family: if n.family.is_empty() {
                        n.literal
                    } else {
                        n.family
                    },
                    given: n.given,
                })
                .collect(),
            year,
            container: self.container,
            publisher: self.publisher,
            url: self.url,
            doi: self.doi,
            citation_key: self.id,
            linked_nodes: Vec::new(),
            notes: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSL: &str = r#"[
      {"id":"loewenstein1994","type":"article-journal","title":"The Psychology of Curiosity: A Review and Reinterpretation",
       "author":[{"family":"Loewenstein","given":"George"}],"issued":{"date-parts":[[1994]]},
       "container-title":"Psychological Bulletin","DOI":"10.1037/0033-2909.116.1.75"},
      {"id":"berlyne1954","type":"article-journal","title":"A Theory of Human Curiosity",
       "author":[{"family":"Berlyne","given":"D. E."}],"issued":{"date-parts":[["1954"]]},
       "container-title":"British Journal of Psychology"}
    ]"#;

    #[test]
    fn imports_and_formats() {
        let mut lib = Library::default();
        assert_eq!(lib.import_csl_json(CSL).unwrap(), 2);
        assert_eq!(lib.import_csl_json(CSL).unwrap(), 0);
        assert_eq!(lib.sources[0].short_label(), "Loewenstein 1994");
        assert_eq!(lib.sources[1].year, Some(1954));
        let bib = lib.bibliography();
        assert!(bib[0].starts_with("Berlyne, D. E. 1954."));
        assert!(bib[1].contains("https://doi.org/10.1037/0033-2909.116.1.75"));
    }
}
