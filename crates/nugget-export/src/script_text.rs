//! Audio and video scripts as plain text and as captions (.srt).
//!
//! Captions are timed from a speaking pace, so they line up with a reading at
//! that pace. Re-time them in a captioning tool once the audio is recorded.

use nugget_core::SPOKEN_WORDS_PER_MINUTE;
use nugget_doc::convert::parenthesize;
use nugget_doc::tags::occurrences;
use nugget_doc::{Block, BlockKind, LINE_BREAK};

use crate::manuscript::{Manuscript, SectionKind};

/// Longest caption line, in characters (a common broadcast limit).
const LINE_CHARS: usize = 42;
/// Shortest time a caption stays on screen, in milliseconds.
const MIN_CUE_MS: u64 = 1_200;

fn plain(block: &Block) -> String {
    block
        .text
        .replace(LINE_BREAK, "\n")
        .replace('\u{FFFC}', "")
        .trim()
        .to_string()
}

/// The words a listener hears: expression tags and brackets removed.
fn spoken(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for occurrence in occurrences(text) {
        out.push_str(&text[last..occurrence.range.start]);
        last = occurrence.range.end;
    }
    out.push_str(&text[last..]);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The script as plain text: speakers in capitals, each line under its
/// speaker, cues in brackets.
pub fn to_script_text(m: &Manuscript) -> String {
    let mut out = format!("{}\n", m.title);
    if !m.author.is_empty() {
        out.push_str(&format!("Written by {}\n", m.author));
    }
    for section in &m.sections {
        if !section.title.is_empty() {
            out.push_str(&format!("\n\n{}\n", section.title.to_uppercase()));
        }
        if section.kind == SectionKind::Divider {
            continue;
        }
        let mut previous: Option<BlockKind> = None;
        for block in &section.blocks {
            let text = plain(block);
            if text.is_empty() {
                continue;
            }
            let tight = matches!(
                (previous, block.kind),
                (
                    Some(BlockKind::Character | BlockKind::Parenthetical),
                    BlockKind::Parenthetical | BlockKind::Dialogue
                )
            );
            out.push_str(if tight { "\n" } else { "\n\n" });
            let line = match block.kind {
                BlockKind::Character | BlockKind::SceneHeading | BlockKind::Transition => {
                    text.to_uppercase()
                }
                BlockKind::Parenthetical => parenthesize(&text),
                BlockKind::Action | BlockKind::Shot => format!("[{text}]"),
                BlockKind::SceneBreak | BlockKind::Rule | BlockKind::Diagram => continue,
                _ => text,
            };
            out.push_str(&line);
            previous = Some(block.kind);
        }
    }
    out.push('\n');
    out
}

/// Splits spoken text into captions of at most two lines.
fn cues(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > LINE_CHARS {
            lines.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines.chunks(2).map(|pair| pair.join("\n")).collect()
}

fn timestamp(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1_000 % 60,
        ms % 1_000
    )
}

/// Captions for every spoken line, timed at the speaking pace.
pub fn to_srt(m: &Manuscript) -> String {
    let ms_per_word = 60_000 / SPOKEN_WORDS_PER_MINUTE as u64;
    let mut out = String::new();
    let mut clock = 0u64;
    let mut index = 1;
    for section in &m.sections {
        for block in &section.blocks {
            if block.kind != BlockKind::Dialogue {
                continue;
            }
            for cue in cues(&spoken(&plain(block))) {
                let words = cue.split_whitespace().count() as u64;
                let length = (words * ms_per_word).max(MIN_CUE_MS);
                out.push_str(&format!(
                    "{index}\n{} --> {}\n{cue}\n\n",
                    timestamp(clock),
                    timestamp(clock + length)
                ));
                clock += length;
                index += 1;
            }
        }
    }
    out
}

/// Minutes a script runs when read at the speaking pace (spoken lines only).
pub fn spoken_minutes(blocks: &[Block]) -> f32 {
    let words: usize = blocks
        .iter()
        .filter(|block| block.kind == BlockKind::Dialogue)
        .map(|block| spoken(&plain(block)).split_whitespace().count())
        .sum();
    words as f32 / SPOKEN_WORDS_PER_MINUTE as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manuscript::Section;

    fn block(kind: BlockKind, text: &str) -> Block {
        Block {
            kind,
            indent: 0,
            text: text.into(),
            spans: vec![nugget_doc::Span {
                range: 0..text.len(),
                marks: Default::default(),
            }],
            range: 0..text.len(),
            image: None,
        }
    }

    fn episode() -> Manuscript {
        Manuscript {
            title: "Episode 1".into(),
            author: "A. Host".into(),
            sections: vec![Section {
                matter: None,
                kind: SectionKind::Subsection,
                title: "Intro".into(),
                blocks: vec![
                    block(BlockKind::Action, "Theme music"),
                    block(BlockKind::Character, "host"),
                    block(BlockKind::Parenthetical, "warm"),
                    block(
                        BlockKind::Dialogue,
                        "[laugh] Welcome back to the show, where every week we read one poem slowly and talk about why it works.",
                    ),
                ],
            }],
            ..Default::default()
        }
    }

    #[test]
    fn plain_text_keeps_speakers_and_cues() {
        let text = to_script_text(&episode());
        assert!(text.contains("INTRO"));
        assert!(text.contains("[Theme music]"));
        assert!(text.contains("HOST\n(warm)\n[laugh] Welcome back"));
    }

    #[test]
    fn captions_drop_tags_and_split_long_lines() {
        let srt = to_srt(&episode());
        assert!(srt.starts_with("1\n00:00:00,000 --> "));
        assert!(!srt.contains("laugh"));
        assert!(srt.contains("2\n"));
        for line in srt.lines() {
            assert!(line.chars().count() <= LINE_CHARS, "{line}");
        }
    }

    #[test]
    fn runtime_counts_spoken_words() {
        let minutes = spoken_minutes(&episode().sections[0].blocks);
        assert!(minutes > 0.1 && minutes < 0.2);
    }
}
