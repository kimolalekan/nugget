//! Expression tags: plain-text performance directions such as `[laugh]` or
//! `[short pause]` that stay in the manuscript but can be rendered as pills,
//! turned into stage directions, or voiced by a speech provider.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::schema::{Block, BlockKind, Span};

/// The section of the expression picker a tag belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TagGroup {
    Pauses,
    Reactions,
    Delivery,
}

impl TagGroup {
    pub const ALL: [TagGroup; 3] = [TagGroup::Pauses, TagGroup::Reactions, TagGroup::Delivery];

    pub fn label(self) -> &'static str {
        match self {
            TagGroup::Pauses => "Pauses",
            TagGroup::Reactions => "Reactions",
            TagGroup::Delivery => "Delivery",
        }
    }
}

/// One known expression tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpressionTag {
    /// Canonical text inside the brackets, lowercase with single spaces.
    pub name: &'static str,
    pub group: TagGroup,
    /// How the tag appears when exported as a stage direction.
    pub stage_direction: &'static str,
    /// Style wording for Gemini Voice.
    pub gemini: &'static str,
    /// Audio tag for ElevenLabs.
    pub elevenlabs: &'static str,
}

/// Every tag Nugget recognises. Unknown bracketed text is left alone, so
/// authors can use square brackets for other purposes.
pub const EXPRESSION_TAGS: &[ExpressionTag] = &[
    ExpressionTag {
        name: "short pause",
        group: TagGroup::Pauses,
        stage_direction: "a short pause",
        gemini: "short pause",
        elevenlabs: "[short pause]",
    },
    ExpressionTag {
        name: "pause",
        group: TagGroup::Pauses,
        stage_direction: "a pause",
        gemini: "pause",
        elevenlabs: "[pause]",
    },
    ExpressionTag {
        name: "long pause",
        group: TagGroup::Pauses,
        stage_direction: "a long pause",
        gemini: "long pause",
        elevenlabs: "[long pause]",
    },
    ExpressionTag {
        name: "laugh",
        group: TagGroup::Reactions,
        stage_direction: "laughs",
        gemini: "laughing",
        elevenlabs: "[laughs]",
    },
    ExpressionTag {
        name: "chuckle",
        group: TagGroup::Reactions,
        stage_direction: "chuckles",
        gemini: "chuckling",
        elevenlabs: "[chuckles]",
    },
    ExpressionTag {
        name: "sigh",
        group: TagGroup::Reactions,
        stage_direction: "sighs",
        gemini: "sighing",
        elevenlabs: "[sighs]",
    },
    ExpressionTag {
        name: "gasp",
        group: TagGroup::Reactions,
        stage_direction: "gasps",
        gemini: "gasping",
        elevenlabs: "[gasps]",
    },
    ExpressionTag {
        name: "breath",
        group: TagGroup::Reactions,
        stage_direction: "breathes",
        gemini: "taking a breath",
        elevenlabs: "[breath]",
    },
    ExpressionTag {
        name: "cry",
        group: TagGroup::Reactions,
        stage_direction: "cries",
        gemini: "crying",
        elevenlabs: "[crying]",
    },
    ExpressionTag {
        name: "scream",
        group: TagGroup::Reactions,
        stage_direction: "screams",
        gemini: "screaming",
        elevenlabs: "[screams]",
    },
    ExpressionTag {
        name: "whisper",
        group: TagGroup::Delivery,
        stage_direction: "whispers",
        gemini: "whispering",
        elevenlabs: "[whispers]",
    },
    ExpressionTag {
        name: "softly",
        group: TagGroup::Delivery,
        stage_direction: "speaks softly",
        gemini: "softly",
        elevenlabs: "[softly]",
    },
    ExpressionTag {
        name: "loudly",
        group: TagGroup::Delivery,
        stage_direction: "speaks loudly",
        gemini: "loudly",
        elevenlabs: "[loudly]",
    },
    ExpressionTag {
        name: "slowly",
        group: TagGroup::Delivery,
        stage_direction: "speaks slowly",
        gemini: "slowly",
        elevenlabs: "[slowly]",
    },
    ExpressionTag {
        name: "quickly",
        group: TagGroup::Delivery,
        stage_direction: "speaks quickly",
        gemini: "quickly",
        elevenlabs: "[quickly]",
    },
    ExpressionTag {
        name: "excited",
        group: TagGroup::Delivery,
        stage_direction: "sounds excited",
        gemini: "excited",
        elevenlabs: "[excited]",
    },
    ExpressionTag {
        name: "sad",
        group: TagGroup::Delivery,
        stage_direction: "sounds sad",
        gemini: "sad",
        elevenlabs: "[sad]",
    },
    ExpressionTag {
        name: "angry",
        group: TagGroup::Delivery,
        stage_direction: "sounds angry",
        gemini: "angry",
        elevenlabs: "[angry]",
    },
    ExpressionTag {
        name: "calm",
        group: TagGroup::Delivery,
        stage_direction: "sounds calm",
        gemini: "calm",
        elevenlabs: "[calm]",
    },
    ExpressionTag {
        name: "tender",
        group: TagGroup::Delivery,
        stage_direction: "sounds tender",
        gemini: "tender",
        elevenlabs: "[tender]",
    },
];

