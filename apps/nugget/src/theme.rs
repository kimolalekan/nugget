//! Design tokens for the whole app: one palette per appearance, plus the
//! editor style derived from it. Views read [`AppTheme`] from GPUI's globals.

use gpui::{Global, Hsla, rgb, rgba};
use nugget_editor::{EditorStyle, EditorTheme};

use crate::settings::ThemeName;

#[derive(Clone, Copy)]
pub struct AppTheme {
    /// Behind floating cards (the welcome window).
    pub page_bg: Hsla,
    /// The welcome card.
    pub card_bg: Hsla,
    /// Sidebars, inspector, assistant.
    pub panel_bg: Hsla,
    /// The manuscript page.
    pub editor_bg: Hsla,
    /// Top bar and status bar.
    pub chrome_bg: Hsla,
    /// Cards, rows and buttons sitting on a surface.
    pub elevated_bg: Hsla,
    pub hover_bg: Hsla,
    pub selected_bg: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,

    pub text: Hsla,
    pub text_muted: Hsla,
    pub text_faint: Hsla,

    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub on_accent: Hsla,

    pub primary_bg: Hsla,
    pub primary_text: Hsla,
    pub on_primary_muted: Hsla,

    pub field_bg: Hsla,
    pub danger: Hsla,
    pub success: Hsla,
    pub success_soft: Hsla,
    pub link: Hsla,
    pub selection: Hsla,
}

impl Global for AppTheme {}

impl AppTheme {
    pub fn resolve(name: ThemeName, dark: bool) -> Self {
        match (name, dark) {
            (ThemeName::Nugget, false) => Self::light(),
            (ThemeName::Nugget, true) => Self::dark(),
            (ThemeName::One, false) => Self::one_light(),
            (ThemeName::One, true) => Self::one_dark(),
            (ThemeName::Brain, false) => Self::brain_light(),
            (ThemeName::Brain, true) => Self::brain_dark(),
        }
    }

    pub fn light() -> Self {
        Self {
            page_bg: rgb(0xEDE7DA).into(),
            card_bg: rgb(0xFBF8F1).into(),
            panel_bg: rgb(0xF5F1E8).into(),
            editor_bg: rgb(0xFBF8F1).into(),
            chrome_bg: rgb(0xF7F3EA).into(),
            elevated_bg: rgb(0xFFFFFF).into(),
            hover_bg: rgb(0xF3EEE3).into(),
            selected_bg: rgb(0xF8ECCB).into(),
            border: rgb(0xE4DCCE).into(),
            border_strong: rgb(0xD6CBB8).into(),

            text: rgb(0x211E19).into(),
            text_muted: rgb(0x6F685C).into(),
            text_faint: rgb(0x958D7F).into(),

            accent: rgb(0xB5851F).into(),
            accent_soft: rgb(0xF7E9C4).into(),
            on_accent: rgb(0x3B2E0C).into(),

            primary_bg: rgb(0x221F1B).into(),
            primary_text: rgb(0xFBF8F1).into(),
            on_primary_muted: rgba(0xFBF8F1B8).into(),

            field_bg: rgb(0xFFFFFF).into(),
            danger: rgb(0xB4532A).into(),
            success: rgb(0x3E7A4C).into(),
            success_soft: rgb(0xE4F0E6).into(),
            link: rgb(0x9A6A12).into(),
            selection: rgba(0xF2DDA9CC).into(),
        }
    }

