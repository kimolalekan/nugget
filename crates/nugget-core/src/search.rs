//! Whole-book search. Chapters are small, so a straight scan is fast enough.

use ulid::Ulid;

use crate::error::CoreError;
use crate::project::Project;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub node: Ulid,
    pub node_title: String,
    /// Byte offset of the match in the node's text.
    pub offset: usize,
    pub excerpt: String,
}

/// Case-insensitive search across every node's text.
pub fn search(project: &Project, query: &str) -> Result<Vec<SearchHit>, CoreError> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(Vec::new());
    }
    let mut hits = Vec::new();
    for node in project.text_nodes() {
        if !project.doc_path(node.id).exists() {
            continue;
        }
        let text = project.load_doc(node.id)?.text();
        let lower = text.to_lowercase();
        // Lowercasing can change byte lengths; only trust offsets when it didn't.
        let same_len = lower.len() == text.len();
        for (ix, _) in lower.match_indices(&needle) {
            let offset = if same_len { ix } else { 0 };
            hits.push(SearchHit {
                node: node.id,
                node_title: node.title.clone(),
                offset,
                excerpt: excerpt(&text, offset, needle.len()),
            });
        }
    }
    Ok(hits)
}

fn excerpt(text: &str, at: usize, len: usize) -> String {
    let mut start = at.saturating_sub(40);
    while !text.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (at + len + 60).min(text.len());
    while !text.is_char_boundary(end) {
        end += 1;
    }
    text[start..end].replace('\n', " ").trim().to_string()
}
