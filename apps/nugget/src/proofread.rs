//! Proofreading helpers shared by the workspace UI and the assistant.
//!
//! Corrections are small, independent edits. Keeping the locating and chunking
//! rules here (and free of GPUI) makes them easy to test and keeps the editor
//! as the only thing that changes the document.

use std::ops::Range;

use nugget_doc::{Block, tags};
#[cfg(test)]
use nugget_doc::{ChapterDoc, Origin};

/// Where a correction is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CorrectionStatus {
    Pending,
    Applied,
    Rejected,
    /// The original text is no longer there, so applying it would be unsafe.
    Stale,
}

impl CorrectionStatus {
    pub(crate) fn is_pending(self) -> bool {
        self == CorrectionStatus::Pending
    }
}

/// One proofreading fix, resolved to a byte range in the chapter.
#[derive(Clone, Debug)]
pub(crate) struct ProofreadCorrection {
    /// 0-based block index, used to find the text again after edits.
    pub paragraph: usize,
    pub range: Range<usize>,
    pub original: String,
    pub corrected: String,
    pub reason: String,
    pub status: CorrectionStatus,
}

/// One paragraph included in a proofreading chunk.
#[derive(Clone, Debug)]
pub(crate) struct ChunkUnit {
    /// 0-based block index in the chapter.
    pub paragraph: usize,
    /// Where this unit's text starts in the chapter.
    pub doc_start: usize,
    pub text: String,
}

/// Longest chunk sent in one request. Long chapters are split at paragraph
/// boundaries so progress can be shown.
pub(crate) const CHUNK_CHARS: usize = 6_000;

/// Collects the paragraphs to proofread. `scope` limits the work to a
/// selection; `None` means the whole chapter.
pub(crate) fn units_for_scope(blocks: &[Block], scope: Option<&Range<usize>>) -> Vec<ChunkUnit> {
    let mut units = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        if block.text.trim().is_empty() {
            continue;
        }
        let (start, end) = match scope {
            Some(scope) => {
                if block.range.end <= scope.start || block.range.start >= scope.end {
                    continue;
                }
                (
                    scope.start.max(block.range.start),
                    scope.end.min(block.range.end),
                )
            }
            None => (block.range.start, block.range.end),
        };
        if start >= end {
            continue;
        }
        let local_start = start - block.range.start;
        let local_end = end - block.range.start;
        let Some(text) = block.text.get(local_start..local_end) else {
            continue;
        };
        units.push(ChunkUnit {
            paragraph: index,
            doc_start: start,
            text: text.to_string(),
        });
    }
    units
}