/// A recognised tag inside a piece of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagOccurrence {
    /// Byte range including the brackets.
    pub range: Range<usize>,
    pub tag: &'static ExpressionTag,
}

/// How expression tags are handled when a book is exported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TagExportMode {
    /// Drop the tags from the exported text.
    #[default]
    Remove,
    /// Keep the tags as written (normalising spacing and case).
    Keep,
    /// Turn tags into parenthetical stage directions.
    StageDirections,
}

impl TagExportMode {
    pub const ALL: [TagExportMode; 3] = [
        TagExportMode::Remove,
        TagExportMode::Keep,
        TagExportMode::StageDirections,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TagExportMode::Remove => "Remove",
            TagExportMode::Keep => "Keep",
            TagExportMode::StageDirections => "As stage directions",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            TagExportMode::Remove => "Tags stay in the manuscript but not in exports",
            TagExportMode::Keep => "Leave [tags] in the exported text",
            TagExportMode::StageDirections => "Write tags as (stage directions)",
        }
    }
}

/// Normalises the inside of a bracket pair: trimmed, lowercase, single spaces.
pub fn normalize_tag_name(raw: &str) -> String {
    raw.split_whitespace()
        .map(|word| word.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Looks up a tag by the text inside its brackets.
pub fn lookup(raw: &str) -> Option<&'static ExpressionTag> {
    let name = normalize_tag_name(raw);
    EXPRESSION_TAGS.iter().find(|tag| tag.name == name)
}

/// Looks up a canonical tag name.
pub fn by_name(name: &str) -> Option<&'static ExpressionTag> {
    EXPRESSION_TAGS.iter().find(|tag| tag.name == name)
}

/// Every recognised tag in `text`, in reading order.
/// Text for display: recognised tags shown as `(sigh)` rather than
/// `[sigh]`, plus the byte range of each tag in the result. Lengths are
/// unchanged, so ranges match the original text too.
pub fn parenthesized(text: &str) -> (String, Vec<std::ops::Range<usize>>) {
    let found = occurrences(text);
    if found.is_empty() {
        return (text.to_string(), Vec::new());
    }
    let mut bytes = text.as_bytes().to_vec();
    for occurrence in &found {
        bytes[occurrence.range.start] = b'(';
        bytes[occurrence.range.end - 1] = b')';
    }
    let shown = String::from_utf8(bytes).unwrap_or_else(|_| text.to_string());
    (shown, found.into_iter().map(|o| o.range).collect())
}

pub fn occurrences(text: &str) -> Vec<TagOccurrence> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'[' {
            if let Some(close) = close_bracket(bytes, index + 1) {
                if let Some(tag) = lookup(&text[index + 1..close]) {
                    found.push(TagOccurrence {
                        range: index..close + 1,
                        tag,
                    });
                    index = close + 1;
                    continue;
                }
            }
        }
        index += 1;
    }
    found
}

fn close_bracket(bytes: &[u8], from: usize) -> Option<usize> {
    for (offset, byte) in bytes[from..].iter().enumerate() {
        match *byte {
            b']' => return Some(from + offset),
            b'[' | b'\n' | b'\r' => return None,
            // LINE_BREAK (soft break) also ends a tag.
            0x0b => return None,
            _ => {}
        }
    }
    None
}

/// Replaces every recognised tag with its provider or export form.
pub fn rewrite_tags(text: &str, mode: TagExportMode) -> String {
    let found = occurrences(text);
    if found.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for occurrence in found {
        out.push_str(&text[last..occurrence.range.start]);
        out.push_str(&export_replacement(occurrence.tag, mode));
        last = occurrence.range.end;
    }
    out.push_str(&text[last..]);
    out
}

