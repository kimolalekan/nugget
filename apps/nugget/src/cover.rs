//! Cover studio state: the saved design in `cover.toml` and the images
//! (artwork, history, barcode, author photo) held in memory and written under
//! `cover/`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{Image, ImageFormat};
use serde::{Deserialize, Serialize};

const FILE: &str = "cover.toml";
const ART_DIR: &str = "cover";
/// Keep this many generated/uploaded images with a cover.
pub const HISTORY_LIMIT: usize = 20;

/// Text colours offered in the studio (0xRRGGBB).
pub const TEXT_COLORS: [(u32, &str); 5] = [
    (0xF7F2E7, "Ivory"),
    (0xE8D8AE, "Cream"),
    (0xD9A441, "Gold"),
    (0x2A2A2A, "Ink"),
    (0xFFFFFF, "White"),
];

/// Cover/background colours offered in the studio (0xRRGGBB).
pub const COVER_COLORS: [(u32, &str); 6] = [
    (0x1E2A4A, "Indigo"),
    (0xEDE7DA, "Sand"),
    (0x2E4A3A, "Forest"),
    (0x8C3B2E, "Rust"),
    (0x141414, "Black"),
    (0xD9C7A8, "Parchment"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverStyle {
    Minimal,
    Painterly,
    Geometric,
    Photographic,
}

impl CoverStyle {
    pub const ALL: [CoverStyle; 4] = [
        CoverStyle::Minimal,
        CoverStyle::Painterly,
        CoverStyle::Geometric,
        CoverStyle::Photographic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CoverStyle::Minimal => "Minimal",
            CoverStyle::Painterly => "Painterly",
            CoverStyle::Geometric => "Geometric",
            CoverStyle::Photographic => "Photographic",
        }
    }

    /// Added to the prompt sent to the image model.
    pub fn prompt(self) -> &'static str {
        match self {
            CoverStyle::Minimal => "minimal, restrained palette, lots of negative space",
            CoverStyle::Painterly => "painterly, textured brushwork, warm light",
            CoverStyle::Geometric => "geometric abstraction, clean shapes, strong composition",
            CoverStyle::Photographic => "photographic, cinematic light, shallow depth of field",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TitlePosition {
    Top,
    Center,
    Bottom,
}

impl TitlePosition {
    pub const ALL: [TitlePosition; 3] = [
        TitlePosition::Top,
        TitlePosition::Center,
        TitlePosition::Bottom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TitlePosition::Top => "Top",
            TitlePosition::Center => "Center",
            TitlePosition::Bottom => "Bottom",
        }
    }
}

/// Which face of the book the studio is showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverView {
    #[default]
    Front,
    Spine,
    Back,
    FullWrap,
}

impl CoverView {
    pub const ALL: [CoverView; 4] = [
        CoverView::Front,
        CoverView::Spine,
        CoverView::Back,
        CoverView::FullWrap,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CoverView::Front => "Front",
            CoverView::Spine => "Spine",
            CoverView::Back => "Back",
            CoverView::FullWrap => "Full wrap",
        }
    }
}

/// How the print cover is assembled: designed in Nugget or from three images.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverMode {
    #[default]
    Design,
    MyFiles,
}

impl CoverMode {
    pub const ALL: [CoverMode; 2] = [CoverMode::Design, CoverMode::MyFiles];

    pub fn label(self) -> &'static str {
        match self {
            CoverMode::Design => "Design in Nugget",
            CoverMode::MyFiles => "Use my own files",
        }
    }
}

/// Where the author name sits on the front cover.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthorPosition {
    Top,
    #[default]
    Bottom,
}

impl AuthorPosition {
    pub const ALL: [AuthorPosition; 2] = [AuthorPosition::Top, AuthorPosition::Bottom];

    pub fn label(self) -> &'static str {
        match self {
            AuthorPosition::Top => "Top",
            AuthorPosition::Bottom => "Bottom",
        }
    }
}

/// Which way the spine text reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpineDirection {
    #[default]
    TopToBottom,
    BottomToTop,
}

impl SpineDirection {
    pub const ALL: [SpineDirection; 2] = [SpineDirection::TopToBottom, SpineDirection::BottomToTop];

    pub fn label(self) -> &'static str {
        match self {
            SpineDirection::TopToBottom => "Top to bottom",
            SpineDirection::BottomToTop => "Bottom to top",
        }
    }
}