/// Splits paragraph units into request-sized chunks, never across a paragraph.
pub(crate) fn chunks(units: Vec<ChunkUnit>, limit: usize) -> Vec<Vec<ChunkUnit>> {
    let mut chunks = Vec::new();
    let mut current = Vec::new();
    let mut size = 0;
    for unit in units {
        let len = unit.text.len();
        if !current.is_empty() && size + len > limit {
            chunks.push(std::mem::take(&mut current));
            size = 0;
        }
        size += len;
        current.push(unit);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

/// Renders a chunk with the paragraph IDs the model understands.
pub(crate) fn render_chunk(units: &[ChunkUnit]) -> String {
    let mut out = String::new();
    for unit in units {
        out.push_str(&format!("[p{}] {}\n", unit.paragraph + 1, unit.text));
    }
    out
}

/// Finds `original` inside `paragraph` of the current document. Using the live
/// blocks means earlier accepted corrections don't invalidate later ranges.
pub(crate) fn locate(blocks: &[Block], paragraph: usize, original: &str) -> Option<Range<usize>> {
    if original.trim().is_empty() {
        return None;
    }
    let block = blocks.get(paragraph)?;
    let start = block.text.find(original)?;
    Some(block.range.start + start..block.range.start + start + original.len())
}

/// Whether a correction would touch an expression tag. Tag text is a
/// performance direction and must stay exactly as written.
pub(crate) fn touches_tag(text: &str, local: Range<usize>) -> bool {
    tags::occurrences(text)
        .iter()
        .any(|tag| tag.range.start < local.end && local.start < tag.range.end)
}

/// Applies one correction to a document, mirroring what the editor does.
/// Returns false and marks the correction stale when the text moved.
#[cfg(test)]
pub(crate) fn apply_to_doc(doc: &mut ChapterDoc, correction: &mut ProofreadCorrection) -> bool {
    let Some(range) = locate(&doc.blocks(), correction.paragraph, &correction.original) else {
        correction.status = CorrectionStatus::Stale;
        return false;
    };
    if doc.slice(range.clone()) != correction.original
        || correction.original == correction.corrected
    {
        correction.status = CorrectionStatus::Stale;
        return false;
    }
    match doc.replace(range, &correction.corrected, Origin::Ai) {
        Ok(_) => {
            correction.status = CorrectionStatus::Applied;
            true
        }
        Err(_) => {
            correction.status = CorrectionStatus::Stale;
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_with(text: &str) -> ChapterDoc {
        let mut doc = ChapterDoc::new();
        doc.insert(0, text, Origin::User).unwrap();
        doc
    }

    fn correction(paragraph: usize, original: &str, corrected: &str) -> ProofreadCorrection {
        ProofreadCorrection {
            paragraph,
            range: 0..0,
            original: original.to_string(),
            corrected: corrected.to_string(),
            reason: "typo".into(),
            status: CorrectionStatus::Pending,
        }
    }

    #[test]
    fn applies_a_single_correction() {
        let mut doc = doc_with("The teh cat sat.");
        let mut fix = correction(0, "teh", "the");
        assert!(apply_to_doc(&mut doc, &mut fix));
        assert_eq!(doc.text(), "The the cat sat.\n");
        assert_eq!(fix.status, CorrectionStatus::Applied);
    }

    #[test]
    fn accepts_all_in_one_pass() {
        let mut doc = doc_with("Their going too the shop.");
        let mut fixes = vec![
            correction(0, "Their", "They're"),
            correction(0, "too", "to"),
        ];
        for fix in &mut fixes {
            assert!(apply_to_doc(&mut doc, fix));
        }
        assert_eq!(doc.text(), "They're going to the shop.\n");
    }

    #[test]
    fn marks_a_correction_out_of_date_when_the_text_moved() {
        let mut doc = doc_with("The teh cat sat.");
        let mut fix = correction(0, "teh", "the");
        // The author fixed it (or edited the word) before accepting.
        doc.replace(4..7, "the", Origin::User).unwrap();
        assert!(!apply_to_doc(&mut doc, &mut fix));
        assert_eq!(fix.status, CorrectionStatus::Stale);
        assert_eq!(doc.text(), "The the cat sat.\n");
    }

    #[test]
    fn a_stale_correction_does_not_block_later_ones() {
        let mut doc = doc_with("Their going home.");
        let mut stale = correction(0, "Their", "They're");
        doc.replace(0..5, "They're", Origin::User).unwrap();
        assert!(!apply_to_doc(&mut doc, &mut stale));
        let mut later = correction(0, "home", "house");
        assert!(apply_to_doc(&mut doc, &mut later));
        assert_eq!(doc.text(), "They're going house.\n");
    }

    #[test]
    fn scopes_units_to_a_selection_and_the_whole_chapter() {
        let doc = doc_with("One\n\nTwo\n\nThree");
        let blocks = doc.blocks();
        let whole = units_for_scope(&blocks, None);
        assert_eq!(whole.len(), 3);
        // A selection inside the middle paragraph sends only that text.
        let block = blocks.iter().find(|block| block.text == "Two").unwrap();
        let start = block.range.start + 1;
        let end = block.range.end;
        let scoped = units_for_scope(&blocks, Some(&(start..end)));
        assert_eq!(scoped.len(), 1);
        assert_eq!(scoped[0].paragraph, 2);
        assert_eq!(scoped[0].text, "wo");
    }

    #[test]
    fn chunks_break_at_paragraph_boundaries() {
        let units = vec![
            ChunkUnit {
                paragraph: 0,
                doc_start: 0,
                text: "aaaa".into(),
            },
            ChunkUnit {
                paragraph: 1,
                doc_start: 4,
                text: "bbb".into(),
            },
            ChunkUnit {
                paragraph: 2,
                doc_start: 8,
                text: "ccc".into(),
            },
        ];
        let split = chunks(units.clone(), 6);
        assert_eq!(split.len(), 2);
        assert_eq!(split[0].len(), 1);
        assert_eq!(split[1].len(), 2);
        assert_eq!(render_chunk(&split[1]), "[p2] bbb\n[p3] ccc\n");
    }

    #[test]
    fn never_touches_an_expression_tag() {
        let text = "Hello [laugh] world";
        let tag = 6..13;
        assert!(touches_tag(text, tag));
        assert!(!touches_tag(text, 0..5));
    }
}
