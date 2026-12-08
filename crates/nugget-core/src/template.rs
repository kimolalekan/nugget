//! Templates are data: each `templates/*.toml` decides the hierarchy names,
//! the block kinds on offer, the panels, input rules, assistant prompts and
//! export defaults. Adding a template means adding a file.

use nugget_doc::TagExportMode;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::matter::MatterDefaults;
use crate::project::NodeKind;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Names for each level of the book, outermost first.
    pub hierarchy: Vec<String>,
    /// Block kinds offered in the editor (as stored names, e.g. "heading1").
    pub blocks: Vec<String>,
    pub panels: Vec<String>,
    #[serde(default)]
    pub default_target_words: u32,
    /// The block kind new documents start with ("paragraph" unless set).
    #[serde(default)]
    pub default_block: Option<String>,
    /// Extra metadata fields on leaf nodes (fiction scenes: POV, place...).
    #[serde(default)]
    pub scene_fields: Vec<String>,
    pub input_rules: InputRuleConfig,
    pub assistant: AssistantConfig,
    pub export: ExportDefaults,
    #[serde(default)]
    pub starter: Vec<StarterNode>,
    /// Front, back and generated pages ticked by default.
    #[serde(default)]
    pub matter: MatterDefaults,
    /// Display names for node kinds where the template's word differs
    /// ("section" is a "segment" in audio and video scripts).
    #[serde(default)]
    pub labels: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct InputRuleConfig {
    pub block_prefixes: bool,
    pub smart_quotes: bool,
    pub smart_dashes: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AssistantConfig {
    pub prompt_set: String,
    /// When false, the assistant comments and asks but never rewrites text.
    pub rewrites_enabled: bool,
    pub actions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExportDefaults {
    /// Trim size as "WxH" in inches, e.g. "6x9".
    pub trim: String,
    pub notes: String,
    pub include_bibliography: bool,
    pub chapter_opening: String,
    #[serde(default)]
    pub one_poem_per_page: bool,
    #[serde(default)]
    pub index_of_first_lines: bool,
}

impl ExportDefaults {
    /// Trim size in inches.
    pub fn trim_inches(&self) -> (f32, f32) {
        let mut parts = self
            .trim
            .split('x')
            .filter_map(|p| p.trim().parse::<f32>().ok());
        match (parts.next(), parts.next()) {
            (Some(w), Some(h)) => (w, h),
            _ => (6.0, 9.0),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StarterNode {
    pub kind: NodeKind,
    pub title: String,
    #[serde(default)]
    pub children: Vec<StarterNode>,
}

/// Templates in the order they appear on the New project screen.
const BUILT_IN: [(&str, &str); 5] = [
    (
        "nonfiction",
        include_str!("../../../templates/nonfiction.toml"),
    ),
    ("fiction", include_str!("../../../templates/fiction.toml")),
    ("poem", include_str!("../../../templates/poem.toml")),
    (
        "screenplay",
        include_str!("../../../templates/screenplay.toml"),
    ),
    (
        AUDIO_VIDEO,
        include_str!("../../../templates/audio_video.toml"),
    ),
];

/// The id of the Audio & video script template.
pub const AUDIO_VIDEO: &str = "audio_video";

/// A format offered on the New project screen for a script template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptFormat {
    pub id: &'static str,
    pub label: &'static str,
    /// Starting target: pages for screenplays, minutes for audio and video.
    pub target: u32,
    /// One line under the format choice.
    pub hint: &'static str,
}

const fn format(
    id: &'static str,
    label: &'static str,
    target: u32,
    hint: &'static str,
) -> ScriptFormat {
    ScriptFormat {
        id,
        label,
        target,
        hint,
    }
}

pub const SCREENPLAY_FORMATS: [ScriptFormat; 4] = [
    format("feature", "Feature film", 110, "Starts with three acts"),
    format("short", "Short film", 15, "Starts with a single scene"),
    format(
        "tv_hour",
        "TV, one hour",
        60,
        "Starts with a teaser and five acts",
    ),
    format(
        "tv_half",
        "TV, half hour",
        30,
        "Starts with a cold open, two acts and a tag",
    ),
];

pub const AUDIO_VIDEO_FORMATS: [ScriptFormat; 3] = [
    format(
        "podcast",
        "Podcast / voiceover",
        10,
        "One column: who speaks, and what they say",
    ),
    format(
        "video",
        // "Video (two columns)" once the editor lays pictures beside words.
        "Video",
        5,
        "Picture cues and voiceover, timed for video",
    ),
    format(
        "drama",
        "Audio drama",
        30,
        "Scenes, voices and sound effects",
    ),
];

/// The formats a template offers; empty for books.
pub fn formats_for(template: &str) -> &'static [ScriptFormat] {
    match template {
        "screenplay" => &SCREENPLAY_FORMATS,
        AUDIO_VIDEO => &AUDIO_VIDEO_FORMATS,
        _ => &[],
    }
}

/// The format a script starts with when none is chosen.
pub fn default_format(template: &str) -> Option<&'static str> {
    formats_for(template).first().map(|format| format.id)
}

/// The starting target for a script format (pages or minutes).
pub fn format_target(template: &str, format: &str) -> Option<u32> {
    formats_for(template)
        .iter()
        .find(|candidate| candidate.id == format)
        .or_else(|| formats_for(template).first())
        .map(|format| format.target)
}

/// Page targets for the screenplay formats.
pub fn screenplay_target_pages(format: &str) -> u32 {
    format_target("screenplay", format).unwrap_or(110)
}

fn starter(kind: NodeKind, title: &str) -> StarterNode {
    StarterNode {
        kind,
        title: title.to_string(),
        children: Vec::new(),
    }
}

/// A script's starting nodes for its format.
pub fn format_starter(template: &str, format: &str) -> Vec<StarterNode> {
    if template == AUDIO_VIDEO {
        return match format {
            "drama" => vec![starter(NodeKind::Scene, "Scene 1")],
            "video" => vec![
                starter(NodeKind::Section, "Opening"),
                starter(NodeKind::Section, "Segment 1"),
                starter(NodeKind::Section, "Close"),
            ],
            _ => vec![
                starter(NodeKind::Section, "Intro"),
                starter(NodeKind::Section, "Segment 1"),
                starter(NodeKind::Section, "Outro"),
            ],
        };
    }
    screenplay_starter(format)
}

/// A screenplay's starting acts for its format. Features and TV keep their
/// acts; a short starts with scenes only.
pub fn screenplay_starter(format: &str) -> Vec<StarterNode> {
    let act = |title: &str, first: bool| StarterNode {
        children: if first {
            vec![starter(NodeKind::Scene, "Scene 1")]
        } else {
            Vec::new()
        },
        ..starter(NodeKind::Act, title)
    };
    match format {
        "short" => vec![starter(NodeKind::Scene, "Scene 1")],
        "tv_hour" => vec![
            act("Teaser", true),
            act("Act One", false),
            act("Act Two", false),
            act("Act Three", false),
            act("Act Four", false),
            act("Act Five", false),
        ],
        "tv_half" => vec![
            act("Cold open", true),
            act("Act One", false),
            act("Act Two", false),
            act("Tag", false),
        ],
        _ => vec![
            act("Act One", true),
            act("Act Two", false),
            act("Act Three", false),
        ],
    }
}

/// True for the script templates (screenplay, audio and video).
pub fn is_script(template: &str) -> bool {
    template == "screenplay" || template == AUDIO_VIDEO
}

/// Speaking pace used to time audio and video scripts.
pub const SPOKEN_WORDS_PER_MINUTE: usize = 150;

impl Template {
    /// All templates that ship with Nugget.
    pub fn built_in() -> Vec<Template> {
        BUILT_IN
            .iter()
            .filter_map(|(id, src)| match toml::from_str(src) {
                Ok(t) => Some(t),
                Err(err) => {
                    tracing::error!("built-in template {id} is invalid: {err}");
                    None
                }
            })
            .collect()
    }

    pub fn by_id(id: &str) -> Result<Template, CoreError> {
        let src = BUILT_IN
            .iter()
            .find(|(tid, _)| *tid == id)
            .map(|(_, src)| *src)
            .ok_or_else(|| CoreError::UnknownTemplate(id.to_string()))?;
        Ok(toml::from_str(src)?)
    }

    /// Display name for a node kind in this template ("Act", "Chapter"...).
    pub fn label_for(&self, kind: NodeKind) -> String {
        let raw = self
            .labels
            .get(kind.as_str())
            .map_or(kind.as_str(), String::as_str);
        let mut chars = raw.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    }

    /// The kind used for the outer grouping level ("Part", "Act", "Section").
    /// Derived from the starter tree because poem collections start at a
    /// section rather than a collection node.
    pub fn part_kind(&self) -> Option<NodeKind> {
        self.starter
            .iter()
            .find(|node| !node.children.is_empty())
            .map(|node| node.kind)
    }

    /// The kind used for the main content unit ("Chapter", "Poem").
    pub fn unit_kind(&self) -> NodeKind {
        self.starter
            .iter()
            .find(|node| !node.children.is_empty())
            .and_then(|node| node.children.first())
            .map(|node| node.kind)
            .unwrap_or(NodeKind::Chapter)
    }

    /// Screenplays and audio and video scripts: script elements in the
    /// editor (speaker, line, action…) instead of book paragraphs.
    pub fn is_script(&self) -> bool {
        is_script(&self.id)
    }

    /// The word for the target ("words", "pages", "minutes").
    pub fn target_unit(&self) -> &'static str {
        match self.id.as_str() {
            "screenplay" => "pages",
            AUDIO_VIDEO => "minutes",
            _ => "words",
        }
    }

    /// How expression tags should be exported by default. Screenplays turn
    /// them into parenthetical stage directions; other books keep the
    /// existing remove-by-default behaviour.
    pub fn default_tag_export(&self) -> TagExportMode {
        if self.is_script() {
            TagExportMode::StageDirections
        } else {
            TagExportMode::Remove
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_templates_parse() {
        let all = Template::built_in();
        assert_eq!(all.len(), 5);
        let av = Template::by_id(AUDIO_VIDEO).unwrap();
        assert!(av.is_script());
        assert_eq!(av.label_for(NodeKind::Section), "Segment");
        assert_eq!(av.target_unit(), "minutes");
        assert_eq!(format_target(AUDIO_VIDEO, "drama"), Some(30));
        assert_eq!(format_starter(AUDIO_VIDEO, "podcast").len(), 3);
        assert_eq!(formats_for("fiction").len(), 0);
        let script = Template::by_id("screenplay").unwrap();
        assert_eq!(script.matter.generated.len(), 1);
        assert_eq!(screenplay_starter("tv_half").len(), 4);
        let poem = Template::by_id("poem").unwrap();
        assert!(!poem.input_rules.smart_quotes);
        assert!(!poem.assistant.rewrites_enabled);
        assert_eq!(poem.export.trim_inches(), (5.5, 8.5));
        let fiction = Template::by_id("fiction").unwrap();
        assert_eq!(
            fiction.starter[0].children[0].children[0].kind,
            NodeKind::Scene
        );
    }

    #[test]
    fn tag_export_defaults_follow_the_template() {
        let screenplay = Template::by_id("screenplay").unwrap();
        assert_eq!(
            screenplay.default_tag_export(),
            TagExportMode::StageDirections
        );
        let av = Template::by_id(AUDIO_VIDEO).unwrap();
        assert_eq!(av.default_tag_export(), TagExportMode::StageDirections);
        for id in ["nonfiction", "fiction", "poem"] {
            let template = Template::by_id(id).unwrap();
            assert_eq!(template.default_tag_export(), TagExportMode::Remove);
        }
    }
}