/// Paper stock, which sets spine thickness.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaperStock {
    #[default]
    White,
    Cream,
    #[serde(alias = "colour")]
    StandardColour,
    PremiumColour,
}

impl PaperStock {
    pub const ALL: [PaperStock; 4] = [
        PaperStock::White,
        PaperStock::Cream,
        PaperStock::StandardColour,
        PaperStock::PremiumColour,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PaperStock::White => "White",
            PaperStock::Cream => "Cream",
            PaperStock::StandardColour => "Standard",
            PaperStock::PremiumColour => "Premium",
        }
    }

    pub fn export_paper(self) -> nugget_export::Paper {
        match self {
            PaperStock::White => nugget_export::Paper::White,
            PaperStock::Cream => nugget_export::Paper::Cream,
            PaperStock::StandardColour => nugget_export::Paper::StandardColour,
            PaperStock::PremiumColour => nugget_export::Paper::PremiumColour,
        }
    }
}

/// Where the back-cover barcode comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarcodeChoice {
    #[default]
    Printer,
    Upload,
    None,
}

impl BarcodeChoice {
    pub const ALL: [BarcodeChoice; 3] = [
        BarcodeChoice::Printer,
        BarcodeChoice::Upload,
        BarcodeChoice::None,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BarcodeChoice::Printer => "The printer adds it",
            BarcodeChoice::Upload => "Upload my own barcode",
            BarcodeChoice::None => "No barcode",
        }
    }
}

/// Print service, which decides bleed, safe margins and spine conventions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Printer {
    #[default]
    AmazonKdp,
    IngramSpark,
    Generic,
}

impl Printer {
    pub const ALL: [Printer; 3] = [Printer::AmazonKdp, Printer::IngramSpark, Printer::Generic];

    pub fn label(self) -> &'static str {
        match self {
            Printer::AmazonKdp => "Amazon KDP",
            Printer::IngramSpark => "IngramSpark",
            Printer::Generic => "Generic",
        }
    }

    pub fn export_printer(self) -> nugget_export::Printer {
        match self {
            Printer::AmazonKdp => nugget_export::Printer::AmazonKdp,
            Printer::IngramSpark => nugget_export::Printer::IngramSpark,
            Printer::Generic => nugget_export::Printer::Generic,
        }
    }
}

/// One generated or uploaded image saved with the cover.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CoverRecord {
    /// File name under `cover/`.
    pub file: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub style: Option<CoverStyle>,
    #[serde(default)]
    pub model: String,
    /// Unix seconds.
    #[serde(default)]
    pub created: i64,
    /// Whether the image came from the image model.
    #[serde(default)]
    pub ai: bool,
}

/// The part of the cover studio that is saved to `cover.toml`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CoverDesign {
    #[serde(default)]
    pub prompt: String,
    pub style: CoverStyle,
    /// Provider id used for generation, e.g. "openai_images".
    pub model: String,
    pub title_font: String,
    /// Coordinated title style (case, weight, tracking, subtitle shaping).
    #[serde(default)]
    pub title_style: nugget_export::TitleStyle,
    pub author: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    pub title_position: TitlePosition,
    pub text_color: u32,
    /// `None` means the field was absent (older cover); with artwork those
    /// covers use automatic text colour.
    #[serde(default)]
    pub text_color_auto: Option<bool>,
    pub bg_color: u32,
    /// Artwork filename under `cover/`.
    #[serde(default)]
    pub artwork: Option<String>,
    /// Use three uploaded images instead of the designed cover.
    #[serde(default)]
    pub mode: CoverMode,
    #[serde(default)]
    pub own_front: Option<String>,
    #[serde(default)]
    pub own_spine: Option<String>,
    #[serde(default)]
    pub own_back: Option<String>,
    #[serde(default = "default_variations")]
    pub variations: u32,

    // --- studio views and print options -----------------------------------
    #[serde(default)]
    pub view: CoverView,
    /// Whether trim, bleed and safe-area guides are drawn. On by default so a
    /// new cover never hides where the printer will trim.
    #[serde(default = "yes")]
    pub guides: bool,
    #[serde(default = "default_title_size")]
    pub title_size: f32,
    #[serde(default)]
    pub author_position: AuthorPosition,
    /// Add a soft shade behind the title when it sits on busy artwork.
    #[serde(default = "yes")]
    pub keep_text_readable: bool,

    // --- back cover -------------------------------------------------------
    #[serde(default)]
    pub headline: String,
    #[serde(default)]
    pub blurb: String,
    #[serde(default)]
    pub author_bio: String,
    #[serde(default)]
    pub barcode: BarcodeChoice,
    /// Uploaded barcode filename under `cover/`.
    #[serde(default)]
    pub barcode_image: Option<String>,
    /// Author photo filename under `cover/`.
    #[serde(default)]
    pub author_photo: Option<String>,
    #[serde(default = "yes")]
    pub use_front_background: bool,

    // --- spine and print --------------------------------------------------
    #[serde(default)]
    pub publisher: String,
    #[serde(default = "yes")]
    pub show_spine_text: bool,
    #[serde(default)]
    pub spine_direction: SpineDirection,
    #[serde(default)]
    pub paper: PaperStock,
    #[serde(default)]
    pub printer: Printer,

    // --- saved state ------------------------------------------------------
    /// Last real Typst page count, so the spine is right on the next open.
    #[serde(default)]
    pub page_count: Option<u32>,
    #[serde(default)]
    pub ai_generated: bool,
    /// Saved artwork history, newest first.
    #[serde(default)]
    pub history: Vec<CoverRecord>,
}

