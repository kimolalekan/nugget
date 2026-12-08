//! Expression-tag conversion for the two voice providers.
//!
//! The app does not synthesize audio yet; this module is the single place that
//! decides how a manuscript's plain-text tags become provider input.

use nugget_doc::tags::{ExpressionTag, TagExportMode, by_name, occurrences, rewrite_tags};

/// The voice engines Nugget can target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceBrand {
    Gemini,
    ElevenLabs,
}

impl VoiceBrand {
    pub const ALL: [VoiceBrand; 2] = [VoiceBrand::Gemini, VoiceBrand::ElevenLabs];

    /// The provider id used in `ai.toml`.
    pub fn provider_id(self) -> &'static str {
        match self {
            VoiceBrand::Gemini => "gemini_voice",
            VoiceBrand::ElevenLabs => "elevenlabs",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            VoiceBrand::Gemini => "Gemini",
            VoiceBrand::ElevenLabs => "ElevenLabs",
        }
    }

    /// How one tag is spoken or styled by this provider.
    pub fn tag_text(self, tag: &ExpressionTag) -> &'static str {
        match self {
            VoiceBrand::Gemini => tag.gemini,
            VoiceBrand::ElevenLabs => tag.elevenlabs,
        }
    }
}

/// The order the hover card and pickers list providers in: the one chosen in
/// Settings first, otherwise Gemini before ElevenLabs.
pub fn provider_order(chosen: Option<&str>) -> [VoiceBrand; 2] {
    match chosen {
        Some(id) if id == VoiceBrand::ElevenLabs.provider_id() => {
            [VoiceBrand::ElevenLabs, VoiceBrand::Gemini]
        }
        _ => [VoiceBrand::Gemini, VoiceBrand::ElevenLabs],
    }
}

/// Provider-specific text for one tag, if it is recognised.
pub fn tag_for_provider(brand: VoiceBrand, name: &str) -> Option<&'static str> {
    by_name(name).map(|tag| brand.tag_text(tag))
}

/// Converts a chapter or passage for a provider.
///
/// ElevenLabs keeps tags inline. Gemini turns the tags in each paragraph or
/// stanza into one style instruction at its start, in the order they first
/// appear.
pub fn render_text(brand: VoiceBrand, text: &str) -> String {
    match brand {
        VoiceBrand::ElevenLabs => {
            let found = occurrences(text);
            if found.is_empty() {
                return text.to_string();
            }
            let mut out = String::with_capacity(text.len());
            let mut last = 0;
            for occurrence in found {
                out.push_str(&text[last..occurrence.range.start]);
                out.push_str(occurrence.tag.elevenlabs);
                last = occurrence.range.end;
            }
            out.push_str(&text[last..]);
            out
        }
        VoiceBrand::Gemini => render_gemini(text),
    }
}

fn render_gemini(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (index, paragraph) in text.split("\n\n").enumerate() {
        if index > 0 {
            out.push_str("\n\n");
        }
        let found = occurrences(paragraph);
        if found.is_empty() {
            out.push_str(paragraph);
            continue;
        }
        let mut styles: Vec<&'static str> = Vec::new();
        for occurrence in &found {
            if !styles.contains(&occurrence.tag.gemini) {
                styles.push(occurrence.tag.gemini);
            }
        }
        let body = rewrite_tags(paragraph, TagExportMode::Remove);
        out.push('(');
        out.push_str(&styles.join(", "));
        out.push_str(") ");
        out.push_str(&body);
    }
    out
}

/// The styles a paragraph or stanza contributes, in first-seen order.
pub fn gemini_styles(text: &str) -> Vec<&'static str> {
    let mut styles = Vec::new();
    for occurrence in occurrences(text) {
        if !styles.contains(&occurrence.tag.gemini) {
            styles.push(occurrence.tag.gemini);
        }
    }
    styles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevenlabs_keeps_tags_inline_and_normalises_them() {
        let text = "She waited [ short  PAUSE ] then [laugh]ed.";
        assert_eq!(
            render_text(VoiceBrand::ElevenLabs, text),
            "She waited [short pause] then [laughs]ed."
        );
    }

    #[test]
    fn gemini_combines_styles_per_paragraph_in_first_seen_order() {
        let text = "One [whisper] two [slowly].\n\nNext [laugh] and [whisper] again.";
        assert_eq!(
            render_text(VoiceBrand::Gemini, text),
            "(whispering, slowly) One  two .\n\n(laughing, whispering) Next  and  again."
        );
    }

    #[test]
    fn unknown_tags_are_left_for_the_provider() {
        assert_eq!(
            render_text(VoiceBrand::Gemini, "[custom] Words"),
            "[custom] Words"
        );
        assert_eq!(
            render_text(VoiceBrand::ElevenLabs, "[custom] Words"),
            "[custom] Words"
        );
    }

    #[test]
    fn provider_order_prefers_the_settings_choice() {
        assert_eq!(
            provider_order(None),
            [VoiceBrand::Gemini, VoiceBrand::ElevenLabs]
        );
        assert_eq!(
            provider_order(Some("elevenlabs")),
            [VoiceBrand::ElevenLabs, VoiceBrand::Gemini]
        );
        assert_eq!(
            provider_order(Some("gemini_voice")),
            [VoiceBrand::Gemini, VoiceBrand::ElevenLabs]
        );
    }

    #[test]
    fn styles_are_deduplicated() {
        assert_eq!(
            gemini_styles("[whisper] a [slowly] b [whisper]"),
            vec!["whispering", "slowly"]
        );
    }
}