    pub fn dark() -> Self {
        Self {
            page_bg: rgb(0x1B1A17).into(),
            card_bg: rgb(0x211F1B).into(),
            panel_bg: rgb(0x1E1C19).into(),
            editor_bg: rgb(0x201E1A).into(),
            chrome_bg: rgb(0x191816).into(),
            elevated_bg: rgb(0x24221E).into(),
            hover_bg: rgb(0x2A2723).into(),
            selected_bg: rgb(0x2D2A24).into(),
            border: rgb(0x302D27).into(),
            border_strong: rgb(0x3B372F).into(),

            text: rgb(0xECE7DC).into(),
            text_muted: rgb(0xA39C8E).into(),
            text_faint: rgb(0x7C7569).into(),

            accent: rgb(0xD9A441).into(),
            accent_soft: rgb(0x3A2F17).into(),
            on_accent: rgb(0x1B1A17).into(),

            primary_bg: rgb(0xECE7DC).into(),
            primary_text: rgb(0x1B1A17).into(),
            on_primary_muted: rgba(0x1B1A17B8).into(),

            field_bg: rgb(0x24221E).into(),
            danger: rgb(0xE07A6A).into(),
            success: rgb(0x5B9E6A).into(),
            success_soft: rgb(0x1E3324).into(),
            link: rgb(0xE3B04B).into(),
            selection: rgba(0xC9A24A55).into(),
        }
    }

    /// Atom One Light: a cool, neutral palette with a blue accent.
    pub fn one_light() -> Self {
        Self {
            page_bg: rgb(0xF0F0F0).into(),
            card_bg: rgb(0xFAFAFA).into(),
            panel_bg: rgb(0xF5F5F5).into(),
            editor_bg: rgb(0xFAFAFA).into(),
            chrome_bg: rgb(0xF7F7F7).into(),
            elevated_bg: rgb(0xFFFFFF).into(),
            hover_bg: rgb(0xECECEC).into(),
            selected_bg: rgb(0xE5E5E6).into(),
            border: rgb(0xE2E2E3).into(),
            border_strong: rgb(0xD4D4D5).into(),

            text: rgb(0x383A42).into(),
            text_muted: rgb(0x696C77).into(),
            text_faint: rgb(0xA0A1A7).into(),

            accent: rgb(0x4078F2).into(),
            accent_soft: rgb(0xDDE6FD).into(),
            on_accent: rgb(0xFFFFFF).into(),

            primary_bg: rgb(0x383A42).into(),
            primary_text: rgb(0xFAFAFA).into(),
            on_primary_muted: rgba(0xFAFAFAB8).into(),

            field_bg: rgb(0xFFFFFF).into(),
            danger: rgb(0xE45649).into(),
            success: rgb(0x50A14F).into(),
            success_soft: rgb(0xE3F1E3).into(),
            link: rgb(0x4078F2).into(),
            selection: rgba(0x4078F244).into(),
        }
    }

    /// Atom One Dark: a cool, neutral palette with a blue accent.
    pub fn one_dark() -> Self {
        Self {
            page_bg: rgb(0x21252B).into(),
            card_bg: rgb(0x282C34).into(),
            panel_bg: rgb(0x252930).into(),
            editor_bg: rgb(0x282C34).into(),
            chrome_bg: rgb(0x21252B).into(),
            elevated_bg: rgb(0x2C313A).into(),
            hover_bg: rgb(0x333842).into(),
            selected_bg: rgb(0x3E4451).into(),
            border: rgb(0x3B4048).into(),
            border_strong: rgb(0x4B5263).into(),

            text: rgb(0xABB2BF).into(),
            text_muted: rgb(0x8B92A0).into(),
            text_faint: rgb(0x5C6370).into(),

            accent: rgb(0x61AFEF).into(),
            accent_soft: rgb(0x2C3A4A).into(),
            on_accent: rgb(0x21252B).into(),

            primary_bg: rgb(0xABB2BF).into(),
            primary_text: rgb(0x21252B).into(),
            on_primary_muted: rgba(0x21252BB8).into(),

            field_bg: rgb(0x2C313A).into(),
            danger: rgb(0xE06C75).into(),
            success: rgb(0x98C379).into(),
            success_soft: rgb(0x253528).into(),
            link: rgb(0x61AFEF).into(),
            selection: rgba(0x61AFEF44).into(),
        }
    }

