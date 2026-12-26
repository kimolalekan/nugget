//! App-wide preferences kept outside a project.

use std::path::PathBuf;

use gpui::{AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div, px};
use gpui_kit::component::select::{SearchableVec, SelectGroup, SelectItem};
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::components::{brand_image, provider_badge};
use crate::theme::AppTheme;

/// Where a copy of Nugget's settings is mirrored. Book files are not moved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncTarget {
    #[default]
    Off,
    ICloud,
    GoogleDrive,
}

impl SyncTarget {
    pub const ALL: [SyncTarget; 3] = [SyncTarget::Off, SyncTarget::ICloud, SyncTarget::GoogleDrive];

    pub fn label(self) -> &'static str {
        match self {
            SyncTarget::Off => "Off",
            SyncTarget::ICloud => "iCloud Drive",
            SyncTarget::GoogleDrive => "Google Drive",
        }
    }

    /// The existing cloud folder, if this target is available on the Mac.
    pub fn root(self) -> Option<PathBuf> {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        match self {
            SyncTarget::Off => None,
            SyncTarget::ICloud => {
                let root = home
                    .join("Library")
                    .join("Mobile Documents")
                    .join("com~apple~CloudDocs");
                root.is_dir().then_some(root)
            }
            SyncTarget::GoogleDrive => {
                let legacy = home.join("Google Drive");
                if legacy.is_dir() {
                    return Some(legacy);
                }
                let cloud = home.join("Library").join("CloudStorage");
                let entries = std::fs::read_dir(cloud).ok()?;
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    if name.to_string_lossy().starts_with("GoogleDrive-") {
                        let drive = entry.path().join("My Drive");
                        if drive.is_dir() {
                            return Some(drive);
                        }
                    }
                }
                None
            }
        }
    }

    pub fn available(self) -> bool {
        self == SyncTarget::Off || self.root().is_some()
    }
}

/// Whether the app follows the system appearance or forces one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceMode {
    Light,
    Dark,
    #[default]
    System,
}

impl AppearanceMode {
    pub const ALL: [AppearanceMode; 3] = [
        AppearanceMode::System,
        AppearanceMode::Light,
        AppearanceMode::Dark,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AppearanceMode::Light => "Light",
            AppearanceMode::Dark => "Dark",
            AppearanceMode::System => "System",
        }
    }

    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            AppearanceMode::Light => false,
            AppearanceMode::Dark => true,
            AppearanceMode::System => system_dark,
        }
    }
}

/// A palette family. Each one has a light and a dark variant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeName {
    #[default]
    Nugget,
    One,
    Brain,
}

impl ThemeName {
    pub const ALL: [ThemeName; 3] = [ThemeName::Nugget, ThemeName::One, ThemeName::Brain];

    pub fn label(self) -> &'static str {
        match self {
            ThemeName::Nugget => "Nugget",
            ThemeName::One => "One",
            ThemeName::Brain => "Brain",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        match label {
            "Nugget" => Some(ThemeName::Nugget),
            "One" => Some(ThemeName::One),
            "Brain" => Some(ThemeName::Brain),
            _ => None,
        }
    }

    pub fn variant_label(self, dark: bool) -> &'static str {
        match (self, dark) {
            (ThemeName::Nugget, false) => "Nugget light",
            (ThemeName::Nugget, true) => "Nugget dark",
            (ThemeName::One, false) => "One light",
            (ThemeName::One, true) => "One dark",
            (ThemeName::Brain, false) => "Brain light",
            (ThemeName::Brain, true) => "Brain dark",
        }
    }
}

/// The interface language. Translations are wired up separately.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    English,
    French,
    Spanish,
    German,
    Chinese,
    Korean,
    Japanese,
    Russian,
}

impl Language {
    pub const ALL: [Language; 8] = [
        Language::English,
        Language::French,
        Language::Spanish,
        Language::German,
        Language::Chinese,
        Language::Korean,
        Language::Japanese,
        Language::Russian,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::French => "French",
            Language::Spanish => "Spanish",
            Language::German => "German",
            Language::Chinese => "Chinese",
            Language::Korean => "Korean",
            Language::Japanese => "Japanese",
            Language::Russian => "Russian",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|language| language.label() == label)
    }
}

/// Fonts for the manuscript and its supporting text.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Typography {
    #[serde(default = "default_title_font")]
    pub title: String,
    #[serde(default = "default_subtitle_font")]
    pub subtitle: String,
    #[serde(default = "default_body_font")]
    pub body: String,
    #[serde(default = "default_note_font")]
    pub note: String,
}

fn default_title_font() -> String {
    "Source Serif 4 Display".into()
}

fn default_subtitle_font() -> String {
    "Source Serif 4 Italic".into()
}

