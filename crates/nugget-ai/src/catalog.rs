//! The structured reply catalog shared by the assistant sidebar and inline
//! rewrites.
//!
//! The model may only return components from this list. Keeping the catalog
//! small lets the UI stay in control of what can happen to the manuscript.

use serde::{Deserialize, Serialize};

/// A before/after pair attached to an [`Component::Issue`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Fix {
    pub original: String,
    pub replacement: String,
}

/// One proofreading fix, kept separate from the sidebar's edit cards so the
/// app can show and apply each correction on its own.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CorrectionItem {
    pub paragraph: String,
    pub original: String,
    pub corrected: String,
    #[serde(default)]
    pub reason: String,
}

/// One actionable piece of an assistant reply.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Component {
    Text {
        text: String,
    },
    Edit {
        paragraph: String,
        original: String,
        replacement: String,
        #[serde(default)]
        reason: String,
    },
    /// One isolated proofreading correction.
    Correction {
        paragraph: String,
        original: String,
        corrected: String,
        #[serde(default)]
        reason: String,
    },
    Insert {
        #[serde(default)]
        paragraph: Option<String>,
        #[serde(default)]
        at_cursor: bool,
        text: String,
    },
    Issue {
        paragraph: String,
        quote: String,
        problem: String,
        #[serde(default)]
        fix: Option<Fix>,
    },
    Questions {
        #[serde(default)]
        paragraph: Option<String>,
        questions: Vec<String>,
    },
    Options {
        paragraph: String,
        original: String,
        options: Vec<String>,
    },
}

impl Component {
    pub fn has_change(&self) -> bool {
        matches!(
            self,
            Component::Edit { .. }
                | Component::Correction { .. }
                | Component::Insert { .. }
                | Component::Issue { fix: Some(_), .. }
                | Component::Options { .. }
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Reply {
    pub components: Vec<Component>,
}

impl Reply {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            components: vec![Component::Text { text: text.into() }],
        }
    }
}

/// Parses a model reply into the catalog, tolerating code fences and a short
/// preface the way real providers often add despite instructions.
pub fn parse_reply(raw: &str) -> Option<Reply> {
    parse_json_reply(raw).and_then(non_empty)
}

/// Parses a reply without rejecting an empty component list. Proofreading
/// returns no components when there is nothing to fix.
fn parse_json_reply(raw: &str) -> Option<Reply> {
    let mut text = raw.trim();
    if let Some(rest) = text.strip_prefix("```json") {
        text = rest;
    } else if let Some(rest) = text.strip_prefix("```") {
        text = rest;
    }
    if let Some(rest) = text.strip_suffix("```") {
        text = rest;
    }
    let text = text.trim();

    if let Ok(reply) = serde_json::from_str::<Reply>(text) {
        return Some(reply);
    }

    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if start >= end {
        return None;
    }
    serde_json::from_str::<Reply>(&text[start..=end]).ok()
}

/// Extracts proofreading corrections, accepting both `correction` components
/// and older `edit` components. Returns an empty list when there is nothing to
/// fix, so callers can show "No corrections needed".
pub fn parse_corrections(raw: &str) -> Vec<CorrectionItem> {
    let components = if let Some(reply) = parse_json_reply(raw) {
        reply.components
    } else if let Some(items) = parse_correction_array(raw) {
        items
    } else {
        return Vec::new();
    };
    components
        .into_iter()
        .filter_map(|component| match component {
            Component::Correction {
                paragraph,
                original,
                corrected,
                reason,
            } => Some(CorrectionItem {
                paragraph,
                original,
                corrected,
                reason,
            }),
            Component::Edit {
                paragraph,
                original,
                replacement,
                reason,
            } => Some(CorrectionItem {
                paragraph,
                original,
                corrected: replacement,
                reason,
            }),
            _ => None,
        })
        .collect()
}

fn parse_correction_array(raw: &str) -> Option<Vec<Component>> {
    let text = raw.trim();
    let start = text.find('[')?;
    let end = text.rfind(']')?;
    if start >= end {
        return None;
    }
    serde_json::from_str::<Vec<Component>>(&text[start..=end]).ok()
}

fn non_empty(reply: Reply) -> Option<Reply> {
    (!reply.components.is_empty()).then_some(reply)
}

/// The catalog as the prompt shows it to the model.
pub const CATALOG: &str = r#"Reply with one JSON object and nothing else:
{"components":[ ... ]}

Allowed components (no other types or fields):
{"type":"text","text":"a plain answer"}
{"type":"edit","paragraph":"p3","original":"exact current text","replacement":"new text","reason":"short reason"}
{"type":"correction","paragraph":"p3","original":"teh","corrected":"the","reason":"typo"}
{"type":"insert","paragraph":"p3","at_cursor":false,"text":"new paragraphs"}
{"type":"issue","paragraph":"p3","quote":"exact quoted text","problem":"what is wrong","fix":null}
{"type":"issue","paragraph":"p3","quote":"exact quoted text","problem":"what is wrong","fix":{"original":"text to replace","replacement":"replacement"}}
{"type":"questions","paragraph":"p3","questions":["question one","question two"]}
{"type":"options","paragraph":"p3","original":"exact current text","options":["option one","option two"]}

Always refer to paragraphs by the IDs in the chapter text (p1, p2, ...).
Never use line numbers or character positions.
Return 2–3 questions or options where asked. A reply may contain several components."#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_fenced_json() {
        let raw = r#"{"components":[{"type":"text","text":"Hello"}]}"#;
        assert_eq!(parse_reply(raw).unwrap().components.len(), 1);

        let fenced = format!("```json\n{raw}\n```");
        assert_eq!(parse_reply(&fenced).unwrap().components.len(), 1);

        let chatty = format!("Here you go:\n{raw}\nHope that helps.");
        assert_eq!(parse_reply(&chatty).unwrap().components.len(), 1);
    }

    #[test]
    fn rejects_empty_or_invalid() {
        assert!(parse_reply("not json").is_none());
        assert!(parse_reply(r#"{"components":[]}"#).is_none());
    }

    #[test]
    fn parses_corrections_and_allows_none() {
        let raw = r#"{"components":[
            {"type":"correction","paragraph":"p2","original":"teh","corrected":"the","reason":"typo"},
            {"type":"text","text":"ignore me"}
        ]}"#;
        let fixes = parse_corrections(raw);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].paragraph, "p2");
        assert_eq!(fixes[0].original, "teh");
        assert_eq!(fixes[0].corrected, "the");
        assert!(parse_corrections(r#"{"components":[]}"#).is_empty());
        assert!(parse_corrections("not json").is_empty());
    }

    #[test]
    fn accepts_a_bare_correction_array() {
        let raw = r#"[{"type":"correction","paragraph":"p1","original":"recieve","corrected":"receive","reason":"spelling"}]"#;
        let fixes = parse_corrections(raw);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].corrected, "receive");
    }
}