fn export_replacement(tag: &ExpressionTag, mode: TagExportMode) -> String {
    match mode {
        TagExportMode::Remove => String::new(),
        TagExportMode::Keep => format!("[{}]", tag.name),
        TagExportMode::StageDirections => format!("({})", tag.stage_direction),
    }
}

/// Rewrites a block's tags and remaps its formatting spans.
pub fn rewrite_block(block: &Block, mode: TagExportMode) -> Block {
    let found = occurrences(&block.text);
    if found.is_empty() {
        return block.clone();
    }
    let replacements: Vec<(Range<usize>, String)> = found
        .into_iter()
        .map(|occurrence| (occurrence.range, export_replacement(occurrence.tag, mode)))
        .collect();

    let mut text = String::with_capacity(block.text.len());
    let mut last = 0;
    for (range, replacement) in &replacements {
        text.push_str(&block.text[last..range.start]);
        text.push_str(replacement);
        last = range.end;
    }
    text.push_str(&block.text[last..]);
    let spans = remap_spans(&block.spans, &replacements);
    let mut rewritten = block.clone();
    rewritten.text = text;
    rewritten.spans = spans;
    rewritten
}

/// Whether a block disappears from a tag-free manuscript. Empty paragraphs
/// already vanish; a poem line that held only tags becomes an unwanted gap.
pub fn empty_without_tags(kind: BlockKind, text: &str) -> bool {
    match kind {
        BlockKind::Paragraph => rewrite_tags(text, TagExportMode::Remove).trim().is_empty(),
        BlockKind::Poem => {
            !text.is_empty() && rewrite_tags(text, TagExportMode::Remove).trim().is_empty()
        }
        _ => false,
    }
}

/// True when the block contains at least one recognised tag.
pub fn has_tags(text: &str) -> bool {
    !occurrences(text).is_empty()
}

/// Puts tags an AI reply dropped back near their original words.
///
/// Returns the repaired text and whether any tag could not be placed with
/// confidence. Unambiguous tags are restored even when another one is
/// ambiguous.
pub fn restore_missing_tags(original: &str, replacement: &str) -> (String, bool) {
    let original_tags = occurrences(original);
    if original_tags.is_empty() {
        return (replacement.to_string(), false);
    }
    let replacement_tags = occurrences(replacement);
    let missing = missing_occurrences(&original_tags, &replacement_tags);
    if missing.is_empty() {
        return (replacement.to_string(), false);
    }
    let original_words = split_words(original);
    let replacement_words = split_words(replacement);
    let aligned = if original_words.len().saturating_mul(replacement_words.len()) <= 300_000 {
        Some(word_alignment(&original_words, &replacement_words))
    } else {
        None
    };
    let Some(aligned) = aligned else {
        return (replacement.to_string(), true);
    };

    let mut insertions: Vec<(usize, usize, String)> = Vec::new();
    let mut ambiguous = false;
    for (order, occurrence) in missing.into_iter().enumerate() {
        let text = format!("[{}]", occurrence.tag.name);
        match insertion_point(
            original,
            &occurrence,
            &original_words,
            &replacement_words,
            &aligned,
            replacement.len(),
        ) {
            Some(position) => insertions.push((position, order, text)),
            None => ambiguous = true,
        }
    }
    insertions.sort_by_key(|(position, order, _)| (*position, *order));
    let mut repaired = replacement.to_string();
    let mut shift = 0usize;
    for (position, _, text) in insertions {
        let at = (position + shift).min(repaired.len());
        let before = repaired[..at].chars().next_back();
        let after = repaired[at..].chars().next();
        let mut insert = String::new();
        if before.is_some_and(|ch| !ch.is_whitespace()) {
            insert.push(' ');
        }
        insert.push_str(&text);
        if after.is_some_and(|ch| !ch.is_whitespace()) {
            insert.push(' ');
        }
        repaired.insert_str(at, &insert);
        shift += insert.len();
    }
    (repaired, ambiguous)
}

