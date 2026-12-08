//! Visual style of the editor: fonts, sizes and colours per block kind.

use gpui::{FontStyle, FontWeight, Hsla, Pixels, SharedString, px, rgb, rgba};
use nugget_doc::BlockKind;

/// Colours for one appearance (light or dark).
#[derive(Debug, Clone)]
pub struct EditorTheme {
    pub background: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub link: Hsla,
    pub selection: Hsla,
    pub caret: Hsla,
    pub quote_bar: Hsla,
    pub misspelling: Hsla,
    pub marked_text: Hsla,
    pub code_background: Hsla,
    /// Background behind `[expression tags]` in the manuscript.
    pub tag_background: Hsla,
}

impl EditorTheme {
    /// Warm paper, ink-like text: the light Nugget workspace.
    pub fn light() -> Self {
        Self {
            background: rgb(0xFFFDF8).into(),
            text: rgb(0x1F1D1A).into(),
            muted: rgb(0x6B655B).into(),
            accent: rgb(0xC08A1E).into(),
            link: rgb(0x85590B).into(),
            selection: rgba(0xF6E3B4CC).into(),
            caret: rgb(0x1F1D1A).into(),
            quote_bar: rgb(0xD4CCBC).into(),
            misspelling: rgb(0xB4532A).into(),
            marked_text: rgb(0x85590B).into(),
            code_background: rgb(0xF0EBE0).into(),
            tag_background: rgba(0xF1E2BE99).into(),
        }
    }

    /// Low-glare dark workspace.
    pub fn dark() -> Self {
        Self {
            background: rgb(0x211F1B).into(),
            text: rgb(0xE4DED2).into(),
            muted: rgb(0xA39C8E).into(),
            accent: rgb(0xD9A441).into(),
            link: rgb(0xE3B04B).into(),
            selection: rgba(0x4A3A14CC).into(),
            caret: rgb(0xF3EEE3).into(),
            quote_bar: rgb(0x45403A).into(),
            misspelling: rgb(0xF08C6C).into(),
            marked_text: rgb(0xE3B04B).into(),
            code_background: rgb(0x2E2B25).into(),
            tag_background: rgba(0x5A461B99).into(),
        }
    }
}

/// Fonts and measurements for the manuscript.
#[derive(Debug, Clone)]
pub struct EditorStyle {
    pub body_font: SharedString,
    pub mono_font: SharedString,
    /// Font used for superscript and subscript runs. It should carry the
    /// `sups`/`subs` OpenType features; the system font does on macOS.
    pub script_font: SharedString,
    /// Screenplay elements use Courier, as every script does.
    pub screenplay_font: SharedString,
    /// Body text size in pixels.
    pub font_size: f32,
    /// Line height as a multiple of the font size.
    pub line_height: f32,
    /// Maximum width of the text column, for a comfortable measure.
    pub max_width: f32,
    /// Space above and below the text column.
    pub padding_y: f32,
    pub padding_x: f32,
    pub theme: EditorTheme,
}

impl Default for EditorStyle {
    fn default() -> Self {
        Self {
            // Georgia ships with macOS; swap for "Source Serif 4" if installed.
            body_font: "Georgia".into(),
            mono_font: "Menlo".into(),
            script_font: ".SystemUIFont".into(),
            screenplay_font: "Courier Prime".into(),
            font_size: 19.0,
            line_height: 1.65,
            max_width: 680.0,
            padding_y: 56.0,
            padding_x: 32.0,
            theme: EditorTheme::light(),
        }
    }
}

/// Measurements for one block kind.
#[derive(Debug, Clone, Copy)]
pub struct BlockMetrics {
    pub font_size: Pixels,
    pub line_height: Pixels,
    pub weight: FontWeight,
    pub style: FontStyle,
    pub space_before: Pixels,
    pub space_after: Pixels,
    /// Extra left inset for the text (lists, quotes).
    pub inset: Pixels,
    pub centered: bool,
    pub muted: bool,
    /// Render in the monospace face (tables).
    pub mono: bool,
    /// Render in the screenplay face (Courier Prime).
    pub screenplay: bool,
    /// Space kept free on the right (screenplay dialogue is a narrow column).
    pub right_inset: Pixels,
}

impl EditorStyle {
    pub fn dark() -> Self {
        Self {
            theme: EditorTheme::dark(),
            ..Self::default()
        }
    }