fn yes() -> bool {
    true
}

fn default_title_size() -> f32 {
    nugget_export::TITLE_SIZES_PT[1]
}

fn default_variations() -> u32 {
    2
}

impl CoverDesign {
    pub fn for_book(title: &str, subtitle: &str, author: &str, font: &str, model: &str) -> Self {
        let _ = title;
        Self {
            prompt: String::new(),
            style: CoverStyle::Minimal,
            model: model.to_string(),
            title_font: font.to_string(),
            title_style: nugget_export::TitleStyle::Classic,
            author: author.to_string(),
            subtitle: if subtitle.trim().is_empty() {
                None
            } else {
                Some(subtitle.to_string())
            },
            title_position: TitlePosition::Top,
            text_color: TEXT_COLORS[0].0,
            text_color_auto: None,
            bg_color: COVER_COLORS[0].0,
            artwork: None,
            mode: CoverMode::Design,
            own_front: None,
            own_spine: None,
            own_back: None,
            variations: default_variations(),
            view: CoverView::Front,
            guides: true,
            title_size: default_title_size(),
            author_position: AuthorPosition::Bottom,
            keep_text_readable: true,
            headline: String::new(),
            blurb: String::new(),
            author_bio: String::new(),
            barcode: BarcodeChoice::Printer,
            barcode_image: None,
            author_photo: None,
            use_front_background: true,
            publisher: String::new(),
            show_spine_text: true,
            spine_direction: SpineDirection::TopToBottom,
            paper: PaperStock::White,
            printer: Printer::AmazonKdp,
            page_count: None,
            ai_generated: false,
            history: Vec::new(),
        }
    }

    pub fn load(root: &Path) -> Option<Self> {
        let text = fs::read_to_string(root.join(FILE)).ok()?;
        toml::from_str(&text).ok()
    }

    pub fn save(&self, root: &Path) -> Result<(), String> {
        let text = toml::to_string_pretty(self).map_err(|err| err.to_string())?;
        fs::write(root.join(FILE), text).map_err(|err| err.to_string())
    }

    /// Clears the old seeded prompt sentence, if this cover has one.
    pub fn migrate(&mut self) {
        if is_seeded_prompt(&self.prompt) {
            self.prompt.clear();
        }
    }

    pub fn art_dir(root: &Path) -> PathBuf {
        root.join(ART_DIR)
    }

    pub fn read_image(root: &Path, name: &str) -> Option<CoverArt> {
        let bytes = fs::read(Self::art_dir(root).join(name)).ok()?;
        CoverArt::from_bytes(bytes)
    }

    pub fn write_image(root: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
        let directory = Self::art_dir(root);
        fs::create_dir_all(&directory).map_err(|err| err.to_string())?;
        fs::write(directory.join(name), bytes).map_err(|err| err.to_string())
    }

    #[allow(dead_code)]
    pub fn remove_image(root: &Path, name: &str) {
        let _ = fs::remove_file(Self::art_dir(root).join(name));
    }
}

/// True for the sentence older builds seeded into the prompt box.
pub fn is_seeded_prompt(prompt: &str) -> bool {
    let prompt = prompt.trim();
    prompt.starts_with("Artwork for “") && prompt.contains("Describe the mood, imagery and colours")
}