fn missing_occurrences(
    original: &[TagOccurrence],
    replacement: &[TagOccurrence],
) -> Vec<TagOccurrence> {
    let mut budget: Vec<(&'static str, usize)> = Vec::new();
    for occurrence in original {
        if let Some(entry) = budget
            .iter_mut()
            .find(|(name, _)| *name == occurrence.tag.name)
        {
            entry.1 += 1;
        } else {
            budget.push((occurrence.tag.name, 1));
        }
    }
    for occurrence in replacement {
        if let Some(entry) = budget
            .iter_mut()
            .find(|(name, _)| *name == occurrence.tag.name)
        {
            entry.1 = entry.1.saturating_sub(1);
        }
    }
    let mut missing = Vec::new();
    for occurrence in original.iter().rev() {
        if let Some(entry) = budget
            .iter_mut()
            .find(|(name, _)| *name == occurrence.tag.name)
            && entry.1 > 0
        {
            entry.1 -= 1;
            missing.push(occurrence.clone());
        }
    }
    missing.reverse();
    missing
}

struct Word {
    range: Range<usize>,
    key: String,
}

fn split_words(text: &str) -> Vec<Word> {
    let mut words = Vec::new();
    let mut start = None;
    for (index, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some(begin) = start.take() {
                push_word(&mut words, text, begin..index);
            }
        } else if start.is_none() {
            start = Some(index);
        }
    }
    if let Some(begin) = start {
        push_word(&mut words, text, begin..text.len());
    }
    words
}

fn push_word(words: &mut Vec<Word>, text: &str, range: Range<usize>) {
    let raw = &text[range.clone()];
    let key = raw
        .trim_matches(|ch: char| !ch.is_alphanumeric())
        .to_lowercase();
    if !key.is_empty() {
        words.push(Word { range, key });
    }
}