    pub fn metrics(&self, kind: BlockKind, indent: u8) -> BlockMetrics {
        let base = self.font_size;
        if kind.is_screenplay() {
            return self.screenplay_metrics(kind);
        }
        let (scale, weight, style, before, after) = match kind {
            BlockKind::Heading1 => (1.7, FontWeight::BOLD, FontStyle::Normal, 1.4, 0.5),
            BlockKind::Heading2 => (1.4, FontWeight::BOLD, FontStyle::Normal, 1.2, 0.4),
            BlockKind::Heading3 => (1.15, FontWeight::BOLD, FontStyle::Normal, 1.0, 0.3),
            BlockKind::Epigraph => (0.95, FontWeight::NORMAL, FontStyle::Italic, 0.6, 1.2),
            BlockKind::Quote => (1.0, FontWeight::NORMAL, FontStyle::Italic, 0.2, 0.9),
            BlockKind::Poem => (1.0, FontWeight::NORMAL, FontStyle::Normal, 0.0, 0.0),
            BlockKind::Bullet | BlockKind::Ordered | BlockKind::Task | BlockKind::TaskDone => {
                (1.0, FontWeight::NORMAL, FontStyle::Normal, 0.0, 0.35)
            }
            BlockKind::SceneBreak => (1.0, FontWeight::NORMAL, FontStyle::Normal, 0.6, 1.0),
            BlockKind::Rule => (1.0, FontWeight::NORMAL, FontStyle::Normal, 0.8, 0.8),
            BlockKind::Table => (0.92, FontWeight::NORMAL, FontStyle::Normal, 0.0, 0.0),
            BlockKind::Diagram => (1.0, FontWeight::NORMAL, FontStyle::Normal, 0.5, 0.6),
            BlockKind::Paragraph => (1.0, FontWeight::NORMAL, FontStyle::Normal, 0.0, 0.9),
            _ => (1.0, FontWeight::NORMAL, FontStyle::Normal, 0.0, 0.9),
        };
        let font_size = base * scale;
        let line_height = if kind.is_heading() {
            font_size * 1.25
        } else {
            font_size * self.line_height
        };
        let list_inset = if kind.is_list() { 28.0 } else { 0.0 };
        let inset = match kind {
            BlockKind::Quote => 28.0,
            BlockKind::Epigraph => 64.0,
            _ => list_inset,
        } + indent as f32 * 28.0;
        BlockMetrics {
            font_size: px(font_size),
            line_height: px(line_height),
            weight,
            style,
            space_before: px(base * before),
            space_after: px(base * after),
            inset: px(inset),
            centered: matches!(kind, BlockKind::SceneBreak),
            muted: matches!(kind, BlockKind::TaskDone),
            // Table cells are shaped as their own lines and use the body face
            // so prose inside them reads like the manuscript.
            mono: false,
            screenplay: false,
            right_inset: px(0.),
        }
    }

    /// Standard screenplay layout scaled to the text column, which stands for
    /// the 6 in between a script page's margins (1.5 in left, 1 in right).
    fn screenplay_metrics(&self, kind: BlockKind) -> BlockMetrics {
        let inch = self.max_width / 6.0;
        let size = self.font_size * 0.9;
        let line = size * 1.25;
        // (left inset, right inset) in inches from the 1.5 in margin.
        let (left, right, before, after) = match kind {
            BlockKind::SceneHeading => (0.0, 0.0, 1.0, 1.0),
            BlockKind::Shot => (0.0, 0.0, 1.0, 1.0),
            BlockKind::Action => (0.0, 0.0, 0.0, 1.0),
            BlockKind::Character => (2.2, 0.0, 0.0, 0.0),
            BlockKind::Parenthetical => (1.6, 2.4, 0.0, 0.0),
            BlockKind::Dialogue => (1.0, 1.5, 0.0, 1.0),
            BlockKind::Transition => (4.0, 0.0, 0.0, 1.0),
            _ => (0.0, 0.0, 0.0, 1.0),
        };
        BlockMetrics {
            font_size: px(size),
            line_height: px(line),
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
            space_before: px(line * before),
            space_after: px(line * after),
            inset: px(left * inch),
            centered: false,
            muted: false,
            mono: false,
            screenplay: true,
            right_inset: px(right * inch),
        }
    }
}