#[derive(Clone)]
pub struct CoverArt {
    pub image: Arc<Image>,
    pub bytes: Arc<Vec<u8>>,
    pub extension: &'static str,
    /// Pixel size, when it can be read from the file header.
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl CoverArt {
    pub fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        let (format, extension) = detect(&bytes)?;
        let dimensions = image_dimensions(&bytes);
        let image = Image::from_bytes(format, bytes.clone());
        Some(Self {
            image: Arc::new(image),
            bytes: Arc::new(bytes),
            extension,
            width: dimensions.map(|(w, _)| w),
            height: dimensions.map(|(_, h)| h),
        })
    }
}

fn detect(bytes: &[u8]) -> Option<(ImageFormat, &'static str)> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some((ImageFormat::Jpeg, "jpg"))
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some((ImageFormat::Png, "png"))
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some((ImageFormat::Webp, "webp"))
    } else if bytes.starts_with(b"GIF8") {
        Some((ImageFormat::Gif, "gif"))
    } else if bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") {
        Some((ImageFormat::Svg, "svg"))
    } else {
        None
    }
}

/// Reads pixel dimensions from PNG, JPEG, GIF and WebP headers.
fn image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) && bytes.len() >= 24 {
        let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
        return Some((w, h));
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            if marker == 0xD8 || marker == 0xD9 || marker == 0x01 {
                i += 2;
                continue;
            }
            let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
            if matches!(
                marker,
                0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
            ) {
                let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
                return Some((w, h));
            }
            i += 2 + len;
        }
    }
    if bytes.starts_with(b"GIF8") && bytes.len() >= 10 {
        let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
        let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
        return Some((w, h));
    }
    if bytes.len() >= 16 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return webp_dimensions(bytes);
    }
    None
}

/// Reads the canvas size from a WebP container (VP8X, VP8 lossy or VP8L).
fn webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let chunk = bytes.get(12..16)?;
    match chunk {
        b"VP8X" if bytes.len() >= 30 => {
            let w = 1 + u24_le(bytes.get(24..27)?);
            let h = 1 + u24_le(bytes.get(27..30)?);
            Some((w, h))
        }
        b"VP8 " if bytes.len() >= 30 => {
            if bytes.get(23..26)? != [0x9d, 0x01, 0x2a] {
                return None;
            }
            let w = u16::from_le_bytes([bytes[26], bytes[27]]) as u32 & 0x3FFF;
            let h = u16::from_le_bytes([bytes[28], bytes[29]]) as u32 & 0x3FFF;
            Some((w, h))
        }
        b"VP8L" if bytes.len() >= 25 => {
            if bytes[20] != 0x2F {
                return None;
            }
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            Some((w, h))
        }
        _ => None,
    }
}

fn u24_le(bytes: &[u8]) -> u32 {
    bytes[0] as u32 | (bytes[1] as u32) << 8 | (bytes[2] as u32) << 16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn riff(chunk: &[u8], body: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&((body.len() + 8) as u32).to_le_bytes());
        bytes.extend_from_slice(b"WEBP");
        bytes.extend_from_slice(chunk);
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend_from_slice(body);
        bytes
    }

    #[test]
    fn reads_vp8x_dimensions() {
        let mut body = vec![0u8; 10];
        body[4..7].copy_from_slice(&(799u32).to_le_bytes()[..3]);
        body[7..10].copy_from_slice(&(1199u32).to_le_bytes()[..3]);
        let bytes = riff(b"VP8X", &body);
        assert_eq!(image_dimensions(&bytes), Some((800, 1200)));
    }

    #[test]
    fn reads_vp8_dimensions() {
        let mut body = vec![0u8; 10];
        body[3..6].copy_from_slice(&[0x9d, 0x01, 0x2a]);
        body[6..8].copy_from_slice(&640u16.to_le_bytes());
        body[8..10].copy_from_slice(&480u16.to_le_bytes());
        let bytes = riff(b"VP8 ", &body);
        assert_eq!(image_dimensions(&bytes), Some((640, 480)));
    }

    #[test]
    fn reads_vp8l_dimensions() {
        let mut body = vec![0u8; 5];
        body[0] = 0x2f;
        let bits = 499u32 | (699u32 << 14);
        body[1..5].copy_from_slice(&bits.to_le_bytes());
        let bytes = riff(b"VP8L", &body);
        assert_eq!(image_dimensions(&bytes), Some((500, 700)));
    }
}