/// Maps each original word to the replacement word it was kept as.
fn word_alignment(original: &[Word], replacement: &[Word]) -> Vec<Option<usize>> {
    let n = original.len();
    let m = replacement.len();
    let mut table = vec![vec![0u32; m + 1]; n + 1];
    for i in 1..=n {
        for j in 1..=m {
            table[i][j] = if original[i - 1].key == replacement[j - 1].key {
                table[i - 1][j - 1] + 1
            } else {
                table[i - 1][j].max(table[i][j - 1])
            };
        }
    }
    let mut aligned = vec![None; n];
    let (mut i, mut j) = (n, m);
    while i > 0 && j > 0 {
        if original[i - 1].key == replacement[j - 1].key {
            aligned[i - 1] = Some(j - 1);
            i -= 1;
            j -= 1;
        } else if table[i - 1][j] >= table[i][j - 1] {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    aligned
}

fn insertion_point(
    original: &str,
    occurrence: &TagOccurrence,
    original_words: &[Word],
    replacement_words: &[Word],
    aligned: &[Option<usize>],
    replacement_len: usize,
) -> Option<usize> {
    let before = original_words.iter().enumerate().rfind(|(_, word)| {
        word.range.end <= occurrence.range.start && !is_tag_word(original, word)
    });
    let after = original_words
        .iter()
        .enumerate()
        .find(|(_, word)| word.range.start >= occurrence.range.end && !is_tag_word(original, word));
    if let Some((index, _)) = before
        && let Some(target) = aligned[index]
    {
        return Some(replacement_words[target].range.end);
    }
    if let Some((index, _)) = after
        && let Some(target) = aligned[index]
    {
        return Some(replacement_words[target].range.start);
    }
    if before.is_none() {
        return Some(0);
    }
    if after.is_none() {
        return Some(replacement_len);
    }
    let at_start = original[..occurrence.range.start].trim().is_empty();
    if at_start {
        return Some(0);
    }
    let at_end = original[occurrence.range.end..].trim().is_empty();
    if at_end {
        return Some(replacement_len);
    }
    None
}

fn is_tag_word(original: &str, word: &Word) -> bool {
    let text = &original[word.range.clone()];
    text.starts_with('[') && text.ends_with(']')
}

fn remap_spans(spans: &[Span], replacements: &[(Range<usize>, String)]) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::with_capacity(spans.len());
    for span in spans {
        let start = map_offset(span.range.start, false, replacements);
        let end = map_offset(span.range.end, true, replacements);
        if start >= end {
            continue;
        }
        if let Some(last) = out.last_mut()
            && last.marks == span.marks
            && last.range.end == start
        {
            last.range.end = end;
            continue;
        }
        out.push(Span {
            range: start..end,
            marks: span.marks.clone(),
        });
    }
    out
}

fn map_offset(offset: usize, is_end: bool, replacements: &[(Range<usize>, String)]) -> usize {
    let mut delta: isize = 0;
    for (range, replacement) in replacements {
        if offset >= range.end {
            delta += replacement.len() as isize - range.len() as isize;
            continue;
        }
        if offset > range.start {
            // The offset falls inside a replaced tag. Snap to the edge.
            return if is_end {
                (range.start as isize + delta + replacement.len() as isize).max(0) as usize
            } else {
                (range.start as isize + delta).max(0) as usize
            };
        }
        break;
    }
    (offset as isize + delta).max(0) as usize
}

#[cfg(test)]
mod tests {
    #[test]
    fn parenthesized_keeps_offsets() {
        let (shown, ranges) = parenthesized("A [sigh] and [4] [whisper]");
        assert_eq!(shown, "A (sigh) and [4] (whisper)");
        assert_eq!(ranges, vec![2..8, 17..26]);
    }

    use super::*;

    fn paragraph(text: &str) -> Block {
        Block {
            kind: BlockKind::Paragraph,
            indent: 0,
            text: text.into(),
            spans: vec![Span {
                range: 0..text.len(),
                marks: Default::default(),
            }],
            range: 0..text.len(),
            image: None,
        }
    }

    #[test]
    fn recognises_tags_with_extra_spaces_and_case() {
        let found = occurrences("Hello [  SHORT   pause ] and [Laugh].");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].tag.name, "short pause");
        assert_eq!(found[1].tag.name, "laugh");
        assert_eq!(
            &"Hello [  SHORT   pause ]"[found[0].range.clone()],
            "[  SHORT   pause ]"
        );
    }

    #[test]
    fn ignores_unknown_and_malformed_brackets() {
        assert!(occurrences("[unknown] [laugh [sigh] []").len() == 1);
        let found = occurrences("[laugh\nmore] [pause]");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].tag.name, "pause");
    }

    #[test]
    fn export_modes_rewrite_tags() {
        let text = "She waited [short pause] and [laugh]ed.";
        assert_eq!(
            rewrite_tags(text, TagExportMode::Remove),
            "She waited  and ed."
        );
        assert_eq!(
            rewrite_tags(text, TagExportMode::Keep),
            "She waited [short pause] and [laugh]ed."
        );
        assert_eq!(
            rewrite_tags(text, TagExportMode::StageDirections),
            "She waited (a short pause) and (laughs)ed."
        );
    }

    #[test]
    fn keeps_formatting_around_removed_tags() {
        let mut block = paragraph("One [laugh] two");
        block.spans = vec![
            Span {
                range: 0..4,
                marks: Default::default(),
            },
            Span {
                range: 4..11,
                marks: Default::default(),
            },
            Span {
                range: 11..15,
                marks: Default::default(),
            },
        ];
        let rewritten = rewrite_block(&block, TagExportMode::Remove);
        assert_eq!(rewritten.text, "One  two");
        assert_eq!(rewritten.spans.len(), 1);
        assert_eq!(rewritten.spans[0].range, 0..8);
    }

    #[test]
    fn tag_only_paragraphs_and_poem_lines_are_empty_without_tags() {
        assert!(empty_without_tags(BlockKind::Paragraph, "[laugh]"));
        assert!(!empty_without_tags(
            BlockKind::Paragraph,
            "[laugh] still here"
        ));
        assert!(empty_without_tags(BlockKind::Poem, "[long pause]"));
        assert!(!empty_without_tags(BlockKind::Poem, ""));
        assert!(!empty_without_tags(BlockKind::Quote, "[laugh]"));
    }

    #[test]
    fn restores_a_dropped_tag_between_its_original_words() {
        let (text, changed) =
            restore_missing_tags("She [laugh] waited by the door.", "She waited by the door.");
        assert_eq!(text, "She [laugh] waited by the door.");
        assert!(!changed);
    }

    #[test]
    fn restores_a_tag_at_the_start_or_end() {
        let (text, changed) = restore_missing_tags("[whisper] Hello there.", "Hello there.");
        assert_eq!(text, "[whisper] Hello there.");
        assert!(!changed);

        let (text, changed) = restore_missing_tags("Hello there. [laugh]", "Hello there.");
        assert_eq!(text, "Hello there. [laugh]");
        assert!(!changed);
    }

    #[test]
    fn flags_tags_that_cannot_be_placed() {
        let (text, changed) =
            restore_missing_tags("one [laugh] two", "a completely different sentence");
        assert_eq!(text, "a completely different sentence");
        assert!(changed);
    }

    #[test]
    fn leaves_a_reply_that_kept_every_tag_alone() {
        let (text, changed) = restore_missing_tags("[laugh] Hello [sigh].", "[laugh] Hi [sigh].");
        assert_eq!(text, "[laugh] Hi [sigh].");
        assert!(!changed);
    }
}