fn default_body_font() -> String {
    "Literata".into()
}

fn default_note_font() -> String {
    "Source Serif 4 Caption".into()
}

impl Default for Typography {
    fn default() -> Self {
        Self {
            title: default_title_font(),
            subtitle: default_subtitle_font(),
            body: default_body_font(),
            note: default_note_font(),
        }
    }
}

impl Typography {
    /// Move fonts from older versions onto the bundled families, while keeping
    /// any fonts the user has downloaded into the local library.
    fn normalize(&mut self) {
        self.normalize_with(&crate::font_library::installed_families());
    }

    pub fn normalize_with(&mut self, extra_families: &[String]) {
        let installed = |label: &str| {
            let base = nugget_core::role_family(label);
            extra_families
                .iter()
                .any(|family| family.eq_ignore_ascii_case(base))
        };
        if !TITLE_FONTS.contains(&self.title.as_str()) && !installed(&self.title) {
            self.title = default_title_font();
        }
        if !SUBTITLE_FONTS.contains(&self.subtitle.as_str()) && !installed(&self.subtitle) {
            self.subtitle = default_subtitle_font();
        }
        if !BODY_FONTS.contains(&self.body.as_str()) && !installed(&self.body) {
            self.body = default_body_font();
        }
        if !NOTE_FONTS.contains(&self.note.as_str()) && !installed(&self.note) {
            self.note = default_note_font();
        }
    }
}

pub const TITLE_FONTS: [&str; 7] = [
    "Source Serif 4 Display",
    "Fraunces",
    "Playfair Display",
    "Cormorant Garamond",
    "DM Serif Display",
    "Libre Caslon Display",
    "Source Sans 3",
];

pub const SUBTITLE_FONTS: [&str; 6] = [
    "Source Serif 4 Italic",
    "EB Garamond Italic",
    "Literata Italic",
    "Source Sans 3 Medium",
    "Lora Italic",
    "Crimson Pro Italic",
];

pub const BODY_FONTS: [&str; 7] = [
    "Literata",
    "Source Serif 4",
    "EB Garamond",
    "Crimson Pro",
    "Libertinus Serif",
    "Charis SIL",
    "TeX Gyre Pagella",
];

pub const NOTE_FONTS: [&str; 6] = [
    "Source Serif 4 Caption",
    "Literata (small optical size)",
    "Crimson Pro",
    "Libertinus Serif",
    "Charis SIL",
    "Source Sans 3",
];

/// The face options offered for a manuscript role.
pub fn fonts(kind: FontKind) -> &'static [&'static str] {
    match kind {
        FontKind::Title => &TITLE_FONTS,
        FontKind::Subtitle => &SUBTITLE_FONTS,
        FontKind::Body => &BODY_FONTS,
        FontKind::Note => &NOTE_FONTS,
    }
}

/// Map a friendly option label onto the family name installed in the font set.
pub fn font_family(label: &str) -> &str {
    nugget_core::role_family(label)
}

pub fn font_is_italic(label: &str) -> bool {
    label.ends_with("Italic")
}

pub fn font_is_medium(label: &str) -> bool {
    label.ends_with("Medium")
}

/// One image model in the cover studio select, with its provider's logo.
#[derive(Clone, Debug)]
pub struct ModelOption {
    pub id: String,
    pub name: String,
    pub provider_id: String,
}

impl SelectItem for ModelOption {
    type Value = String;

    fn title(&self) -> SharedString {
        self.name.clone().into()
    }

    fn value(&self) -> &Self::Value {
        &self.id
    }

    fn display_title(&self) -> Option<AnyElement> {
        Some(model_row(&self.provider_id, &self.name))
    }

    fn render(&self, _window: &mut Window, app: &mut App) -> impl IntoElement {
        let theme = *app.global::<AppTheme>();
        div()
            .flex()
            .items_center()
            .gap(px(7.))
            .child(provider_badge(&self.provider_id, 16., theme))
            .child(self.name.clone())
    }
}

fn model_row(provider_id: &str, name: &str) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(7.))
        .child(brand_image(provider_id, 16.))
        .child(name.to_string())
        .into_any_element()
}