    /// JetBrains Rider Light: a crisp, blue-accented IDE palette.
    pub fn brain_light() -> Self {
        Self {
            page_bg: rgb(0xF5F7FA).into(),
            card_bg: rgb(0xFFFFFF).into(),
            panel_bg: rgb(0xF8FAFC).into(),
            editor_bg: rgb(0xFFFFFF).into(),
            chrome_bg: rgb(0xF5F7FA).into(),
            elevated_bg: rgb(0xFFFFFF).into(),
            hover_bg: rgb(0xE2E8F0).into(),
            selected_bg: rgb(0xD4E3F8).into(),
            border: rgb(0xD0D7DE).into(),
            border_strong: rgb(0xC1C8D0).into(),

            text: rgb(0x2D3748).into(),
            text_muted: rgb(0x718096).into(),
            text_faint: rgb(0xA0AEC0).into(),

            accent: rgb(0x1A73E8).into(),
            accent_soft: rgb(0xE6F3FF).into(),
            on_accent: rgb(0xFFFFFF).into(),

            primary_bg: rgb(0x2D3748).into(),
            primary_text: rgb(0xFFFFFF).into(),
            on_primary_muted: rgba(0xFFFFFFB8).into(),

            field_bg: rgb(0xFFFFFF).into(),
            danger: rgb(0xE53E3E).into(),
            success: rgb(0x38A169).into(),
            success_soft: rgb(0xE6F4EA).into(),
            link: rgb(0x1A73E8).into(),
            selection: rgba(0xADD6FFCC).into(),
        }
    }

    /// JetBrains Rider Dark: charcoal surfaces with Rider's blue selection.
    pub fn brain_dark() -> Self {
        Self {
            page_bg: rgb(0x1C1C1C).into(),
            card_bg: rgb(0x2B2B2B).into(),
            panel_bg: rgb(0x2B2B2B).into(),
            editor_bg: rgb(0x262626).into(),
            chrome_bg: rgb(0x2B2B2B).into(),
            elevated_bg: rgb(0x2B2B2B).into(),
            hover_bg: rgb(0x2A2D2E).into(),
            selected_bg: rgb(0x354F85).into(),
            border: rgb(0x1C1C1C).into(),
            border_strong: rgb(0x424447).into(),

            text: rgb(0xDFDFDF).into(),
            text_muted: rgb(0x858585).into(),
            text_faint: rgb(0x666666).into(),

            accent: rgb(0x5A89DA).into(),
            accent_soft: rgb(0x253750).into(),
            on_accent: rgb(0xFFFFFF).into(),

            primary_bg: rgb(0xDFDFDF).into(),
            primary_text: rgb(0x262626).into(),
            on_primary_muted: rgba(0x262626B8).into(),

            field_bg: rgb(0x424447).into(),
            danger: rgb(0xFF5647).into(),
            success: rgb(0x57965C).into(),
            success_soft: rgb(0x223528).into(),
            link: rgb(0x3794FF).into(),
            selection: rgba(0x08335ECC).into(),
        }
    }

    pub fn display_font(&self) -> &'static str {
        "Didot"
    }

    pub fn body_font(&self) -> &'static str {
        "Georgia"
    }

    pub fn ui_font(&self) -> &'static str {
        ".SystemUIFont"
    }

    pub fn mono_font(&self) -> &'static str {
        "Menlo"
    }

    /// The manuscript editor, tinted to match the app palette.
    pub fn editor_style_with(&self, body_font: &str, mono_font: &str) -> EditorStyle {
        EditorStyle {
            body_font: body_font.into(),
            mono_font: mono_font.into(),
            script_font: "Source Serif 4".into(),
            screenplay_font: "Courier Prime".into(),
            font_size: 19.0,
            line_height: 1.65,
            max_width: 680.0,
            padding_y: 16.0,
            padding_x: 0.0,
            theme: EditorTheme {
                background: self.editor_bg,
                text: self.text,
                muted: self.text_muted,
                accent: self.accent,
                link: self.link,
                selection: self.selection,
                caret: self.accent,
                quote_bar: self.border_strong,
                misspelling: self.danger,
                marked_text: self.accent,
                code_background: self.elevated_bg,
                tag_background: self.accent_soft,
            },
        }
    }
}
