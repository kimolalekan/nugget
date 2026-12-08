//! Typing shortcuts: Markdown-style block prefixes and smart punctuation.
//!
//! Pure functions, so they are tested without a window. Templates can turn
//! rules off (the Poem template disables smart quotes, for example).

use nugget_doc::{BlockKind, LINE_BREAK};

/// Settings for the rules a template enables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputRules {
    pub block_prefixes: bool,
    pub smart_quotes: bool,
    pub smart_dashes: bool,
    /// Strip pasted reference markers such as `[4]` (off by default).
    pub remove_paste_markers: bool,
}

impl Default for InputRules {
    fn default() -> Self {
        Self {
            block_prefixes: true,
            smart_quotes: true,
            smart_dashes: true,
            remove_paste_markers: false,
        }
    }
}

impl InputRules {
    /// Poetry keeps punctuation exactly as typed.
    pub fn verbatim() -> Self {
        Self {
            block_prefixes: false,
            smart_quotes: false,
            smart_dashes: false,
            remove_paste_markers: false,
        }
    }
}

/// When a space is typed after `line_before_caret` at the start of a
/// paragraph, returns the block kind to convert to.
pub fn block_prefix(line_before_caret: &str) -> Option<BlockKind> {
    match line_before_caret {
        "#" => Some(BlockKind::Heading1),
        "##" => Some(BlockKind::Heading2),
        "###" => Some(BlockKind::Heading3),
        "-" | "*" | "•" => Some(BlockKind::Bullet),
        "1." | "1)" => Some(BlockKind::Ordered),
        ">" => Some(BlockKind::Quote),
        "[]" | "[ ]" => Some(BlockKind::Task),
        "[x]" => Some(BlockKind::TaskDone),
        _ => None,
    }
}

/// Screenplay: typing a space after one of these at the start of an action
/// line turns it into a scene heading.
pub fn is_scene_heading_prefix(line_before_caret: &str) -> bool {
    matches!(
        line_before_caret.to_ascii_lowercase().as_str(),
        "int." | "ext." | "int./ext." | "i/e." | "est."
    )
}

/// When Enter is pressed on a paragraph containing exactly this text, it
/// becomes a scene break.
pub fn is_scene_break_text(text: &str) -> bool {
    matches!(text.trim(), "---" | "***" | "* * *" | "⁂")
}

/// Replaces a typed straight quote with a curly one, based on the character
/// before the caret.
pub fn smart_quote(typed: &str, previous: Option<char>) -> Option<&'static str> {
    let opening = previous.is_none_or(|c| c.is_whitespace() || "([{\u{2014}\u{2013}-/".contains(c));
    match (typed, opening) {
        ("\"", true) => Some("\u{201C}"),
        ("\"", false) => Some("\u{201D}"),
        ("'", true) => Some("\u{2018}"),
        ("'", false) => Some("\u{2019}"),
        _ => None,
    }
}

/// When `-` is typed right after another `-`, the pair becomes an em dash.
pub fn is_dash_pair(typed: &str, previous: Option<char>) -> bool {
    typed == "-" && previous == Some('-')
}

/// Normalises pasted plain text for the block model.
///
/// - Line endings become `\n`.
/// - Leading and trailing blank lines are dropped.
/// - One or more blank lines start a new paragraph (a real block separator).
/// - Single line breaks inside a paragraph become soft breaks, so a single
///   line still inserts inline without splitting the block.
/// - Empty paragraphs are never produced.
/// - Reference markers like `[4]` are removed only when requested.
pub fn normalize_paste(text: &str, remove_reference_markers: bool) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = if remove_reference_markers {
        strip_reference_markers(&text)
    } else {
        text
    };
    let lines: Vec<&str> = text.lines().collect();
    let Some(start) = lines.iter().position(|line| !line.trim().is_empty()) else {
        return String::new();
    };
    let end = lines
        .iter()
        .rposition(|line| !line.trim().is_empty())
        .unwrap_or(start);
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut first_line = true;
    for line in &lines[start..=end] {
        if line.trim().is_empty() {
            if !current.is_empty() {
                paragraphs.push(current.join(&LINE_BREAK.to_string()));
                current.clear();
            }
        } else {
            let text = if first_line {
                line.trim()
            } else {
                line.trim_end()
            };
            first_line = false;
            current.push(text);
        }
    }
    if !current.is_empty() {
        paragraphs.push(current.join(&LINE_BREAK.to_string()));
    }
    paragraphs.join("\n")
}

/// Removes `[12]`-style reference markers without touching `[sic]` or links.
fn strip_reference_markers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '[' {
            let mut digits = String::new();
            while let Some(&next) = chars.peek() {
                if next.is_ascii_digit() {
                    digits.push(next);
                    chars.next();
                } else {
                    break;
                }
            }
            if !digits.is_empty() && chars.peek() == Some(&']') {
                chars.next();
                continue;
            }
            out.push('[');
            out.push_str(&digits);
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes() {
        assert_eq!(block_prefix("#"), Some(BlockKind::Heading1));
        assert_eq!(block_prefix("1."), Some(BlockKind::Ordered));
        assert_eq!(block_prefix("hello"), None);
    }

    #[test]
    fn quotes() {
        assert_eq!(smart_quote("\"", None), Some("\u{201C}"));
        assert_eq!(smart_quote("\"", Some('d')), Some("\u{201D}"));
        assert_eq!(smart_quote("'", Some('n')), Some("\u{2019}"));
        assert_eq!(smart_quote("'", Some(' ')), Some("\u{2018}"));
        assert_eq!(smart_quote("a", None), None);
    }

    #[test]
    fn scene_breaks() {
        assert!(is_scene_break_text("***"));
        assert!(is_scene_break_text(" --- "));
        assert!(!is_scene_break_text("--"));
    }

    #[test]
    fn paste_normalises_line_endings_and_paragraphs() {
        let out = normalize_paste("\r\n\n first\r\nsecond  \r\n\r\n\r\nthird\r\n", false);
        assert_eq!(out, format!("first{LINE_BREAK}second\nthird"));
        assert!(!out.contains("\n\n"));
    }

    #[test]
    fn paste_single_line_stays_inline() {
        assert_eq!(normalize_paste("one line", false), "one line");
        assert_eq!(normalize_paste("\n\none line\n\n", false), "one line");
    }

    #[test]
    fn paste_can_remove_reference_markers() {
        assert_eq!(normalize_paste("A claim [4].", false), "A claim [4].");
        assert_eq!(normalize_paste("A claim [4].", true), "A claim .");
        assert_eq!(
            normalize_paste("A [sic] note [12][13].", true),
            "A [sic] note ."
        );
    }
}
