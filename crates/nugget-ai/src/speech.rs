//! Read-aloud planning: which voices exist, how a chapter is split into
//! clips, what text each provider receives, how clips are cached and what a
//! reading is likely to cost. No network or audio here, so all of it is
//! tested headless.

use std::ops::Range;

use nugget_doc::tags::{has_tags, rewrite_tags};
use nugget_doc::{Block, BlockKind, TagExportMode};
use serde::{Deserialize, Serialize};

use crate::voice::{VoiceBrand, render_text};

/// The models the voice picker offers, per provider.
pub const VOICE_MODELS: &[(VoiceBrand, &[&str])] = &[
    (
        VoiceBrand::Gemini,
        &["gemini-3.8-flash-tts", "gemini-3.8-flash-lite-tts"],
    ),
    (VoiceBrand::ElevenLabs, &["eleven_v4", "eleven_v3"]),
];

pub fn models_for(brand: VoiceBrand) -> &'static [&'static str] {
    VOICE_MODELS
        .iter()
        .find(|(candidate, _)| *candidate == brand)
        .map(|(_, models)| *models)
        .unwrap_or(&[])
}

/// What to say, in which voice, at which pace.
#[derive(Debug, Clone, PartialEq)]
pub struct SpeechRequest {
    /// Provider-ready text (tags already converted).
    pub text: String,
    pub voice: String,
    pub speed: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VoiceGender {
    #[default]
    Female,
    Male,
}

impl VoiceGender {
    pub fn label(self) -> &'static str {
        match self {
            VoiceGender::Female => "Female",
            VoiceGender::Male => "Male",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "female" | "woman" | "f" => Some(VoiceGender::Female),
            "male" | "man" | "m" => Some(VoiceGender::Male),
            _ => None,
        }
    }
}

/// One voice in the picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceInfo {
    pub id: String,
    pub name: String,
    pub gender: Option<VoiceGender>,
    #[serde(default)]
    pub accent: Option<String>,
}

/// Gemini's prebuilt voices. The API doesn't report gender, so it lives here.
const GEMINI_VOICES: &[(&str, VoiceGender, &str)] = &[
    ("Kore", VoiceGender::Female, "Firm"),
    ("Aoede", VoiceGender::Female, "Breezy"),
    ("Leda", VoiceGender::Female, "Youthful"),
    ("Zephyr", VoiceGender::Female, "Bright"),
    ("Callirrhoe", VoiceGender::Female, "Easy-going"),
    ("Autonoe", VoiceGender::Female, "Bright"),
    ("Despina", VoiceGender::Female, "Smooth"),
    ("Erinome", VoiceGender::Female, "Clear"),
    ("Laomedeia", VoiceGender::Female, "Upbeat"),
    ("Achernar", VoiceGender::Female, "Soft"),
    ("Gacrux", VoiceGender::Female, "Mature"),
    ("Pulcherrima", VoiceGender::Female, "Forward"),
    ("Vindemiatrix", VoiceGender::Female, "Gentle"),
    ("Sulafat", VoiceGender::Female, "Warm"),
    ("Charon", VoiceGender::Male, "Informative"),
    ("Puck", VoiceGender::Male, "Upbeat"),
    ("Fenrir", VoiceGender::Male, "Excitable"),
    ("Orus", VoiceGender::Male, "Firm"),
    ("Enceladus", VoiceGender::Male, "Breathy"),
    ("Iapetus", VoiceGender::Male, "Clear"),
    ("Umbriel", VoiceGender::Male, "Easy-going"),
    ("Algieba", VoiceGender::Male, "Smooth"),
    ("Algenib", VoiceGender::Male, "Gravelly"),
    ("Rasalgethi", VoiceGender::Male, "Informative"),
    ("Alnilam", VoiceGender::Male, "Firm"),
    ("Schedar", VoiceGender::Male, "Even"),
    ("Achird", VoiceGender::Male, "Friendly"),
    ("Zubenelgenubi", VoiceGender::Male, "Casual"),
    ("Sadachbia", VoiceGender::Male, "Lively"),
    ("Sadaltager", VoiceGender::Male, "Knowledgeable"),
];