/// Known model IDs for a provider, newest first. The provider's configured
/// model is shown even when it is not on this list.
pub fn provider_models(provider_id: &str) -> &'static [&'static str] {
    match provider_id {
        "claude" => &["claude-sonnet-5-5", "claude-opus-5-5"],
        "openai" => &["gpt-6.2-sol", "gpt-6.2-astra"],
        "openai_images" => &[
            "gpt-image-2.6-sunburst",
            "gpt-image-2.6-flare",
            "gpt-image-2.5-sunburst",
            "gpt-image-2.5-flare",
        ],
        "deepseek" => &["deepseek-v4-pro", "deepseek-flash"],
        "gemini" => &["gemini-4-carbon", "gemini-4-neon", "gemini-4-hydrogen"],
        "mistral" => &["mistral-large-4-0", "mistral-small-4-0-26-03"],
        "flux" => &[
            "flux-3.1-image",
            "flux-3-image",
            "flux-3-image-klein",
            "flux-2-pro",
        ],
        "elevenlabs" => &["eleven_v4", "eleven_v3"],
        "gemini_voice" => &["gemini-3.8-flash-tts", "gemini-3.8-flash-lite-tts"],
        _ => &[],
    }
}

/// One preferred-model dropdown: provider groups with their models underneath.
pub type PreferredList = SearchableVec<SelectGroup<PreferredModel>>;

/// One provider/model pair in a preferred-model dropdown. Groups are rendered
/// by provider, with the provider's models underneath.
#[derive(Clone, Debug)]
pub struct PreferredModel {
    /// Encoded `provider<separator>model`, used as the select value.
    pub id: String,
    pub provider_id: String,
    pub provider_name: String,
    pub model: String,
}

impl PreferredModel {
    const SEPARATOR: char = '\u{1f}';

    pub fn new(provider_id: &str, provider_name: &str, model: &str) -> Self {
        Self {
            id: format!("{provider_id}{}{model}", Self::SEPARATOR),
            provider_id: provider_id.to_string(),
            provider_name: provider_name.to_string(),
            model: model.to_string(),
        }
    }

    /// Splits a select value back into its provider and model ids.
    pub fn decode(value: &str) -> Option<(&str, &str)> {
        value.split_once(Self::SEPARATOR)
    }

    pub fn label(&self) -> String {
        format!("{} — {}", self.provider_name, self.model)
    }
}

impl SelectItem for PreferredModel {
    type Value = String;

    fn title(&self) -> SharedString {
        self.label().into()
    }

    fn value(&self) -> &Self::Value {
        &self.id
    }

    fn matches(&self, query: &str) -> bool {
        self.label().to_lowercase().contains(&query.to_lowercase())
    }

    fn display_title(&self) -> Option<AnyElement> {
        Some(model_row(&self.provider_id, &self.label()))
    }

    fn render(&self, _window: &mut Window, app: &mut App) -> impl IntoElement {
        let theme = *app.global::<AppTheme>();
        div()
            .flex()
            .items_center()
            .gap(px(7.))
            .child(provider_badge(&self.provider_id, 16., theme))
            .child(self.model.clone())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontKind {
    Title,
    Subtitle,
    Body,
    Note,
}

impl FontKind {
    pub const ALL: [FontKind; 4] = [
        FontKind::Title,
        FontKind::Subtitle,
        FontKind::Body,
        FontKind::Note,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FontKind::Title => "Title",
            FontKind::Subtitle => "Subtitle",
            FontKind::Body => "Body",
            FontKind::Note => "Footnote",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            FontKind::Title => "Chapter titles and display headings.",
            FontKind::Subtitle => "Chapter subtitles and synopses.",
            FontKind::Body => "The manuscript body.",
            FontKind::Note => "Footnotes, captions and endnotes.",
        }
    }

    pub fn get(self, typography: &Typography) -> &str {
        match self {
            FontKind::Title => &typography.title,
            FontKind::Subtitle => &typography.subtitle,
            FontKind::Body => &typography.body,
            FontKind::Note => &typography.note,
        }
    }

    pub fn set(self, typography: &mut Typography, value: &str) {
        match self {
            FontKind::Title => typography.title = value.to_string(),
            FontKind::Subtitle => typography.subtitle = value.to_string(),
            FontKind::Body => typography.body = value.to_string(),
            FontKind::Note => typography.note = value.to_string(),
        }
    }

    pub fn role(self) -> nugget_core::FontRole {
        match self {
            FontKind::Title => nugget_core::FontRole::Title,
            FontKind::Subtitle => nugget_core::FontRole::Subtitle,
            FontKind::Body => nugget_core::FontRole::Body,
            FontKind::Note => nugget_core::FontRole::Footnote,
        }
    }

    /// The label stored in `Typography` when a downloaded family is chosen.
    pub fn downloaded_label(self, family: &str) -> String {
        match self {
            FontKind::Subtitle => format!("{family} Italic"),
            _ => family.to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechEngine {
    #[default]
    Cloud,
    System,
    Kokoro,
    Kitten,
    Pocket,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub appearance: AppearanceMode,
    #[serde(default)]
    pub theme: ThemeName,
    #[serde(default)]
    pub language: Language,
    #[serde(default = "default_daily_goal")]
    pub daily_goal: u32,
    #[serde(default)]
    pub sync: SyncTarget,
    #[serde(default)]
    pub typography: Typography,
    /// Strip `[4]`-style reference markers when pasting (off by default).
    #[serde(default)]
    pub remove_paste_markers: bool,
    /// Preferred provider (and so model) for drafting and cover copy. The old
    /// `ai_provider` key is read as a fallback.
    #[serde(default, alias = "ai_provider")]
    pub ai_text_provider: Option<String>,
    /// Preferred provider for cover artwork.
    #[serde(default)]
    pub ai_image_provider: Option<String>,
    /// Preferred provider for read aloud and spoken previews.
    #[serde(default)]
    pub ai_voice_provider: Option<String>,
    /// The voice chosen per voice provider and gender. A provider without an
    /// entry uses its default voice.
    #[serde(default)]
    pub voice_choices: BTreeMap<String, VoiceChoice>,
    /// Skip the confirmation for readings under two minutes.
    #[serde(default)]
    pub voice_skip_small: bool,
    #[serde(default)]
    pub speech_engine: SpeechEngine,
    #[serde(default)]
    pub kokoro_british: bool,
}

/// The voices picked for one provider.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VoiceChoice {
    #[serde(default)]
    pub female: Option<nugget_ai::speech::VoiceInfo>,
    #[serde(default)]
    pub male: Option<nugget_ai::speech::VoiceInfo>,
}

fn default_daily_goal() -> u32 {
    1_500
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            appearance: AppearanceMode::System,
            theme: ThemeName::Nugget,
            language: Language::English,
            daily_goal: default_daily_goal(),
            sync: SyncTarget::Off,
            typography: Typography::default(),
            remove_paste_markers: false,
            ai_text_provider: None,
            ai_image_provider: None,
            ai_voice_provider: None,
            voice_choices: BTreeMap::new(),
            voice_skip_small: false,
            speech_engine: SpeechEngine::default(),
            kokoro_british: false,
        }
    }
}

impl AppSettings {
    pub fn load() -> Self {
        let path = Self::path();
        let mut settings: Self = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        settings.typography.normalize();
        settings
    }

