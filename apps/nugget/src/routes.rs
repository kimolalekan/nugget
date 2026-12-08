//! The screens the app can show, and the tabs inside a project.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Welcome,
    NewProject,
    Project,
    Cover,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Appearance,
    Editor,
    Providers,
    ReadAloud,
    Shortcuts,
}

impl SettingsSection {
    pub fn label(self) -> &'static str {
        match self {
            SettingsSection::General => "General",
            SettingsSection::Appearance => "Appearance",
            SettingsSection::Editor => "Editor and typography",
            SettingsSection::Providers => "AI Providers",
            SettingsSection::ReadAloud => "Read aloud",
            SettingsSection::Shortcuts => "Keyboard shortcuts",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CenterTab {
    Write,
    Corkboard,
    Outline,
    Research,
    Ideas,
    Timeline,
    Codex,
    Sequence,
    ReadAloud,
}

impl CenterTab {
    /// The views a project gets, decided by its template.
    pub fn for_template(template: &str) -> &'static [CenterTab] {
        match template {
            "fiction" => &FICTION,
            "poem" => &POEM,
            "screenplay" => &SCREENPLAY,
            nugget_core::AUDIO_VIDEO => &AUDIO_VIDEO,
            _ => &NONFICTION,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CenterTab::Write => "Write",
            CenterTab::Corkboard => "Corkboard",
            CenterTab::Outline => "Outline",
            CenterTab::Research => "Research",
            CenterTab::Ideas => "Ideas",
            CenterTab::Timeline => "Timeline",
            CenterTab::Codex => "Codex",
            CenterTab::Sequence => "Sequence",
            CenterTab::ReadAloud => "Read aloud",
        }
    }
}

const NONFICTION: [CenterTab; 5] = [
    CenterTab::Write,
    CenterTab::Corkboard,
    CenterTab::Outline,
    CenterTab::Research,
    CenterTab::Ideas,
];

const FICTION: [CenterTab; 4] = [
    CenterTab::Write,
    CenterTab::Corkboard,
    CenterTab::Timeline,
    CenterTab::Codex,
];

const POEM: [CenterTab; 3] = [CenterTab::Write, CenterTab::Sequence, CenterTab::ReadAloud];

const AUDIO_VIDEO: [CenterTab; 4] = [
    CenterTab::Write,
    CenterTab::Corkboard,
    CenterTab::Outline,
    CenterTab::ReadAloud,
];

const SCREENPLAY: [CenterTab; 5] = [
    CenterTab::Write,
    CenterTab::Corkboard,
    CenterTab::Outline,
    CenterTab::Codex,
    CenterTab::ReadAloud,
];