pub fn gemini_voices() -> Vec<VoiceInfo> {
    GEMINI_VOICES
        .iter()
        .map(|(name, gender, style)| VoiceInfo {
            id: name.to_string(),
            name: format!("{name} · {style}"),
            gender: Some(*gender),
            accent: None,
        })
        .collect()
}

/// The voice used until the author picks one.
pub fn default_voice(brand: VoiceBrand, gender: VoiceGender) -> VoiceInfo {
    match (brand, gender) {
        (VoiceBrand::Gemini, VoiceGender::Female) => VoiceInfo {
            id: "Kore".into(),
            name: "Kore · Firm".into(),
            gender: Some(VoiceGender::Female),
            accent: None,
        },
        (VoiceBrand::Gemini, VoiceGender::Male) => VoiceInfo {
            id: "Charon".into(),
            name: "Charon · Informative".into(),
            gender: Some(VoiceGender::Male),
            accent: None,
        },
        (VoiceBrand::ElevenLabs, VoiceGender::Female) => VoiceInfo {
            id: "21m00Tcm4TlvDq8ikWAM".into(),
            name: "Rachel".into(),
            gender: Some(VoiceGender::Female),
            accent: None,
        },
        (VoiceBrand::ElevenLabs, VoiceGender::Male) => VoiceInfo {
            id: "pNInz6obpgDQGcFmaJgB".into(),
            name: "Adam".into(),
            gender: Some(VoiceGender::Male),
            accent: None,
        },
    }
}

/// The default reading speed for a template: a little slower for poems.
pub fn default_speed(template: &str) -> f32 {
    if template == "poem" || template == "poetry" {
        0.9
    } else {
        1.0
    }
}

// ---------------------------------------------------------------- chunking

/// Words a prose clip aims for. Long enough to sound natural, short enough
/// to start quickly and stay inside every provider's limit.
pub const MIN_CHUNK_WORDS: usize = 150;
pub const MAX_CHUNK_WORDS: usize = 300;

/// One highlighted piece of a clip: a poem line, a paragraph, or part of a
/// very long paragraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkPart {
    /// Index of the block in the chapter.
    pub block: usize,
    /// Byte range in the chapter to highlight.
    pub range: Range<usize>,
    /// The text to speak (tags still as written).
    pub text: String,
}

/// One clip: a stanza, or a group of paragraphs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NarrationChunk {
    pub parts: Vec<ChunkPart>,
    /// A stanza gap (0.9 s of silence) follows this clip.
    pub pause_after: bool,
    /// Lines are joined with single newlines (a stanza) rather than blank lines.
    pub lines: bool,
}

impl NarrationChunk {
    /// The clip's text as written, tags included.
    pub fn text(&self) -> String {
        let separator = if self.lines { "\n" } else { "\n\n" };
        self.parts
            .iter()
            .map(|part| part.text.as_str())
            .collect::<Vec<_>>()
            .join(separator)
    }

    pub fn words(&self) -> usize {
        self.parts.iter().map(|part| word_count(&part.text)).sum()
    }

    /// Which part is speaking `fraction` (0–1) of the way through the clip,
    /// estimated from character counts.
    pub fn part_at(&self, fraction: f32) -> usize {
        let weights: Vec<usize> = self
            .parts
            .iter()
            .map(|part| speakable_len(&part.text).max(1))
            .collect();
        let total: usize = weights.iter().sum();
        let target = fraction.clamp(0.0, 1.0) * total as f32;
        let mut seen = 0.0;
        for (index, weight) in weights.iter().enumerate() {
            seen += *weight as f32;
            if target < seen {
                return index;
            }
        }
        self.parts.len().saturating_sub(1)
    }
}

fn word_count(text: &str) -> usize {
    text.split_whitespace().count()
}