    pub fn save(&self) {
        let Ok(text) = serde_json::to_string_pretty(self) else {
            return;
        };
        let _ = std::fs::write(Self::path(), &text);
        if let Some(root) = self.sync.root() {
            let directory = root.join("Nugget");
            let _ = std::fs::create_dir_all(&directory);
            let _ = std::fs::write(directory.join("settings.json"), text);
        }
    }

    pub fn sync_status(&self) -> String {
        match self.sync {
            SyncTarget::Off => "Settings stay on this Mac.".into(),
            SyncTarget::ICloud | SyncTarget::GoogleDrive if self.sync.available() => {
                format!("Mirrored to {}.", self.sync.label())
            }
            _ => format!("{} folder not found.", self.sync.label()),
        }
    }

    fn path() -> PathBuf {
        crate::paths::config_dir().join("settings.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_text_preference_key_still_loads() {
        let settings: AppSettings = serde_json::from_str(r#"{"ai_provider":"claude"}"#).unwrap();
        assert_eq!(settings.ai_text_provider.as_deref(), Some("claude"));
        assert_eq!(settings.ai_image_provider, None);
        assert_eq!(settings.ai_voice_provider, None);
    }

    #[test]
    fn preferences_round_trip() {
        let mut settings = AppSettings::default();
        settings.ai_text_provider = Some("claude".into());
        settings.ai_image_provider = Some("flux".into());
        settings.ai_voice_provider = Some("elevenlabs".into());
        let json = serde_json::to_string(&settings).unwrap();
        let loaded: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.ai_text_provider.as_deref(), Some("claude"));
        assert_eq!(loaded.ai_image_provider.as_deref(), Some("flux"));
        assert_eq!(loaded.ai_voice_provider.as_deref(), Some("elevenlabs"));
    }

    #[test]
    fn local_speech_engines_round_trip() {
        for engine in [
            SpeechEngine::Kokoro,
            SpeechEngine::Kitten,
            SpeechEngine::Pocket,
        ] {
            let json = serde_json::to_string(&engine).unwrap();
            let loaded: SpeechEngine = serde_json::from_str(&json).unwrap();
            assert_eq!(loaded, engine);
        }
    }

    #[test]
    fn preferred_model_values_round_trip() {
        let value = PreferredModel::new("deepseek", "DeepSeek", "deepseek-flash");
        assert_eq!(
            PreferredModel::decode(&value.id),
            Some(("deepseek", "deepseek-flash"))
        );
        assert_eq!(value.label(), "DeepSeek — deepseek-flash");
    }
}