fn speakable_len(text: &str) -> usize {
    rewrite_tags(text, TagExportMode::Remove).chars().count()
}

/// The spoken text of one block, or `None` when the block is skipped.
/// Guards against conversion artifacts: object characters, tabs from table
/// rows and stray whitespace. Unrecognised brackets stay as written.
pub fn speakable_block(block: &Block) -> Option<String> {
    match block.kind {
        BlockKind::Diagram | BlockKind::Rule | BlockKind::SceneBreak => return None,
        _ => {}
    }
    let mut text = block
        .text
        .replace('\u{FFFC}', " ")
        .replace(nugget_doc::LINE_BREAK, "\n");
    if block.kind == BlockKind::Table {
        text = text
            .split('\t')
            .map(str::trim)
            .filter(|cell| !cell.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
    }
    let text = if block.kind == BlockKind::Poem {
        text.trim_end().to_string()
    } else {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let spoken = rewrite_tags(&text, TagExportMode::Remove);
    if spoken.trim().is_empty() {
        return None;
    }
    Some(text)
}

/// Splits a chapter into clips, starting at block `start`.
///
/// Poems: a clip per stanza, then a pause. Prose: paragraphs grouped to
/// 150–300 words, never split mid-sentence; a single paragraph longer than
/// that is split between sentences.
pub fn plan_chunks(blocks: &[Block], start: usize) -> Vec<NarrationChunk> {
    let mut chunks = Vec::new();
    let mut current: Vec<ChunkPart> = Vec::new();
    let mut current_is_stanza = false;
    let flush = |chunks: &mut Vec<NarrationChunk>,
                 current: &mut Vec<ChunkPart>,
                 stanza: bool,
                 pause: bool| {
        if current.is_empty() {
            return;
        }
        chunks.push(NarrationChunk {
            parts: std::mem::take(current),
            pause_after: pause,
            lines: stanza,
        });
    };

    for (index, block) in blocks.iter().enumerate().skip(start) {
        let is_poem_line = block.kind == BlockKind::Poem;
        if is_poem_line && block.text.trim().is_empty() {
            // Stanza gap.
            flush(&mut chunks, &mut current, current_is_stanza, true);
            continue;
        }
        if block.kind == BlockKind::SceneBreak {
            flush(&mut chunks, &mut current, current_is_stanza, true);
            continue;
        }
        let Some(text) = speakable_block(block) else {
            continue;
        };
        if is_poem_line != current_is_stanza {
            flush(&mut chunks, &mut current, current_is_stanza, false);
            current_is_stanza = is_poem_line;
        }
        let part = ChunkPart {
            block: index,
            range: block.range.clone(),
            text,
        };
        if is_poem_line {
            let words: usize = current.iter().map(|p| word_count(&p.text)).sum();
            if words + word_count(&part.text) > MAX_CHUNK_WORDS {
                flush(&mut chunks, &mut current, true, false);
            }
            current.push(part);
            continue;
        }
        // Prose.
        let part_words = word_count(&part.text);
        if part_words > MAX_CHUNK_WORDS {
            flush(&mut chunks, &mut current, false, false);
            for piece in split_sentences(block, &part.text, index) {
                let words: usize = current.iter().map(|p| word_count(&p.text)).sum();
                if words > 0 && words + word_count(&piece.text) > MAX_CHUNK_WORDS {
                    flush(&mut chunks, &mut current, false, false);
                }
                current.push(piece);
            }
            flush(&mut chunks, &mut current, false, false);
            continue;
        }
        let words: usize = current.iter().map(|p| word_count(&p.text)).sum();
        if words >= MIN_CHUNK_WORDS || (words > 0 && words + part_words > MAX_CHUNK_WORDS) {
            flush(&mut chunks, &mut current, false, false);
        }
        let heading = block.kind.is_heading();
        current.push(part);
        // A heading is read on its own, so the paragraph after it starts fresh.
        if heading {
            flush(&mut chunks, &mut current, false, false);
        }
    }
    flush(&mut chunks, &mut current, current_is_stanza, false);
    if let Some(last) = chunks.last_mut() {
        last.pause_after = false;
    }
    chunks
}

/// Splits a long paragraph into sentence groups of at most
/// [`MAX_CHUNK_WORDS`] words.
fn split_sentences(block: &Block, text: &str, index: usize) -> Vec<ChunkPart> {
    // `text` has normalised whitespace; map back to the block by sentence
    // text rather than byte offsets, falling back to the whole block.
    let mut sentences: Vec<String> = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (i, ch) in chars.iter().enumerate() {
        current.push(*ch);
        let ends = matches!(ch, '.' | '!' | '?' | '…')
            && chars.get(i + 1).is_none_or(|next| next.is_whitespace());
        if ends {
            sentences.push(std::mem::take(&mut current).trim().to_string());
        }
    }
    if !current.trim().is_empty() {
        sentences.push(current.trim().to_string());
    }
    let mut groups: Vec<String> = Vec::new();
    let mut group = String::new();
    for sentence in sentences {
        if !group.is_empty() && word_count(&group) + word_count(&sentence) > MAX_CHUNK_WORDS {
            groups.push(std::mem::take(&mut group));
        }
        if !group.is_empty() {
            group.push(' ');
        }
        group.push_str(&sentence);
    }
    if !group.is_empty() {
        groups.push(group);
    }
    let mut search_from = 0;
    groups
        .into_iter()
        .map(|group| {
            let range = locate_words(&block.text, &group, search_from)
                .map(|local| {
                    search_from = local.end;
                    block.range.start + local.start..block.range.start + local.end
                })
                .unwrap_or_else(|| block.range.clone());
            ChunkPart {
                block: index,
                range,
                text: group,
            }
        })
        .collect()
}

/// Finds `needle` in `haystack` ignoring differences in whitespace.
fn locate_words(haystack: &str, needle: &str, from: usize) -> Option<Range<usize>> {
    let first = needle.split_whitespace().next()?;
    let last = needle.split_whitespace().last()?;
    let start = haystack.get(from..)?.find(first)? + from;
    let words = needle.split_whitespace().count();
    let mut seen = 0;
    let mut end = start;
    let mut in_word = false;
    for (offset, ch) in haystack[start..].char_indices() {
        if ch.is_whitespace() {
            if in_word {
                seen += 1;
                in_word = false;
                if seen == words {
                    end = start + offset;
                    break;
                }
            }
        } else {
            in_word = true;
            end = start + offset + ch.len_utf8();
        }
    }
    let _ = last;
    Some(start..end)
}

// ------------------------------------------------------ provider text, cache

/// Text sent to the provider for a clip. Without `tags`, recognised tags are
/// dropped (system voice, or a retry after a provider rejected one).
pub fn provider_text(brand: VoiceBrand, text: &str, tags: bool) -> String {
    if tags {
        render_text(brand, text)
    } else {
        rewrite_tags(text, TagExportMode::Remove)
    }
}

/// Whether a clip contains recognised expression tags.
pub fn clip_has_tags(text: &str) -> bool {
    has_tags(text)
}

/// A stable cache key for a clip: the same text, tags, provider, model, voice
/// and speed always give the same key, across runs and platforms.
pub fn cache_key(provider: &str, model: &str, voice: &str, speed: f32, text: &str) -> String {
    let mut hash = Fnv::new();
    for field in [
        "nugget-voice-1",
        provider,
        model,
        voice,
        &format!("{speed:.2}"),
        text,
    ] {
        hash.write(field.as_bytes());
        hash.write(&[0xff]);
    }
    format!("{:016x}", hash.0)
}

struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
}

/// What the confirmation dialog shows before new audio is generated.
#[derive(Debug, Clone, PartialEq)]
pub struct CostEstimate {
    /// Characters still to generate.
    pub new_chars: usize,
    /// Characters already in the cache.
    pub cached_chars: usize,
    /// US dollars, when the author entered a price for the provider.
    pub dollars: Option<f64>,
    /// Recognised tags the provider will perform.
    pub expressions: usize,
}

impl CostEstimate {
    pub fn new(new_chars: usize, cached_chars: usize, price_per_1k: Option<f64>) -> Self {
        Self {
            new_chars,
            cached_chars,
            dollars: price_per_1k.map(|price| new_chars as f64 / 1000.0 * price),
            expressions: 0,
        }
    }

    /// Whether the dialog may be skipped for a reading this small.
    pub fn below(&self, threshold: f64) -> bool {
        self.dollars.is_some_and(|dollars| dollars < threshold)
    }
}

/// Formats seconds as `m:ss`.
pub fn format_clock(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// A rough reading time for a clip, used before audio exists: about 150
/// words a minute at normal speed.
pub fn estimate_seconds(words: usize, speed: f32) -> f64 {
    words as f64 / 150.0 * 60.0 / speed.max(0.5) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(kind: BlockKind, text: &str, start: usize) -> Block {
        Block {
            kind,
            indent: 0,
            text: text.to_string(),
            spans: Vec::new(),
            range: start..start + text.len(),
            image: None,
        }
    }

    fn blocks(specs: &[(BlockKind, &str)]) -> Vec<Block> {
        let mut out = Vec::new();
        let mut offset = 0;
        for (kind, text) in specs {
            out.push(block(*kind, text, offset));
            offset += text.len() + 1;
        }
        out
    }

    fn words(n: usize) -> String {
        let mut text = (0..n)
            .map(|i| format!("w{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        text.push('.');
        text
    }

    #[test]
    fn poems_are_read_a_stanza_at_a_time() {
        let doc = blocks(&[
            (BlockKind::Heading1, "Question Jar"),
            (BlockKind::Poem, "I keep a jar"),
            (BlockKind::Poem, "of questions [sigh]"),
            (BlockKind::Poem, ""),
            (BlockKind::Poem, "Each one rattles"),
            (BlockKind::Poem, "against the glass"),
        ]);
        let chunks = plan_chunks(&doc, 0);
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[0].text(), "Question Jar");
        assert_eq!(chunks[1].text(), "I keep a jar\nof questions [sigh]");
        assert!(chunks[1].lines && chunks[1].pause_after);
        assert_eq!(chunks[2].parts.len(), 2);
        assert!(!chunks[2].pause_after);
        assert_eq!(chunks[2].parts[0].range, doc[4].range);
    }

    #[test]
    fn starting_mid_poem_skips_earlier_lines() {
        let doc = blocks(&[
            (BlockKind::Poem, "one"),
            (BlockKind::Poem, "two"),
            (BlockKind::Poem, "three"),
        ]);
        let chunks = plan_chunks(&doc, 1);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].text(), "two\nthree");
    }

    #[test]
    fn prose_groups_paragraphs_between_150_and_300_words() {
        let para = words(100);
        let doc = blocks(&[
            (BlockKind::Paragraph, &para),
            (BlockKind::Paragraph, &para),
            (BlockKind::Paragraph, &para),
            (BlockKind::Paragraph, &para),
        ]);
        let chunks = plan_chunks(&doc, 0);
        assert_eq!(chunks.len(), 2);
        for chunk in &chunks {
            assert!(
                chunk.words() >= 150 && chunk.words() <= 300,
                "{}",
                chunk.words()
            );
        }
    }

    #[test]
    fn long_paragraphs_split_between_sentences() {
        let sentence = words(40);
        let long = vec![sentence.as_str(); 12].join(" ");
        let doc = blocks(&[(BlockKind::Paragraph, &long)]);
        let chunks = plan_chunks(&doc, 0);
        assert!(chunks.len() >= 2);
        for chunk in &chunks {
            assert!(chunk.words() <= MAX_CHUNK_WORDS);
            assert!(chunk.text().ends_with('.'), "split mid-sentence");
            for part in &chunk.parts {
                assert!(part.range.start >= doc[0].range.start);
                assert!(part.range.end <= doc[0].range.end);
            }
        }
    }

    #[test]
    fn artifacts_are_cleaned_and_unknown_brackets_kept() {
        let doc = blocks(&[
            (BlockKind::Diagram, "Figure 1"),
            (BlockKind::Paragraph, "See \u{FFFC} the chart [4] here."),
            (BlockKind::Table, "Name\tAge"),
            (BlockKind::Rule, ""),
            (BlockKind::Paragraph, "[laugh]"),
            (BlockKind::Paragraph, "soft\u{000B}break"),
        ]);
        let chunks = plan_chunks(&doc, 0);
        assert_eq!(chunks.len(), 1);
        assert_eq!(
            chunks[0].text(),
            "See the chart [4] here.\n\nName, Age\n\nsoft break"
        );
    }

    #[test]
    fn part_at_follows_character_weight() {
        let chunk = NarrationChunk {
            parts: vec![
                ChunkPart {
                    block: 0,
                    range: 0..10,
                    text: "a".repeat(10),
                },
                ChunkPart {
                    block: 1,
                    range: 11..41,
                    text: "b".repeat(30),
                },
            ],
            pause_after: false,
            lines: false,
        };
        assert_eq!(chunk.part_at(0.0), 0);
        assert_eq!(chunk.part_at(0.2), 0);
        assert_eq!(chunk.part_at(0.3), 1);
        assert_eq!(chunk.part_at(1.0), 1);
    }

    #[test]
    fn cache_keys_change_with_every_input() {
        let base = cache_key("gemini_voice", "m", "Kore", 1.0, "Hello");
        assert_eq!(base, cache_key("gemini_voice", "m", "Kore", 1.0, "Hello"));
        assert_ne!(base, cache_key("elevenlabs", "m", "Kore", 1.0, "Hello"));
        assert_ne!(base, cache_key("gemini_voice", "n", "Kore", 1.0, "Hello"));
        assert_ne!(base, cache_key("gemini_voice", "m", "Puck", 1.0, "Hello"));
        assert_ne!(base, cache_key("gemini_voice", "m", "Kore", 0.9, "Hello"));
        assert_ne!(
            base,
            cache_key("gemini_voice", "m", "Kore", 1.0, "Hello [laugh]")
        );
        assert_eq!(base.len(), 16);
    }

    #[test]
    fn provider_text_converts_or_drops_tags() {
        assert_eq!(
            provider_text(VoiceBrand::ElevenLabs, "Hi [laugh] there", true),
            "Hi [laughs] there"
        );
        assert_eq!(
            provider_text(VoiceBrand::ElevenLabs, "Hi [laugh] there [4]", false),
            "Hi  there [4]"
        );
    }

    #[test]
    fn cost_uses_the_price_when_known() {
        let estimate = CostEstimate::new(4_000, 1_000, Some(0.03));
        assert!((estimate.dollars.unwrap_or(0.0) - 0.12).abs() < 1e-9);
        assert!(!estimate.below(0.10));
        assert!(CostEstimate::new(1_000, 0, Some(0.03)).below(0.10));
        assert!(!CostEstimate::new(1_000, 0, None).below(0.10));
    }

    #[test]
    fn voice_tables_have_both_genders() {
        let voices = gemini_voices();
        assert!(voices.iter().any(|v| v.gender == Some(VoiceGender::Male)));
        assert!(voices.iter().any(|v| v.gender == Some(VoiceGender::Female)));
        assert_eq!(
            default_voice(VoiceBrand::Gemini, VoiceGender::Male).id,
            "Charon"
        );
        assert_eq!(
            models_for(VoiceBrand::ElevenLabs),
            &["eleven_v4", "eleven_v3"]
        );
        assert_eq!(default_speed("poem"), 0.9);
        assert_eq!(format_clock(75.4), "1:15");
    }
}
