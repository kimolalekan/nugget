//! A print cover wrap: back, spine and front on one Typst page with bleed.
//!
//! The same source is used for the PDF export and for every studio preview, so
//! what the author sees is what gets printed. Every measurement comes from the
//! selected printer's [`crate::PrinterSpec`]; nothing here hard-codes bleed,
//! safe margins, barcode geometry or the spine-text minimum.

use std::io::Cursor;

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Label, Selector, Value};
use typst::introspection::{Introspector, MetadataElem};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::{LazyHash, PicoStr};
use typst::{Library, LibraryExt, World};
use typst_layout::PagedDocument;

use serde::{Deserialize, Serialize};

use crate::cover::{
    AUTHOR_BASELINE_IN, AUTHOR_RATIO, AUTHOR_TRACKING_EM, BACK_BIO_PT, BACK_BLURB_GAP_IN,
    BACK_BLURB_LINE_HEIGHT, BACK_BLURB_PT, BACK_HEADLINE_LINE_HEIGHT, BACK_HEADLINE_PT,
    BACK_HEADLINE_TOP_IN, BACK_PHOTO_GAP_IN, BACK_PHOTO_GUTTER_IN, BACK_PHOTO_SIZE_IN,
    BACK_PUBLISHER_PT, BARCODE_HEIGHT_INCHES, BARCODE_INSET_INCHES, BARCODE_WIDTH_INCHES,
    CoverScale, Paper, Printer, SPINE_AUTHOR_GAP_IN, SPINE_MAX_FONT_SCALE,
    SPINE_PUBLISHER_BOTTOM_IN, SPINE_PUBLISHER_MAX_IN, SPINE_PUBLISHER_SCALE, SPINE_TEXT_BOTTOM_IN,
    SPINE_TEXT_EDGE_IN, SPINE_TEXT_TOP_IN, SUBTITLE_GAP_IN, SUBTITLE_LEADING_EM, SUBTITLE_RATIO,
    TITLE_AUTHOR_GAP_IN, TITLE_AUTHOR_TOP_GAP_IN, TITLE_BOTTOM_IN, TITLE_MAX_INSET_IN,
    TITLE_TOP_IN, author_min_pt, design_margin, printer_spec, subtitle_min_pt,
};
use crate::error::ExportError;
use crate::pdf::{fonts, typst_str};

/// Artwork embedded into the cover source.
#[derive(Clone, Debug)]
pub struct CoverImage {
    /// File name referenced from the Typst source, e.g. `artwork.png`.
    pub name: String,
    pub bytes: Vec<u8>,
}

/// A measured box in wrap inches, with the origin at the top-left of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CoverBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl CoverBox {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn intersects(&self, other: &CoverBox) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    /// How far this box reaches beyond `other` on its worst side, in inches.
    pub fn overshoot(&self, other: &CoverBox) -> f32 {
        (other.x - self.x)
            .max(self.right() - other.right())
            .max(other.y - self.y)
            .max(self.bottom() - other.bottom())
            .max(0.0)
    }
}

/// One text element measured from the laid-out Typst document.
#[derive(Clone, Debug, PartialEq)]
pub struct CoverTextElement {
    /// Dotted name written by the layout, e.g. `front.title`.
    pub name: String,
    pub bounds: CoverBox,
}

#[derive(Clone, Debug, Default)]
pub struct CoverMeasurements {
    pub elements: Vec<CoverTextElement>,
    /// The title size chosen by the layout, and the size actually drawn.
    /// `used_pt == 0` means the title does not fit at all.
    pub title_fit: Option<TitleFit>,
    /// The spine sizes actually drawn. `title_pt == 0` means spine text was
    /// hidden because the title is too long for the spine.
    pub spine_fit: Option<SpineFit>,
}

/// The outcome of fitting the front-cover title.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TitleFit {
    pub chosen_pt: f32,
    pub used_pt: f32,
}

/// The outcome of fitting spine text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpineFit {
    pub title_pt: f32,
    pub author_pt: f32,
}

impl CoverMeasurements {
    pub fn get(&self, name: &str) -> Option<&CoverBox> {
        self.elements
            .iter()
            .find(|element| element.name == name)
            .map(|element| &element.bounds)
    }

    pub fn title_fit(&self) -> Option<TitleFit> {
        self.title_fit
    }

    pub fn spine_fit(&self) -> Option<SpineFit> {
        self.spine_fit
    }

    /// The thickest measured spine element, in inches.
    pub fn spine_thickness(&self) -> Option<f32> {
        self.elements
            .iter()
            .filter(|element| element.name.starts_with("spine."))
            .map(|element| element.bounds.h)
            .fold(None, |acc, h| Some(acc.map_or(h, |a: f32| a.max(h))))
    }
}

/// Which part of the wrap an element sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverTextArea {
    Front,
    Back,
    Spine,
}

impl CoverTextArea {
    pub fn label(self) -> &'static str {
        match self {
            CoverTextArea::Front => "front",
            CoverTextArea::Back => "back",
            CoverTextArea::Spine => "spine",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverIssueKind {
    OutsideSafeArea,
    OverlapsBarcode,
}

/// A measured text element that fails a print check.
#[derive(Clone, Debug, PartialEq)]
pub struct CoverTextIssue {
    /// Display name, e.g. `Subtitle`.
    pub element: String,
    pub area: CoverTextArea,
    pub kind: CoverIssueKind,
    /// Distance outside the safe area (or overlap depth), in inches.
    pub amount: f32,
}

/// What to reserve in the barcode corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarcodeMode {
    /// No barcode area at all.
    None,
    /// Leave the area clear; the printer adds the barcode.
    Printer,
    /// Place the supplied barcode image in the area.
    Image,
}

/// A coordinated front-cover title style. The preset decides case, weight,
/// tracking, line height and subtitle shaping; the author may still override
/// the font afterwards without losing the rest of the preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TitleStyle {
    #[default]
    Classic,
    Modern,
    Elegant,
}

impl TitleStyle {
    pub const ALL: [TitleStyle; 3] = [TitleStyle::Classic, TitleStyle::Modern, TitleStyle::Elegant];

    pub fn label(self) -> &'static str {
        match self {
            TitleStyle::Classic => "Classic",
            TitleStyle::Modern => "Modern",
            TitleStyle::Elegant => "Elegant",
        }
    }

    /// The font a preset starts with. Changing the font later keeps the other
    /// preset settings.
    pub fn default_font(self) -> &'static str {
        match self {
            TitleStyle::Classic => "Source Serif 4 Display",
            TitleStyle::Modern => "Source Sans 3",
            TitleStyle::Elegant => "Cormorant Garamond",
        }
    }

    pub fn uppercase(self) -> bool {
        matches!(self, TitleStyle::Modern)
    }

    pub fn weight(self) -> &'static str {
        match self {
            TitleStyle::Classic => "semibold",
            TitleStyle::Modern => "bold",
            TitleStyle::Elegant => "light",
        }
    }

    /// Tracking in em: -1% for Classic, 4% for Modern, 2% for Elegant.
    pub fn tracking_em(self) -> f32 {
        match self {
            TitleStyle::Classic => -0.01,
            TitleStyle::Modern => 0.04,
            TitleStyle::Elegant => 0.02,
        }
    }

    pub fn line_height(self) -> f32 {
        match self {
            TitleStyle::Classic | TitleStyle::Modern => 1.05,
            TitleStyle::Elegant => 1.1,
        }
    }

    /// A slightly looser line height once the title wraps, so descenders never
    /// touch the following line.
    pub fn wrapped_line_height(self) -> f32 {
        match self {
            TitleStyle::Classic | TitleStyle::Modern => 1.12,
            TitleStyle::Elegant => 1.15,
        }
    }
}

/// Everything the cover layout needs. Positions and choices are flattened to
/// plain values so this crate does not depend on the app's UI types.
#[derive(Clone, Debug)]
pub struct CoverOptions {
    /// Trim size in inches.
    pub trim: (f32, f32),
    /// Spine width in inches.
    pub spine: f32,
    pub bleed: f32,
    pub safe: f32,
    pub pages: u32,
    /// Minimum pages that can carry spine text for this printer.
    pub min_spine_pages: u32,
    /// Clearance from each spine edge for spine text.
    pub spine_text_margin: f32,
    pub title: String,
    pub subtitle: String,
    pub author: String,
    /// Family names as Typst knows them.
    pub title_font: String,
    pub body_font: String,
    /// Case, weight, tracking and subtitle shaping for the title.
    pub title_style: TitleStyle,
    pub title_size_pt: f32,
    pub title_top: bool,
    pub title_center: bool,
    pub author_top: bool,
    pub keep_text_readable: bool,
    /// Resolved text colours: title/subtitle and author can differ.
    pub title_color: u32,
    pub author_color: u32,
    pub text_color: u32,
    pub bg_color: u32,
    /// Resolved back and spine colours (sampled from the artwork when enabled).
    pub back_bg: u32,
    pub back_text: u32,
    pub spine_bg: u32,
    pub spine_text: u32,
    pub headline: String,
    pub blurb: String,
    pub author_bio: String,
    pub publisher: String,
    pub barcode: BarcodeMode,
    pub barcode_image: Option<CoverImage>,
    pub author_photo: Option<CoverImage>,
    pub match_front: bool,
    pub show_spine_text: bool,
    pub spine_top_to_bottom: bool,
    pub artwork: Option<CoverImage>,
    /// Use the three uploaded parts instead of the designed cover.
    pub my_files: bool,
    pub own_front: Option<CoverImage>,
    pub own_spine: Option<CoverImage>,
    pub own_back: Option<CoverImage>,
    /// Editorial placeholder text is drawn only for the studio preview.
    pub preview: bool,
    /// Adds an AI-generated note to the exported PDF metadata.
    pub ai_generated: bool,
}

impl CoverOptions {
    /// Full wrap size in inches, including bleed.
    pub fn wrap_size(&self) -> (f32, f32) {
        (
            self.trim.0 * 2.0 + self.spine + self.bleed * 2.0,
            self.trim.1 + self.bleed * 2.0,
        )
    }

    /// Spine text is only used on books thick enough to carry it.
    pub fn spine_has_text(&self) -> bool {
        self.show_spine_text && self.pages >= self.min_spine_pages && self.spine_fits_text()
    }

    pub fn spine_fits_text(&self) -> bool {
        // There must be at least a sliver of room inside the per-edge margin.
        // The measured check reports if the chosen text is actually too thick.
        self.spine_safe_width() * 72.0 >= 2.0
    }

    /// The safe band inside the spine that spine text should stay within.
    pub fn spine_safe_width(&self) -> f32 {
        (self.spine - 2.0 * self.spine_text_margin).max(0.0)
    }

    /// Barcode rectangle in wrap inches, bottom-right of the back trim.
    pub fn barcode_rect(&self) -> (f32, f32, f32, f32) {
        let x = self.bleed + self.trim.0 - BARCODE_INSET_INCHES - BARCODE_WIDTH_INCHES;
        let y = self.bleed + self.trim.1 - BARCODE_INSET_INCHES - BARCODE_HEIGHT_INCHES;
        (x, y, BARCODE_WIDTH_INCHES, BARCODE_HEIGHT_INCHES)
    }

    /// Front trim origin in wrap inches.
    pub fn front_origin(&self) -> (f32, f32) {
        (self.bleed + self.trim.0 + self.spine, self.bleed)
    }

    /// Build options for a printer, filling in the shared measurements.
    pub fn for_printer(mut self, printer: Printer, paper: Paper) -> Self {
        let spec = printer_spec(printer);
        self.bleed = spec.bleed;
        self.safe = spec.safe;
        self.min_spine_pages = spec.min_spine_pages;
        self.spine_text_margin = spec.spine_text_margin;
        self.spine = crate::cover::spine_width_for(self.pages, paper, printer);
        self
    }
}

fn inches(v: f32) -> String {
    format!("{v:.4}in")
}

fn color(c: u32) -> String {
    format!("rgb(\"#{c:06X}\")")
}

/// A colour with an explicit alpha, for faint preview placeholders.
fn color_alpha(c: u32, alpha_percent: u32) -> String {
    let r = (c >> 16) & 0xFF;
    let g = (c >> 8) & 0xFF;
    let b = c & 0xFF;
    format!("rgb({r}, {g}, {b}, {alpha_percent}%)")
}

fn luminance(color: u32) -> f32 {
    let r = ((color >> 16) & 0xFF) as f32;
    let g = ((color >> 8) & 0xFF) as f32;
    let b = (color & 0xFF) as f32;
    (0.299 * r + 0.587 * g + 0.114 * b) / 255.0
}

/// Articles, conjunctions and short prepositions that must not end a line.
const TITLE_SHORT_WORDS: [&str; 13] = [
    "a", "an", "of", "the", "and", "or", "to", "in", "on", "at", "by", "for", "with",
];

fn is_short_word(word: &str) -> bool {
    let clean = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    TITLE_SHORT_WORDS.contains(&clean.as_str())
}

/// Escapes a title for Typst, keeps short words with the word that follows,
/// and keeps the last two words together so no line ends on a lone short word.
fn no_orphan_typst(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return typst_str(text);
    }
    let mut out = String::new();
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            let keep_together = index + 1 == words.len() || is_short_word(words[index - 1]);
            out.push(if keep_together { '\u{00A0}' } else { ' ' });
        }
        out.push_str(word);
    }
    typst_str(&out)
}

/// One of the three uploaded panels in "use my own files" mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnFilePart {
    Front,
    Spine,
    Back,
}

impl OwnFilePart {
    pub fn label(self) -> &'static str {
        match self {
            OwnFilePart::Front => "Front",
            OwnFilePart::Spine => "Spine",
            OwnFilePart::Back => "Back",
        }
    }
}

/// A panel of the joined wrap, in inches from the top-left of the wrap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnSlot {
    pub part: OwnFilePart,
    pub x: f32,
    pub w: f32,
    pub h: f32,
}

/// The three panels, side by side, each the full cover height including bleed.
/// The total width is back + spine + front, i.e. the full wrap including bleed.
pub fn own_slots(trim: (f32, f32), spine: f32, bleed: f32) -> [OwnSlot; 3] {
    let h = trim.1 + bleed * 2.0;
    let outer_w = trim.0 + bleed;
    [
        OwnSlot {
            part: OwnFilePart::Front,
            x: bleed + trim.0 + spine,
            w: outer_w,
            h,
        },
        OwnSlot {
            part: OwnFilePart::Spine,
            x: bleed + trim.0,
            w: spine,
            h,
        },
        OwnSlot {
            part: OwnFilePart::Back,
            x: 0.0,
            w: outer_w,
            h,
        },
    ]
}

/// How a source image is cover-fitted into a slot: scaled by `scale`, with the
/// overhanging fraction cropped equally from both sides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoverFit {
    /// Slot inches per source pixel.
    pub scale: f32,
    /// Fraction of the source width cropped (0 when none).
    pub cropped_x: f32,
    /// Fraction of the source height cropped (0 when none).
    pub cropped_y: f32,
}

/// Cover-fit an image into a slot without stretching.
pub fn cover_fit(img_w: u32, img_h: u32, slot_w: f32, slot_h: f32) -> CoverFit {
    let img_w = img_w.max(1) as f32;
    let img_h = img_h.max(1) as f32;
    let slot_w = slot_w.max(0.01);
    let slot_h = slot_h.max(0.01);
    let scale = (slot_w / img_w).max(slot_h / img_h);
    let visible_w = slot_w / scale;
    let visible_h = slot_h / scale;
    CoverFit {
        scale,
        cropped_x: (1.0 - visible_w / img_w).max(0.0),
        cropped_y: (1.0 - visible_h / img_h).max(0.0),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnIssueSeverity {
    Info,
    Warning,
}

/// A print-check message for the uploaded files.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnFileIssue {
    pub severity: OwnIssueSeverity,
    pub message: String,
}

fn group_thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Checks the three uploaded images against the current print size. Missing
/// panels, shape mismatches, low resolution and a stale spine width all show
/// up here; the barcode reminder is added when the printer supplies it.
#[allow(clippy::too_many_arguments)]
pub fn own_file_issues(
    trim: (f32, f32),
    spine: f32,
    bleed: f32,
    front: Option<(u32, u32)>,
    spine_image: Option<(u32, u32)>,
    back: Option<(u32, u32)>,
    printer_barcode: bool,
) -> Vec<OwnFileIssue> {
    let mut issues = Vec::new();
    for slot in own_slots(trim, spine, bleed) {
        let dims = match slot.part {
            OwnFilePart::Front => front,
            OwnFilePart::Spine => spine_image,
            OwnFilePart::Back => back,
        };
        let Some((img_w, img_h)) = dims else {
            issues.push(OwnFileIssue {
                severity: OwnIssueSeverity::Warning,
                message: format!(
                    "{} image is missing. The background colour will be used.",
                    slot.part.label()
                ),
            });
            continue;
        };
        let fit = cover_fit(img_w, img_h, slot.w, slot.h);

        // Shape: after cover-fitting, one axis overhangs and is cropped.
        let wider = (img_w as f32 * fit.scale - slot.w) / slot.w;
        let taller = (img_h as f32 * fit.scale - slot.h) / slot.h;
        if wider > 0.01 {
            issues.push(OwnFileIssue {
                severity: OwnIssueSeverity::Info,
                message: format!(
                    "{} image is {:.0}% too wide; the sides will be cropped.",
                    slot.part.label(),
                    wider * 100.0
                ),
            });
        } else if taller > 0.01 {
            issues.push(OwnFileIssue {
                severity: OwnIssueSeverity::Info,
                message: format!(
                    "{} image is {:.0}% too tall; the top and bottom will be cropped.",
                    slot.part.label(),
                    taller * 100.0
                ),
            });
        }

        // Resolution at the printed size.
        let dpi = (1.0 / fit.scale).round() as u32;
        if dpi < 300 {
            issues.push(OwnFileIssue {
                severity: OwnIssueSeverity::Warning,
                message: format!(
                    "{} image is {dpi} dpi at print size. Upload at least {} × {} px for sharp print.",
                    slot.part.label(),
                    group_thousands((slot.w * 300.0).round() as u32),
                    group_thousands((slot.h * 300.0).round() as u32),
                ),
            });
        }

        // A spine image keeps the proportions it was drawn at. Compare the
        // width it was made for with the width this book now needs.
        if slot.part == OwnFilePart::Spine {
            let made_for = img_w as f32 / img_h as f32 * slot.h;
            if (made_for - spine).abs() > 0.02 {
                issues.push(OwnFileIssue {
                    severity: OwnIssueSeverity::Warning,
                    message: format!(
                        "Your spine image was made for {made_for:.2} in; the book now needs {spine:.2} in."
                    ),
                });
            }
        }
    }
    if printer_barcode {
        issues.push(OwnFileIssue {
            severity: OwnIssueSeverity::Info,
            message:
                "If the printer adds the barcode, keep the barcode area of the back image clear."
                    .into(),
        });
    }
    issues
}

/// The Typst source for the full wrap.
///
/// The front and back use their own, larger design margins (not the printer's
/// minimum safe area), all of which scale from the 6 x 9 reference trim. Title
/// fitting, blurb layout and spine fitting are measured inside Typst so the
/// print check sees the same geometry that is drawn.
pub fn cover_typst_source(o: &CoverOptions) -> String {
    let (wrap_w, wrap_h) = o.wrap_size();
    let (trim_w, trim_h) = o.trim;
    let bleed = o.bleed;
    let back_x = bleed;
    let spine_x = bleed + trim_w;
    let (front_x, front_y) = o.front_origin();
    let scale = CoverScale::from_trim(o.trim);
    let (margin_x, margin_y) = design_margin(o.trim);

    let back_bg = o.back_bg;
    let back_fg = o.back_text;
    // Faint gradients behind front text when it sits on artwork. The gradient
    // matches the colour of the text it protects, at about 40% at its darkest.
    let (title_shade, title_shade_clear) = if luminance(o.title_color) > 0.5 {
        ("rgb(0, 0, 0, 40%)", "rgb(0, 0, 0, 0%)")
    } else {
        ("rgb(255, 255, 255, 40%)", "rgb(255, 255, 255, 0%)")
    };
    let (author_shade, author_shade_clear) = if luminance(o.author_color) > 0.5 {
        ("rgb(0, 0, 0, 40%)", "rgb(0, 0, 0, 0%)")
    } else {
        ("rgb(255, 255, 255, 40%)", "rgb(255, 255, 255, 0%)")
    };

    let mut out = String::new();
    let title = typst_str(&o.title);
    let author = typst_str(&o.author);

    out.push_str(&format!(
        "#set document(title: {}, author: {}, keywords: ({}))\n",
        title,
        author,
        if o.ai_generated {
            "\"AI-generated cover\", \"Nugget\""
        } else {
            "\"Nugget\""
        },
    ));
    out.push_str(&format!(
        "#set page(width: {}, height: {}, margin: 0pt, fill: {})\n\
         #set text(font: ({}), fill: {})\n",
        inches(wrap_w),
        inches(wrap_h),
        color(o.bg_color),
        typst_str(&o.body_font),
        color(o.text_color),
    ));

    // In "use my own files" mode the whole wrap is three uploaded images.
    // Nugget adds no text, colour or gradients; a missing slot shows the
    // background colour.
    if o.my_files {
        for slot in own_slots(o.trim, o.spine, o.bleed) {
            let image = match slot.part {
                OwnFilePart::Front => o.own_front.as_ref(),
                OwnFilePart::Spine => o.own_spine.as_ref(),
                OwnFilePart::Back => o.own_back.as_ref(),
            };
            let (x, width, height) = (slot.x, slot.w, slot.h);
            match image {
                Some(image) => out.push_str(&format!(
                    "#place(top + left, dx: {x:.4}in, dy: 0in, box(width: {width:.4}in, height: {height:.4}in, clip: true, image({name}, width: {width:.4}in, height: {height:.4}in, fit: \"cover\")))\n",
                    name = typst_str(&image.name),
                )),
                None => out.push_str(&format!(
                    "#place(top + left, dx: {x:.4}in, dy: 0in, rect(width: {width:.4}in, height: {height:.4}in, fill: {bg}))\n",
                    bg = color(o.bg_color),
                )),
            }
        }
        return out;
    }

    // Each editable text block is tagged with its measured size and its
    // laid-out position, so the print check uses the real Typst geometry
    // instead of estimating lines from a character count.
    out.push_str(
        "#let cmeta(name, width, body) = context {\n  let m = measure(width: width, body)\n  [#metadata((name: name, w: m.width.pt(), h: m.height.pt())) <cover-meta>]\n  body\n}\n",
    );

    // Panels.
    out.push_str(&format!(
        "#place(top + left, dx: {}in, dy: {}in, rect(width: {}in, height: {}in, fill: {}))\n",
        back_x,
        bleed,
        trim_w,
        trim_h,
        color(back_bg),
    ));
    out.push_str(&format!(
        "#place(top + left, dx: {}in, dy: {}in, rect(width: {}in, height: {}in, fill: {}))\n",
        spine_x,
        bleed,
        o.spine,
        trim_h,
        color(o.spine_bg),
    ));

    // Front artwork: from the spine fold to the outer bleed edge and from the
    // top bleed edge to the bottom bleed edge, cropped to fill.
    if let Some(art) = &o.artwork {
        let art_w = trim_w + bleed;
        let art_h = trim_h + bleed * 2.0;
        out.push_str(&format!(
            "#place(top + left, dx: {front_x:.4}in, dy: 0in, box(width: {art_w:.4}in, height: {art_h:.4}in, clip: true, image({name}, width: {art_w:.4}in, height: {art_h:.4}in, fit: \"cover\")))\n",
            name = typst_str(&art.name),
        ));
    }

    // ------------------------------------------------------------- front
    let content_w = (trim_w - 2.0 * margin_x).max(1.0);
    let show_shade = o.keep_text_readable && o.artwork.is_some();
    let art_w = trim_w + bleed;
    let title_w = (trim_w - 2.0 * scale.x * TITLE_MAX_INSET_IN).max(1.0);
    let sub_w = (title_w * 0.8).max(1.0);
    let sub_min_pt = subtitle_min_pt(o.trim);
    let chosen_pt = scale.points(o.title_size_pt);
    // The author follows the drawn title size, with a floor for small trims.
    let author_min = author_min_pt(o.trim);
    let author_pt = (chosen_pt * AUTHOR_RATIO).max(author_min);
    let author_baseline = scale.vertical(AUTHOR_BASELINE_IN);
    let sub_gap = scale.vertical(SUBTITLE_GAP_IN);
    let title_top_in = scale.vertical(TITLE_TOP_IN);
    let title_bottom_in = scale.vertical(TITLE_BOTTOM_IN);
    let author_glyph = author_pt / 72.0;
    let author_floor = if o.author_top {
        author_baseline + author_glyph * 1.3 + scale.vertical(TITLE_AUTHOR_TOP_GAP_IN)
    } else {
        margin_y
    };
    let (area_top, area_bottom) = if o.author.is_empty() {
        (margin_y, trim_h - margin_y)
    } else if o.author_top {
        (author_floor, trim_h - margin_y)
    } else {
        (
            margin_y,
            trim_h - author_baseline - scale.vertical(TITLE_AUTHOR_GAP_IN),
        )
    };
    let top_in = if o.author_top {
        title_top_in.max(author_floor)
    } else {
        title_top_in
    };

    let title_candidates = [1.0f32, 0.9, 0.8, 0.7, 0.6].map(|f| chosen_pt * f);
    let smallest = *title_candidates.last().unwrap();
    let single_leading = (o.title_style.line_height() - 1.0).max(0.02);
    let wrapped_leading = (o.title_style.wrapped_line_height() - 1.0).max(single_leading);
    let mut title_chain = String::new();
    for (index, size) in title_candidates.iter().enumerate() {
        let cond = format!(
            "calc.round((measure(width: {title_w:.4}in, title-body({size:.2}pt, {single_leading:.3}em)).height - title-bbox({size:.2}pt)) / (title-bbox({size:.2}pt) + {single_leading:.3} * {size:.2}pt)) + 1 <= 3"
        );
        if index == 0 {
            title_chain.push_str(&format!("if {cond} {{ {size:.2}pt }}"));
        } else {
            title_chain.push_str(&format!("\n    else if {cond} {{ {size:.2}pt }}"));
        }
    }
    title_chain.push_str("\n    else { 0pt }");

    // Use the narrowest title width (down to 70%) that keeps the same number
    // of lines, so multi-line titles look balanced rather than ragged.
    let mut title_balance = String::new();
    for (index, factor) in [
        0.70f32, 0.72, 0.74, 0.76, 0.78, 0.80, 0.82, 0.84, 0.86, 0.88, 0.90, 0.92, 0.94, 0.96,
        0.98, 1.00,
    ]
    .iter()
    .enumerate()
    {
        let width = title_w * factor;
        let cond = format!(
            "calc.round((measure(width: {width:.4}in, title-body(draw-size, {single_leading:.3}em)).height - title-bbox(draw-size)) / (title-bbox(draw-size) + {single_leading:.3} * draw-size)) + 1 == full-lines"
        );
        if index == 0 {
            title_balance.push_str(&format!("if {cond} {{ {width:.4}in }}"));
        } else {
            title_balance.push_str(&format!("\n    else if {cond} {{ {width:.4}in }}"));
        }
    }
    title_balance.push_str(&format!("\n    else {{ {title_w:.4}in }}"));

    let title_top_expr = if o.title_center {
        format!("({area_top:.4} + calc.max(0.0, ({area_bottom:.4} - {area_top:.4} - th-in) / 2.0))")
    } else if o.title_top {
        format!("{top_in:.4}")
    } else {
        format!("calc.max({margin_y:.4}, {trim_h:.4} - {title_bottom_in:.4} - th-in)")
    };

    let title_text = no_orphan_typst(&o.title);
    let title_display = if o.title_style.uppercase() {
        format!("upper({title_text})")
    } else {
        title_text
    };
    // Short labels become letter-spaced small capitals, all at the same
    // small-cap height. Longer subtitles stay upright in sentence case.
    let subtitle_text = no_orphan_typst(&o.subtitle);
    let subtitle_smallcaps = !o.subtitle.is_empty() && o.subtitle.split_whitespace().count() <= 3;
    let subtitle_display = if subtitle_smallcaps {
        format!("smallcaps(all: true, {subtitle_text})")
    } else {
        subtitle_text
    };
    let subtitle_tracking = if subtitle_smallcaps { 0.12 } else { 0.0 };
    let subtitle_color = color_alpha(o.title_color, 85);

    let title_group_body = if o.subtitle.is_empty() {
        "  align(center, title-content)\n".to_string()
    } else {
        format!(
            "  align(center, title-content)\n  v({sub_gap:.4}in)\n  align(center, sub-content)\n"
        )
    };
    // Soft gradients behind the front text when it sits on artwork.
    let top_gradient = if show_shade && o.title_top && !o.title_center {
        let fade = bleed + 0.15 * trim_h;
        format!(
            "  place(top + left, dx: 0in, dy: -{bleed:.4}in, rect(width: {art_w:.4}in, height: title-top + group-h + {fade:.4}in, fill: gradient.linear({title_shade}, {title_shade_clear}, angle: 90deg)))\n"
        )
    } else {
        String::new()
    };
    let bottom_gradient = if show_shade && !o.author_top && !o.author.is_empty() {
        let top = trim_h - author_baseline - 0.6;
        let height = bleed + author_baseline + 0.6;
        format!(
            "  place(top + left, dx: 0in, dy: {top:.4}in, rect(width: {art_w:.4}in, height: {height:.4}in, fill: gradient.linear({author_shade_clear}, {author_shade}, angle: 90deg)))\n"
        )
    } else {
        String::new()
    };
    let radial_gradient = if show_shade && o.title_center {
        let pad = scale.y;
        let side = 0.6 * scale.x;
        let grad_w = title_w + 2.0 * side;
        let dx = (trim_w - grad_w) / 2.0;
        format!(
            "  place(top + left, dx: {dx:.4}in, dy: title-top - {pad:.4}in, rect(width: {grad_w:.4}in, height: group-h + {height:.4}in, radius: 50%, fill: gradient.radial({title_shade}, {title_shade_clear})))\n",
            height = 2.0 * pad,
        )
    } else {
        String::new()
    };

    let subtitle_block = if o.subtitle.is_empty() {
        String::new()
    } else {
        let mut sub_chain = String::new();
        for (index, factor) in [1.0f32, 0.9, 0.8, 0.7].iter().enumerate() {
            let factor = *factor;
            let cond = format!(
                "calc.round((measure(width: {sub_w:.4}in, sub-body(sub-size * {factor:.2})).height - sub-bbox(sub-size * {factor:.2})) / (sub-bbox(sub-size * {factor:.2}) + {sub_leading:.2} * (sub-size * {factor:.2}))) + 1 <= 2",
                sub_leading = SUBTITLE_LEADING_EM,
            );
            if index == 0 {
                sub_chain.push_str(&format!("if {cond} {{ sub-size }}"));
            } else {
                sub_chain.push_str(&format!(
                    "\n    else if {cond} {{ sub-size * {factor:.2} }}"
                ));
            }
        }
        sub_chain.push_str("\n    else { 0pt }");
        // Balance a two-line subtitle by narrowing it while keeping both lines.
        let mut sub_balance = String::new();
        for (index, factor) in [
            0.70f32, 0.72, 0.74, 0.76, 0.78, 0.80, 0.82, 0.84, 0.86, 0.88, 0.90, 0.92, 0.94, 0.96,
            0.98, 1.00,
        ]
        .iter()
        .enumerate()
        {
            let width = sub_w * factor;
            let cond = format!(
                "calc.round((measure(width: {width:.4}in, sub-body(sub-draw)).height - sub-bbox(sub-draw)) / (sub-bbox(sub-draw) + {sub_leading:.2} * sub-draw)) + 1 == sub-full-lines",
                sub_leading = SUBTITLE_LEADING_EM,
            );
            if index == 0 {
                sub_balance.push_str(&format!("if {cond} {{ {width:.4}in }}"));
            } else {
                sub_balance.push_str(&format!("\n    else if {cond} {{ {width:.4}in }}"));
            }
        }
        sub_balance.push_str(&format!("\n    else {{ {sub_w:.4}in }}"));
        format!(
            "  let sub-base-size = draw-size * {ratio}\n  let sub-size = if sub-base-size < {min:.2}pt {{ {min:.2}pt }} else {{ sub-base-size }}\n  let sub-raw = {sub_chain}\n  let sub-base = if sub-raw > 0pt {{ sub-raw }} else {{ 0.6 * sub-size }}\n  let sub-draw = if sub-base < {min:.2}pt {{ {min:.2}pt }} else {{ sub-base }}\n  let sub-full-lines = calc.round((measure(width: {sub_w:.4}in, sub-body(sub-draw)).height - sub-bbox(sub-draw)) / (sub-bbox(sub-draw) + {sub_leading:.2} * sub-draw)) + 1\n  let sub-draw-w = if sub-full-lines > 1 {{ {sub_balance} }} else {{ {sub_w:.4}in }}\n  let sub-content = cmeta(\"front.subtitle\", sub-draw-w, align(center, block(sub-body(sub-draw), width: sub-draw-w)))\n  let sub-h = measure(width: sub-draw-w, sub-body(sub-draw)).height\n  let group-h = th + {sub_gap:.4}in + sub-h\n",
            ratio = SUBTITLE_RATIO,
            min = sub_min_pt,
            sub_leading = SUBTITLE_LEADING_EM,
        )
    };
    let group_h_let = if o.subtitle.is_empty() {
        "  let group-h = th\n".to_string()
    } else {
        String::new()
    };

    let author_block = if o.author.is_empty() {
        String::new()
    } else {
        let (anchor, dy) = if o.author_top {
            ("top + center", format!("{author_baseline:.4}in"))
        } else {
            ("bottom + center", format!("-{author_baseline:.4}in"))
        };
        // Try the natural size at decreasing tracking first; only then step the
        // size down, never below the trim's minimum.
        let author_trackings = [AUTHOR_TRACKING_EM, 0.10, 0.06, 0.02];
        let mut chain = String::new();
        let mut first = true;
        for factor in [1.0f32, 0.95, 0.9, 0.85, 0.8, 0.75, 0.7, 0.65, 0.6] {
            let size_expr = format!("calc.max({author_min:.2}pt, author-base * {factor:.2})");
            for track in author_trackings {
                let cond = format!(
                    "measure(author-body({size_expr}, {track:.2})).width <= {content_w:.4}in"
                );
                if first {
                    chain.push_str(&format!("if {cond} {{ ({size_expr}, {track:.2}) }}"));
                    first = false;
                } else {
                    chain.push_str(&format!(
                        "\n    else if {cond} {{ ({size_expr}, {track:.2}) }}"
                    ));
                }
            }
        }
        chain.push_str(&format!("\n    else {{ ({author_min:.2}pt, 0.02) }}"));
        format!(
            "  let author-body(s, t) = {{\n    set par(leading: 0.05em, justify: false, linebreaks: \"simple\")\n    text(font: {title_font}, size: s, weight: \"medium\", tracking: t * 1em, fill: {author_color}, upper({author}))\n  }}\n  let author-base = calc.max({author_min:.2}pt, {author_ratio} * draw-size)\n  let author-pick = {chain}\n  let author-size = author-pick.at(0)\n  let author-track = author-pick.at(1)\n  place({anchor}, dy: {dy}, align(center, cmeta(\"front.author\", {content_w:.4}in, box(author-body(author-size, author-track)))))\n",
            title_font = typst_str(&o.title_font),
            author_color = color(o.author_color),
            author_ratio = AUTHOR_RATIO,
        )
    };

    // Typst derives the font's optical-size (opsz) axis from `size` when the
    // family has one, so display cuts get the intended optical weight.
    out.push_str(&format!(
        "#place(top + left, dx: {front_x:.4}in, dy: {front_y:.4}in)[\n  #block(width: {trim_w:.4}in, height: {trim_h:.4}in)[\n#context {{\n  let title-body(s, lh) = {{\n    set par(leading: lh, justify: false, linebreaks: \"optimized\")\n    text(font: {title_font}, size: s, weight: \"{title_weight}\", tracking: {title_tracking:.3}em, fill: {title_color}, {title_display})\n  }}\n  let title-bbox(s) = measure(title-body(s, {single_leading:.3}em)).height\n  let sub-body(s) = {{\n    set par(leading: {sub_leading:.2}em, justify: false, linebreaks: \"optimized\")\n    text(font: {title_font}, size: s, tracking: {sub_tracking:.2}em, fill: {sub_color}, {sub_display})\n  }}\n  let sub-bbox(s) = measure(sub-body(s)).height\n  let raw-title-size = {title_chain}\n  let title-fits = raw-title-size > 0pt\n  let draw-size = if title-fits {{ raw-title-size }} else {{ {smallest:.2}pt }}\n  let full-lines = calc.round((measure(width: {title_w:.4}in, title-body(draw-size, {single_leading:.3}em)).height - title-bbox(draw-size)) / (title-bbox(draw-size) + {single_leading:.3} * draw-size)) + 1\n  let title-draw-w = if full-lines > 1 {{ {title_balance} }} else {{ {title_w:.4}in }}\n  let title-leading = if full-lines > 1 {{ {wrapped_leading:.3}em }} else {{ {single_leading:.3}em }}\n  let th = measure(width: title-draw-w, title-body(draw-size, title-leading)).height\n  let th-in = th / 1in\n  let title-top = {title_top_expr} * 1in\n  [#metadata((name: \"front.title.fit\", w: {chosen_pt:.4}, h: if title-fits {{ draw-size.pt() }} else {{ 0.0 }})) <cover-meta>]\n  let title-content = cmeta(\"front.title\", title-draw-w, align(center, block(title-body(draw-size, title-leading), width: title-draw-w)))\n{subtitle_block}{group_h_let}{top_gradient}{bottom_gradient}{radial_gradient}  let title-stack = block(width: {title_w:.4}in, {{\n{title_group_body}  }})\n  place(top + center, dy: title-top, align(center, title-stack))\n{author_block}}}\n  ]\n]\n",
        title_font = typst_str(&o.title_font),
        title_color = color(o.title_color),
        title_weight = o.title_style.weight(),
        title_tracking = o.title_style.tracking_em(),
        title_display = title_display,
        single_leading = single_leading,
        wrapped_leading = wrapped_leading,
        title_balance = title_balance,
        sub_tracking = subtitle_tracking,
        sub_color = subtitle_color,
        sub_display = subtitle_display,
        sub_leading = SUBTITLE_LEADING_EM,
    ));

    // -------------------------------------------------------------- back
    let back_w = (trim_w - 2.0 * margin_x).max(1.0);
    let headline_pt = scale.points(BACK_HEADLINE_PT);
    let blurb_pt = scale.points(BACK_BLURB_PT);
    let bio_pt = scale.points(BACK_BIO_PT);
    let publisher_pt = scale.points(BACK_PUBLISHER_PT);
    let headline_top = scale.vertical(BACK_HEADLINE_TOP_IN);
    let blurb_gap = scale.vertical(BACK_BLURB_GAP_IN);
    let photo_gap = scale.vertical(BACK_PHOTO_GAP_IN);
    let headline_font = if o.match_front {
        &o.title_font
    } else {
        &o.body_font
    };

    let headline_content = if !o.headline.is_empty() {
        format!(
            "#cmeta(\"back.headline\", {back_w:.4}in, {{\n  set par(leading: {lh}em, justify: false)\n  text(font: {font}, size: {headline_pt:.2}pt, weight: \"semibold\", {text})\n}})\n",
            lh = BACK_HEADLINE_LINE_HEIGHT - 0.65,
            font = typst_str(headline_font),
            text = typst_str(&o.headline),
        )
    } else if o.preview {
        format!(
            "#text(fill: {fg}, font: {font}, size: {headline_pt:.2}pt, weight: \"semibold\")[Your headline appears here]\n",
            fg = color_alpha(back_fg, 40),
            font = typst_str(headline_font),
        )
    } else {
        String::new()
    };

    let blurb_content = if !o.blurb.is_empty() {
        format!(
            "#cmeta(\"back.blurb\", {back_w:.4}in, {{\n  set par(leading: {lh}em, justify: false)\n  text(size: {blurb_pt:.2}pt, {text})\n}})\n",
            lh = BACK_BLURB_LINE_HEIGHT - 0.65,
            text = typst_str(&o.blurb),
        )
    } else if o.preview {
        format!(
            "#text(fill: {fg}, size: {blurb_pt:.2}pt)[Your blurb appears here]\n",
            fg = color_alpha(back_fg, 40),
        )
    } else {
        String::new()
    };

    let bio_w = if o.author_photo.is_some() {
        (back_w - scale.horizontal(BACK_PHOTO_SIZE_IN + BACK_PHOTO_GUTTER_IN)).max(1.0)
    } else {
        back_w
    };
    let bio_content = if !o.author_bio.is_empty() {
        format!(
            "#cmeta(\"back.bio\", {bio_w:.4}in, {{\n  set par(leading: 0.65em, justify: false)\n  text(size: {bio_pt:.2}pt, {text})\n}})\n",
            text = typst_str(&o.author_bio),
        )
    } else if o.preview {
        format!(
            "#text(fill: {fg}, size: {bio_pt:.2}pt)[Your bio appears here]\n",
            fg = color_alpha(back_fg, 40),
        )
    } else {
        String::new()
    };

    let bio_block = if let Some(photo) = &o.author_photo {
        let photo_in = scale.horizontal(BACK_PHOTO_SIZE_IN);
        let gutter_in = scale.horizontal(BACK_PHOTO_GUTTER_IN);
        format!(
            "#grid(columns: ({photo_in:.4}in, 1fr), column-gutter: {gutter_in:.4}in,\n  box(width: {photo_in:.4}in, height: {photo_in:.4}in, radius: 50%, clip: true, image({}, width: {photo_in:.4}in, height: {photo_in:.4}in, fit: \"cover\")),\n  [\n    #set text(fill: {})\n    {}\n  ]\n)\n",
            typst_str(&photo.name),
            color(back_fg),
            bio_content,
        )
    } else {
        bio_content
    };

    let mut flow = String::new();
    flow.push_str(&headline_content);
    if !headline_content.is_empty() && !blurb_content.is_empty() {
        flow.push_str(&format!("#v({blurb_gap:.4}in)\n"));
    }
    flow.push_str(&blurb_content);
    if !bio_block.is_empty() {
        if !headline_content.is_empty() || !blurb_content.is_empty() {
            flow.push_str(&format!("#v({photo_gap:.4}in)\n"));
        }
        flow.push_str(&bio_block);
    }

    out.push_str(&format!(
        "#place(top + left, dx: {back_x:.4}in, dy: {bleed:.4}in)[\n  #block(width: {trim_w:.4}in, height: {trim_h:.4}in)[\n    #pad(left: {margin_x:.4}in, right: {margin_x:.4}in, top: {headline_top:.4}in)[\n      #set text(fill: {back_fg})\n{flow}\n    ]\n  ]\n]\n",
        back_fg = color(back_fg),
        flow = flow,
    ));

    if !o.publisher.is_empty() {
        let publisher_w = if o.barcode == BarcodeMode::None {
            back_w
        } else {
            (trim_w - BARCODE_INSET_INCHES - BARCODE_WIDTH_INCHES - 0.15 - margin_x).max(1.0)
        };
        out.push_str(&format!(
            "#place(bottom + left, dx: {dx:.4}in, dy: -{baseline:.4}in)[\n  #block(width: {publisher_w:.4}in)[\n    #set text(fill: {fg})\n    #cmeta(\"back.publisher\", {publisher_w:.4}in, [ #text(size: {publisher_pt:.2}pt, tracking: 0.12em, upper({publisher})) ])\n  ]\n]\n",
            dx = back_x + margin_x,
            baseline = author_baseline + bleed,
            fg = color(back_fg),
            publisher = typst_str(&o.publisher),
        ));
    }

    // Barcode image, placed in the reserved corner. Printer-supplied barcodes
    // leave the area empty; the studio overlay shows the dashed guide.
    if o.barcode == BarcodeMode::Image
        && let Some(image) = &o.barcode_image
    {
        let (bx, by, bw, bh) = o.barcode_rect();
        out.push_str(&format!(
            "#place(top + left, dx: {bx:.4}in, dy: {by:.4}in, box(width: {bw:.4}in, height: {bh:.4}in, image({}, width: {bw:.4}in, height: {bh:.4}in, fit: \"contain\")))\n",
            typst_str(&image.name),
        ));
    }

    // -------------------------------------------------------------- spine
    if o.spine_has_text() {
        let angle = if o.spine_top_to_bottom {
            "90deg"
        } else {
            "-90deg"
        };
        let usable_in = (o.spine - 2.0 * SPINE_TEXT_EDGE_IN).max(0.0);
        let usable_pt = usable_in * 72.0;
        let cap = scale
            .points(o.title_size_pt)
            .min(usable_pt * SPINE_MAX_FONT_SCALE)
            .max(0.5);
        let min_size = cap.min(6.0);
        let mut sizes = Vec::new();
        let mut candidate = cap;
        while candidate >= min_size - 0.001 && sizes.len() < 80 {
            sizes.push(candidate);
            candidate -= 0.5;
        }
        if sizes.is_empty() {
            sizes.push(cap);
        }

        let title_start = scale.vertical(SPINE_TEXT_TOP_IN);
        let title_end = scale.vertical(SPINE_TEXT_BOTTOM_IN);
        let spine_avail = trim_h - title_start - title_end;
        let spine_gap = scale.vertical(SPINE_AUTHOR_GAP_IN);

        let mut spine_chain = String::new();
        for (index, size) in sizes.iter().enumerate() {
            let cond = format!("measure(spine-title-body({size:.2}pt)).width <= spine-avail");
            if index == 0 {
                spine_chain.push_str(&format!("if {cond} {{ {size:.2}pt }}"));
            } else {
                spine_chain.push_str(&format!("\n    else if {cond} {{ {size:.2}pt }}"));
            }
        }
        spine_chain.push_str("\n    else { 0pt }");

        let publisher_pt = (usable_pt * SPINE_PUBLISHER_SCALE).clamp(3.0, 7.0);
        let publisher_bottom = scale.vertical(SPINE_PUBLISHER_BOTTOM_IN);
        let publisher_max = scale.vertical(SPINE_PUBLISHER_MAX_IN);
        let publisher_block = if o.publisher.is_empty() {
            String::new()
        } else {
            format!(
                "  let pub-pt = {publisher_pt:.2}pt\n  let pub-body(s) = {{\n    set par(leading: 0.05em)\n    text(size: s, fill: {spine_text}, upper({publisher}))\n  }}\n  let pub-len = measure(pub-body(pub-pt)).width / 1in\n  if pub-len < {publisher_max:.4} {{\n    place(bottom + center, dy: -{publisher_bottom:.4}in, rotate({angle}, origin: center, reflow: true, cmeta(\"spine.publisher\", spine-avail, pub-body(pub-pt))))\n  }}\n",
                publisher = typst_str(&o.publisher),
                spine_text = color(o.spine_text),
            )
        };

        out.push_str(&format!(
            "#place(top + left, dx: {spine_x:.4}in, dy: {bleed:.4}in)[\n  #block(width: {spine:.4}in, height: {trim_h:.4}in)[\n#context {{\n  let spine-title-body(s) = {{\n    set par(leading: 0.05em)\n    text(font: {title_font}, size: s, weight: \"semibold\", fill: {spine_text}, {title})\n  }}\n  let spine-author-body(s) = {{\n    set par(leading: 0.05em)\n    text(size: s, fill: {spine_text}, upper({author}))\n  }}\n  let spine-avail = {spine_avail:.4}in\n  let title-pt = {spine_chain}\n  let title-len = measure(spine-title-body(title-pt)).width\n  let title-len-in = title-len / 1in\n  let author-pt = if title-pt > 0pt {{ 0.8 * title-pt }} else {{ 0pt }}\n  let author-len = measure(spine-author-body(author-pt)).width\n  let author-fits = title-pt > 0pt and (title-len + author-len + {spine_gap:.4}in <= spine-avail)\n  [#metadata((name: \"spine.fit\", w: title-pt.pt(), h: if author-fits {{ author-pt.pt() }} else {{ 0.0 }})) <cover-meta>]\n  if title-pt > 0pt {{\n    place(top + center, dy: {title_start:.4}in, rotate({angle}, origin: center, reflow: true, cmeta(\"spine.title\", spine-avail, spine-title-body(title-pt))))\n  }}\n  if author-fits {{\n    place(bottom + center, dy: -{title_end:.4}in, rotate({angle}, origin: center, reflow: true, cmeta(\"spine.author\", spine-avail, spine-author-body(author-pt))))\n  }}\n{publisher_block}}}\n]\n]\n",
            spine_x = spine_x,
            bleed = bleed,
            spine = o.spine,
            trim_h = trim_h,
            title_font = typst_str(&o.title_font),
            title = title,
            author = author,
            spine_text = color(o.spine_text),
            spine_avail = spine_avail,
            spine_chain = spine_chain,
            title_start = title_start,
            spine_gap = spine_gap,
            title_end = title_end,
            angle = angle,
            publisher_block = publisher_block,
        ));
    }

    out
}
/// Typesets the wrap and returns PDF bytes.
pub fn to_cover_pdf(o: &CoverOptions) -> Result<Vec<u8>, ExportError> {
    let world = CoverWorld::new(
        cover_typst_source(o),
        o.artwork.clone(),
        o.barcode_image.clone(),
        o.author_photo.clone(),
        own_images(o),
    );
    let document: PagedDocument = typst::compile(&world)
        .output
        .map_err(|errs| ExportError::Typeset(join_errors(&errs)))?;
    typst_pdf::pdf(&document, &typst_pdf::PdfOptions::default())
        .map_err(|errs| ExportError::Typeset(join_errors(&errs)))
}

/// Typesets the wrap once and returns the first page as SVG plus the
/// measured positions of every tagged text block.
pub fn render_cover(o: &CoverOptions) -> Result<(String, CoverMeasurements), ExportError> {
    let world = CoverWorld::new(
        cover_typst_source(o),
        o.artwork.clone(),
        o.barcode_image.clone(),
        o.author_photo.clone(),
        own_images(o),
    );
    let document: PagedDocument = typst::compile(&world)
        .output
        .map_err(|errs| ExportError::Typeset(join_errors(&errs)))?;
    let measurements = collect_measurements(&document);
    let page = document
        .pages()
        .first()
        .ok_or_else(|| ExportError::Typeset("the cover has no pages".into()))?;
    let svg = typst_svg::svg(
        page,
        &typst_svg::SvgOptions {
            render_bleed: false,
            pretty: false,
        },
    );
    Ok((svg, measurements))
}

/// Typesets the wrap and returns the first page as SVG (used for previews).
pub fn to_cover_svg(o: &CoverOptions) -> Result<String, ExportError> {
    render_cover(o).map(|(svg, _)| svg)
}

/// Reads the `cover-meta` markers out of the laid-out document.
fn collect_measurements(document: &PagedDocument) -> CoverMeasurements {
    let mut elements = Vec::new();
    let mut title_fit = None;
    let mut spine_fit = None;
    let Some(label) = Label::new(PicoStr::intern("cover-meta")) else {
        return CoverMeasurements::default();
    };
    let selector = Selector::Label(label);
    let introspector = document.introspector();
    for content in introspector.query(&selector) {
        let Some(meta) = content.to_packed::<MetadataElem>() else {
            continue;
        };
        let Value::Dict(dict) = &meta.value else {
            continue;
        };
        let name = match dict.get("name") {
            Ok(Value::Str(name)) => name.to_string(),
            _ => continue,
        };
        let w = match dict.get("w") {
            Ok(Value::Float(w)) => *w,
            Ok(Value::Int(w)) => *w as f64,
            _ => continue,
        };
        let h = match dict.get("h") {
            Ok(Value::Float(h)) => *h,
            Ok(Value::Int(h)) => *h as f64,
            _ => continue,
        };
        match name.as_str() {
            "front.title.fit" => {
                title_fit = Some(TitleFit {
                    chosen_pt: w as f32,
                    used_pt: h as f32,
                });
                continue;
            }
            "spine.fit" => {
                spine_fit = Some(SpineFit {
                    title_pt: w as f32,
                    author_pt: h as f32,
                });
                continue;
            }
            _ => {}
        }
        let Some(location) = content.location() else {
            continue;
        };
        let Some(position) = introspector.position(location) else {
            continue;
        };
        elements.push(CoverTextElement {
            name,
            bounds: CoverBox {
                x: (position.point.x.to_pt() / 72.0) as f32,
                y: (position.point.y.to_pt() / 72.0) as f32,
                w: (w / 72.0) as f32,
                h: (h / 72.0) as f32,
            },
        });
    }
    CoverMeasurements {
        elements,
        title_fit,
        spine_fit,
    }
}

/// Splits a dotted marker name into its display name and cover area.
fn parse_name(name: &str) -> Option<(String, CoverTextArea)> {
    let (area, element) = name.split_once('.')?;
    let area = match area {
        "front" => CoverTextArea::Front,
        "back" => CoverTextArea::Back,
        "spine" => CoverTextArea::Spine,
        _ => return None,
    };
    let display = match element {
        "title" => "Title",
        "subtitle" => "Subtitle",
        "author" => "Author",
        "headline" => "Headline",
        "blurb" => "Blurb",
        "bio" => "Bio",
        "publisher" => "Publisher",
        _ => return None,
    };
    Some((display.to_string(), area))
}

/// The geometry the text checks need. Cheap to build on every frame; unlike
/// [`CoverOptions`] it carries no image bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoverTextGeometry {
    pub trim: (f32, f32),
    pub spine: f32,
    pub bleed: f32,
    /// The printer's minimum safe margin, kept for reference.
    pub safe: f32,
    /// The larger design margin the layout actually uses, per axis.
    pub margin: (f32, f32),
    pub spine_text_margin: f32,
    /// The reserved barcode box, when one is requested.
    pub barcode: Option<CoverBox>,
}

impl CoverTextGeometry {
    pub fn from_options(o: &CoverOptions) -> Self {
        let barcode = (o.barcode != BarcodeMode::None).then(|| {
            let (x, y, w, h) = o.barcode_rect();
            CoverBox { x, y, w, h }
        });
        Self {
            trim: o.trim,
            spine: o.spine,
            bleed: o.bleed,
            safe: o.safe,
            margin: design_margin(o.trim),
            spine_text_margin: o.spine_text_margin,
            barcode,
        }
    }
}

/// The safe rectangle for a part of the wrap, in wrap inches. Front and back
/// use the design margin (larger than the printer's minimum) so the check is
/// as strict as the layout.
pub fn safe_rect(g: &CoverTextGeometry, area: CoverTextArea) -> CoverBox {
    let (x, w) = match area {
        CoverTextArea::Front => (
            g.bleed + g.trim.0 + g.spine + g.margin.0,
            (g.trim.0 - 2.0 * g.margin.0).max(0.0),
        ),
        CoverTextArea::Back => (g.bleed + g.margin.0, (g.trim.0 - 2.0 * g.margin.0).max(0.0)),
        CoverTextArea::Spine => (
            g.bleed + g.trim.0 + g.spine_text_margin,
            (g.spine - 2.0 * g.spine_text_margin).max(0.0),
        ),
    };
    let (y, h) = (g.bleed + g.margin.1, (g.trim.1 - 2.0 * g.margin.1).max(0.0));
    CoverBox { x, y, w, h }
}

/// True when the blurb reaches into the reserved barcode area (or past the
/// bottom design margin when no barcode is reserved).
pub fn blurb_overflows(g: &CoverTextGeometry, m: &CoverMeasurements) -> bool {
    let Some(blurb) = m.get("back.blurb") else {
        return false;
    };
    let limit = match &g.barcode {
        Some(barcode) => barcode.y,
        None => g.bleed + g.trim.1 - g.margin.1,
    };
    blurb.bottom() > limit + 0.005
}

/// Which measured text blocks fall outside the safe area or into the barcode
/// box. Spine blocks are checked separately because they are rotated.
pub fn cover_text_issues(g: &CoverTextGeometry, m: &CoverMeasurements) -> Vec<CoverTextIssue> {
    let mut issues = Vec::new();
    for element in &m.elements {
        let Some((display, area)) = parse_name(&element.name) else {
            continue;
        };
        if area == CoverTextArea::Spine {
            continue;
        }
        let safe = safe_rect(g, area);
        if safe.w > 0.0 && safe.h > 0.0 {
            let amount = element.bounds.overshoot(&safe);
            if amount > 0.005 {
                issues.push(CoverTextIssue {
                    element: display.clone(),
                    area,
                    kind: CoverIssueKind::OutsideSafeArea,
                    amount,
                });
            }
        }
        if area == CoverTextArea::Back
            && let Some(barcode) = &g.barcode
            && element.bounds.intersects(barcode)
        {
            let amount = element.bounds.overshoot(barcode);
            issues.push(CoverTextIssue {
                element: display,
                area,
                kind: CoverIssueKind::OverlapsBarcode,
                amount,
            });
        }
    }
    issues
}

/// Renders the front trim to a JPEG at the given pixel height (ebook cover).
pub fn cover_front_jpeg(o: &CoverOptions, height_px: u32) -> Result<Vec<u8>, ExportError> {
    let svg = to_cover_svg(o)?;
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default())
        .map_err(|err| ExportError::Typeset(format!("SVG: {err}")))?;
    let size = tree.size();
    let px_per_pt = height_px as f32 / size.height();
    let wrap_w_px = (size.width() * px_per_pt).ceil() as u32;
    let wrap_h_px = height_px;

    let mut pixmap = resvg::tiny_skia::Pixmap::new(wrap_w_px, wrap_h_px)
        .ok_or_else(|| ExportError::Typeset("couldn't allocate the cover bitmap".into()))?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(px_per_pt, px_per_pt),
        &mut pixmap.as_mut(),
    );

    let ppi = height_px as f32 / o.trim.1;
    let trim_w_px = (o.trim.0 * ppi).round() as u32;
    let trim_h_px = (o.trim.1 * ppi).round() as u32;
    let x0 = (((o.bleed + o.trim.0 + o.spine) * ppi).round() as u32)
        .min(wrap_w_px.saturating_sub(trim_w_px));
    let y0 = ((o.bleed * ppi).round() as u32).min(wrap_h_px.saturating_sub(trim_h_px));
    let data = pixmap.data();
    let mut rgba = Vec::with_capacity((trim_w_px * trim_h_px * 4) as usize);
    for y in y0..y0 + trim_h_px {
        for x in x0..x0 + trim_w_px {
            let i = ((y * wrap_w_px + x) * 4) as usize;
            rgba.extend_from_slice(&data[i..i + 4]);
        }
    }

    let image = image::RgbaImage::from_raw(trim_w_px, trim_h_px, rgba)
        .ok_or_else(|| ExportError::Typeset("couldn't crop the front cover".into()))?;
    let mut out = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .to_rgb8()
        .write_to(&mut out, image::ImageFormat::Jpeg)
        .map_err(|err| ExportError::Typeset(format!("JPEG: {err}")))?;
    let jpeg = out.into_inner();
    if o.ai_generated {
        Ok(embed_jpeg_xmp(jpeg, &ai_cover_xmp()))
    } else {
        Ok(jpeg)
    }
}

/// A small XMP packet recording that the cover was AI-generated.
fn ai_cover_xmp() -> String {
    let mut writer = xmp_writer::XmpWriter::new();
    writer.creator_tool("Nugget");
    writer.description([(None, "AI-generated cover art")]);
    writer.pdf_keywords("AI-generated cover");
    writer.finish(None)
}

/// Inserts an XMP APP1 segment immediately after the JPEG SOI marker.
fn embed_jpeg_xmp(jpeg: Vec<u8>, xmp: &str) -> Vec<u8> {
    const XMP_URI: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
    if jpeg.len() < 2 || jpeg[0] != 0xFF || jpeg[1] != 0xD8 {
        return jpeg;
    }
    let payload = XMP_URI.len() + xmp.len();
    let segment_len = payload + 2;
    if segment_len > u16::MAX as usize {
        return jpeg;
    }
    let mut out = Vec::with_capacity(jpeg.len() + payload + 4);
    out.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xE1]);
    out.extend_from_slice(&(segment_len as u16).to_be_bytes());
    out.extend_from_slice(XMP_URI);
    out.extend_from_slice(xmp.as_bytes());
    out.extend_from_slice(&jpeg[2..]);
    out
}

fn join_errors(errs: &[typst::diag::SourceDiagnostic]) -> String {
    errs.iter()
        .map(|e| e.message.to_string())
        .collect::<Vec<_>>()
        .join("; ")
}

// --------------------------------------------------------------- the world

/// The three uploaded parts, in the order they are registered in the world.
fn own_images(o: &CoverOptions) -> Vec<CoverImage> {
    [&o.own_front, &o.own_spine, &o.own_back]
        .into_iter()
        .flatten()
        .cloned()
        .collect()
}

struct CoverWorld {
    library: LazyHash<Library>,
    source: Source,
    images: Vec<CoverImage>,
}

impl CoverWorld {
    fn new(
        text: String,
        artwork: Option<CoverImage>,
        barcode: Option<CoverImage>,
        photo: Option<CoverImage>,
        own: Vec<CoverImage>,
    ) -> Self {
        let path = VirtualPath::new("cover.typ").expect("cover.typ is a valid path");
        let id = RootedPath::new(VirtualRoot::Project, path).intern();
        let mut images = Vec::new();
        if let Some(art) = artwork {
            images.push(art);
        }
        if let Some(barcode) = barcode {
            images.push(barcode);
        }
        if let Some(photo) = photo {
            images.push(photo);
        }
        images.extend(own);
        Self {
            library: LazyHash::new(Library::default()),
            source: Source::new(id, text),
            images,
        }
    }
}

impl World for CoverWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        fonts().book()
    }

    fn main(&self) -> FileId {
        self.source.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.source.id() {
            Ok(self.source.clone())
        } else {
            Err(FileError::AccessDenied)
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        let name = id.vpath().get_without_slash();
        if let Some(image) = self.images.iter().find(|image| image.name == name) {
            return Ok(Bytes::new(image.bytes.clone()));
        }
        Err(FileError::AccessDenied)
    }

    fn font(&self, index: usize) -> Option<Font> {
        fonts().font(index)
    }

    fn today(
        &self,
        _offset: Option<typst::foundations::Duration>,
    ) -> Option<typst::foundations::Datetime> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> CoverOptions {
        CoverOptions {
            trim: (6.0, 9.0),
            spine: 0.6,
            bleed: 0.125,
            safe: 0.25,
            pages: 232,
            min_spine_pages: 79,
            spine_text_margin: 0.0625,
            title: "Why We Wonder".into(),
            subtitle: "The Science, Practice and Meaning of Curiosity".into(),
            author: "A. Writer".into(),
            title_font: "Literata".into(),
            body_font: "Literata".into(),
            title_style: TitleStyle::Classic,
            title_size_pt: 32.0,
            title_top: true,
            title_center: false,
            author_top: false,
            keep_text_readable: true,
            title_color: 0xF7F2E7,
            author_color: 0xF7F2E7,
            text_color: 0xF7F2E7,
            bg_color: 0x1E2A4A,
            back_bg: 0x1E2A4A,
            back_text: 0xF7F2E7,
            spine_bg: 0x1E2A4A,
            spine_text: 0xF7F2E7,
            headline: "Every child asks why.".into(),
            blurb: "A book about curiosity.".into(),
            author_bio: "A. Writer writes.".into(),
            publisher: String::new(),
            barcode: BarcodeMode::Printer,
            barcode_image: None,
            author_photo: None,
            match_front: true,
            show_spine_text: true,
            spine_top_to_bottom: true,
            artwork: None,
            my_files: false,
            own_front: None,
            own_spine: None,
            own_back: None,
            preview: false,
            ai_generated: false,
        }
    }

    #[test]
    fn source_has_wrap_and_rotated_spine() {
        let src = cover_typst_source(&sample());
        assert!(src.contains("width: 12.8500in"));
        assert!(src.contains("rotate(90deg"));
        assert!(src.contains("Why We Wonder"));
    }

    #[test]
    fn no_shade_without_artwork() {
        let src = cover_typst_source(&sample());
        assert!(!src.contains("inset: 10pt"));
    }

    #[test]
    fn typesets_a_cover_pdf() {
        let pdf = to_cover_pdf(&sample()).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        assert!(pdf.len() > 1_000);
    }

    #[test]
    fn renders_svg_and_front_jpeg() {
        let svg = to_cover_svg(&sample()).unwrap();
        assert!(svg.contains("<svg"));
        let jpeg = cover_front_jpeg(&sample(), 512).unwrap();
        assert!(jpeg.starts_with(&[0xFF, 0xD8]));
    }

    #[test]
    fn embeds_xmp_segment_after_soi() {
        let xmp = ai_cover_xmp();
        let jpeg = embed_jpeg_xmp(vec![0xFF, 0xD8, 0xFF, 0xD9], &xmp);
        assert_eq!(&jpeg[..4], &[0xFF, 0xD8, 0xFF, 0xE1]);
        let uri = b"http://ns.adobe.com/xap/1.0/\0";
        assert!(jpeg.windows(uri.len()).any(|window| window == uri));
        assert!(
            jpeg.windows(b"AI-generated cover art".len())
                .any(|window| window == b"AI-generated cover art")
        );
        assert!(jpeg.ends_with(&[0xFF, 0xD9]));
    }

    #[test]
    fn spine_text_fits_at_kdp_minimum() {
        let mut o = sample();
        o.pages = 79;
        o.show_spine_text = true;
        let o = o.for_printer(Printer::AmazonKdp, Paper::White);
        assert!(o.spine_has_text());
        let (_, measurements) = render_cover(&o).unwrap();
        let thickness = measurements
            .spine_thickness()
            .expect("spine text is measured");
        assert!(
            thickness + 2.0 * o.spine_text_margin <= o.spine + 0.01,
            "spine text thickness {thickness} does not fit spine {} with margin {}",
            o.spine,
            o.spine_text_margin
        );
    }

    #[test]
    fn measured_checks_clear_for_kdp() {
        let o = sample().for_printer(Printer::AmazonKdp, Paper::PremiumColour);
        let (_, measurements) = render_cover(&o).unwrap();
        let geometry = CoverTextGeometry::from_options(&o);
        let issues = cover_text_issues(&geometry, &measurements);
        assert!(issues.is_empty(), "unexpected issues: {issues:?}");
    }

    #[test]
    fn ai_cover_jpeg_has_xmp() {
        let mut o = sample();
        o.ai_generated = true;
        let jpeg = cover_front_jpeg(&o, 128).unwrap();
        let uri = b"http://ns.adobe.com/xap/1.0/";
        assert!(jpeg.windows(uri.len()).any(|window| window == uri));
    }

    #[test]
    fn collects_measured_text_boxes() {
        let o = sample();
        let (_, measurements) = render_cover(&o).unwrap();
        let title = measurements
            .get("front.title")
            .expect("front title is measured");
        assert!(title.w > 0.0 && title.h > 0.0);
        assert!(title.x > 0.0 && title.y > 0.0);
        // The subtitle sits below the title and inside the front trim.
        let subtitle = measurements
            .get("front.subtitle")
            .expect("front subtitle is measured");
        assert!(subtitle.y >= title.y);
        assert!(measurements.get("back.blurb").is_some());
        assert!(measurements.get("front.author").is_some());
        assert!(measurements.get("spine.title").is_some());
        // The sample is comfortable, so the measured boxes clear every check.
        let geometry = CoverTextGeometry::from_options(&o);
        let issues = cover_text_issues(&geometry, &measurements);
        assert!(issues.is_empty(), "unexpected issues: {issues:?}");
    }

    #[test]
    fn flags_text_outside_safe_area() {
        let o = sample();
        let geometry = CoverTextGeometry::from_options(&o);
        let safe = safe_rect(&geometry, CoverTextArea::Front);
        let measurements = CoverMeasurements {
            elements: vec![CoverTextElement {
                name: "front.subtitle".into(),
                bounds: CoverBox {
                    x: safe.x - 0.06,
                    y: safe.y + 0.1,
                    w: 1.0,
                    h: 0.2,
                },
            }],
            ..Default::default()
        };
        let issues = cover_text_issues(&geometry, &measurements);
        let issue = issues
            .iter()
            .find(|issue| issue.kind == CoverIssueKind::OutsideSafeArea)
            .expect("the subtitle is flagged");
        assert_eq!(issue.element, "Subtitle");
        assert_eq!(issue.area, CoverTextArea::Front);
        assert!((issue.amount - 0.06).abs() < 0.001);
    }

    #[test]
    fn flags_text_overlapping_barcode() {
        let o = sample();
        let geometry = CoverTextGeometry::from_options(&o);
        let (bx, by, bw, bh) = o.barcode_rect();
        let measurements = CoverMeasurements {
            elements: vec![CoverTextElement {
                name: "back.blurb".into(),
                bounds: CoverBox {
                    x: bx - 0.1,
                    y: by + 0.1,
                    w: bw,
                    h: bh,
                },
            }],
            ..Default::default()
        };
        let issues = cover_text_issues(&geometry, &measurements);
        assert!(issues.iter().any(|issue| {
            issue.kind == CoverIssueKind::OverlapsBarcode && issue.element == "Blurb"
        }));
    }

    #[test]
    fn artwork_fills_the_bleed_and_shades_title_and_author() {
        let mut o = sample();
        o.artwork = Some(CoverImage {
            name: "artwork.svg".into(),
            bytes: br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#888888"/></svg>"##.to_vec(),
        });
        o.keep_text_readable = true;
        o.publisher = "Nugget Press".into();
        let src = cover_typst_source(&o);
        // 6 x 9 trim plus bleed: 6.125 x 9.25, from the top bleed edge.
        assert!(src.contains("dy: 0in, box(width: 6.1250in, height: 9.2500in"));
        // No rounded boxes; a top gradient and a bottom gradient behind the
        // author, and the 6 x 9 subtitle minimum.
        assert!(!src.contains("inset: 10pt"));
        assert_eq!(src.matches("gradient.linear").count(), 2);
        assert!(src.contains("if sub-base-size < 10.50pt"));
        let (_, measurements) = render_cover(&o).unwrap();
        assert!(measurements.get("front.title").is_some());
        assert!(measurements.get("front.subtitle").is_some());
        assert!(measurements.get("front.author").is_some());
    }

    #[test]
    fn centred_title_uses_a_radial_gradient() {
        let mut o = sample();
        o.artwork = Some(CoverImage {
            name: "artwork.svg".into(),
            bytes: br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#888888"/></svg>"##.to_vec(),
        });
        o.keep_text_readable = true;
        o.title_top = false;
        o.title_center = true;
        let src = cover_typst_source(&o);
        assert!(src.contains("gradient.radial"));
        // Only the author's bottom gradient is linear.
        assert_eq!(src.matches("gradient.linear").count(), 1);
    }

    #[test]
    fn subtitle_minimum_scales_with_trim() {
        let six = cover_typst_source(&sample());
        assert!(six.contains("if sub-base-size < 10.50pt"));
        let mut five = sample();
        five.trim = (5.0, 8.0);
        five.spine = crate::cover::spine_width_for(120, Paper::Cream, Printer::AmazonKdp);
        let five = cover_typst_source(&five);
        assert!(five.contains("if sub-base-size < 9.50pt"));
    }

    #[test]
    fn preview_placeholders_typeset() {
        let mut o = sample();
        o.preview = true;
        o.headline.clear();
        o.blurb.clear();
        o.author_bio.clear();
        let (_, measurements) = render_cover(&o).expect("preview placeholders should typeset");
        assert!(measurements.get("front.title").is_some());
    }

    #[test]
    fn publisher_sits_above_the_bottom_trim() {
        let mut o = sample();
        o.publisher = "Nugget Press".into();
        let (_, measurements) = render_cover(&o).unwrap();
        let publisher = measurements
            .get("back.publisher")
            .expect("the publisher is measured");
        let trim_bottom = o.bleed + o.trim.1;
        let gap = trim_bottom - publisher.bottom();
        assert!((0.5..0.8).contains(&gap), "publisher gap is {gap}");
    }

    #[test]
    fn design_margins_scale_and_exceed_printer_safe() {
        let (mx, my) = design_margin((6.0, 9.0));
        assert!((mx - 0.55).abs() < 0.001);
        assert!((my - 0.55).abs() < 0.001);
        let (mx5, my5) = design_margin((5.0, 8.0));
        assert!((mx5 - 0.55 * 5.0 / 6.0).abs() < 0.001);
        assert!((my5 - 0.55 * 8.0 / 9.0).abs() < 0.001);
        let o = sample().for_printer(Printer::AmazonKdp, Paper::White);
        let g = CoverTextGeometry::from_options(&o);
        assert!(g.margin.0 > g.safe);
        let front = safe_rect(&g, CoverTextArea::Front);
        assert!((front.x - (o.bleed + o.trim.0 + o.spine + 0.55)).abs() < 0.001);
    }

    #[test]
    fn barcode_uses_the_shared_inset() {
        let o = sample();
        let (x, y, w, h) = o.barcode_rect();
        assert!((w - BARCODE_WIDTH_INCHES).abs() < 0.001);
        assert!((h - BARCODE_HEIGHT_INCHES).abs() < 0.001);
        assert!((o.bleed + o.trim.0 - x - w - BARCODE_INSET_INCHES).abs() < 0.001);
        assert!((o.bleed + o.trim.1 - y - h - BARCODE_INSET_INCHES).abs() < 0.001);
    }

    #[test]
    fn long_title_shrinks_to_fit_three_lines() {
        let mut o = sample();
        o.trim = (5.0, 8.0);
        o.pages = 120;
        o.title = "The Extraordinary and Unforeseen Adventures of a Very Long Title Indeed".into();
        o.title_size_pt = 40.0;
        o.author = "A. N. Author".into();
        let o = o.for_printer(Printer::AmazonKdp, Paper::Cream);
        let (_, measurements) = render_cover(&o).unwrap();
        let fit = measurements.title_fit().expect("title fit is measured");
        assert!(fit.chosen_pt > 0.0);
        assert!(
            fit.used_pt > 0.0,
            "the title should still fit at the smallest size: {fit:?}"
        );
        assert!(
            fit.used_pt < fit.chosen_pt,
            "the title should shrink: {fit:?}"
        );
        let title = measurements.get("front.title").expect("title measured");
        let geometry = CoverTextGeometry::from_options(&o);
        let safe = safe_rect(&geometry, CoverTextArea::Front);
        assert!(
            title.overshoot(&safe) < 0.001,
            "title {title:?} outside {safe:?}"
        );
    }

    #[test]
    fn blurb_overflow_detection() {
        let o = sample();
        let g = CoverTextGeometry::from_options(&o);
        let barcode = g.barcode.expect("the sample reserves a barcode");
        let measurements = CoverMeasurements {
            elements: vec![CoverTextElement {
                name: "back.blurb".into(),
                bounds: CoverBox {
                    x: barcode.x,
                    y: barcode.y + 0.1,
                    w: 1.0,
                    h: 0.5,
                },
            }],
            ..Default::default()
        };
        assert!(blurb_overflows(&g, &measurements));
    }

    #[test]
    fn title_styles_set_weight_case_tracking_and_leading() {
        let classic = cover_typst_source(&sample());
        assert!(classic.contains("weight: \"semibold\""));
        assert!(classic.contains("tracking: -0.010em"));
        assert!(classic.contains("0.050em"));
        assert!(classic.contains("0.120em"));

        let mut modern = sample();
        modern.title_style = TitleStyle::Modern;
        let modern = cover_typst_source(&modern);
        assert!(modern.contains("weight: \"bold\""));
        assert!(modern.contains("tracking: 0.040em"));
        assert!(modern.contains("upper("));
        assert!(modern.contains("0.120em"));

        let mut elegant = sample();
        elegant.title_style = TitleStyle::Elegant;
        let elegant = cover_typst_source(&elegant);
        assert!(elegant.contains("weight: \"light\""));
        assert!(elegant.contains("tracking: 0.020em"));
        assert!(elegant.contains("0.100em"));
        assert!(elegant.contains("0.150em"));
    }

    #[test]
    fn subtitle_style_depends_on_length() {
        let mut short = sample();
        short.subtitle = "A novella".into();
        let src = cover_typst_source(&short);
        assert!(src.contains("smallcaps(all: true"));
        assert!(src.contains("tracking: 0.12em"));
        assert!(!src.contains("italic"));
        assert!(src.contains(", 85%)"));
        render_cover(&short).expect("a short small-caps subtitle should typeset");

        let mut long = sample();
        long.subtitle = "A longer subtitle that should stay upright over two lines".into();
        let src = cover_typst_source(&long);
        assert!(!src.contains("smallcaps("));
        assert!(!src.contains("italic"));
        render_cover(&long).expect("a long upright subtitle should typeset");

        let mut elegant = sample();
        elegant.title_style = TitleStyle::Elegant;
        elegant.subtitle = "A novella".into();
        let src = cover_typst_source(&elegant);
        assert!(src.contains("smallcaps(all: true"));
        assert!(!src.contains("italic"));
    }

    #[test]
    fn subtitle_ratio_gap_and_opacity_match_the_spec() {
        let src = cover_typst_source(&sample());
        assert!(src.contains("draw-size * 0.38"));
        assert!(src.contains("v(0.2200in)"));
        assert!(src.contains(", 85%)"));
    }

    #[test]
    fn author_size_is_42_percent_with_a_trim_minimum() {
        let six = cover_typst_source(&sample());
        assert!(six.contains("calc.max(13.00pt, 0.42 * draw-size)"));

        let mut five = sample();
        five.trim = (5.0, 8.0);
        let five = cover_typst_source(&five);
        assert!(five.contains("calc.max(12.00pt, 0.42 * draw-size)"));
    }

    #[test]
    fn title_keeps_short_words_with_the_next_word() {
        let mut o = sample();
        o.title = "The Extraordinary and Unforeseen Adventures of a Very Long Title".into();
        let src = cover_typst_source(&o);
        assert!(src.contains("The\u{00A0}Extraordinary"));
        assert!(src.contains("and\u{00A0}Unforeseen"));
        assert!(src.contains("of\u{00A0}a\u{00A0}Very"));
        // The last two words always stay together.
        assert!(src.contains("Long\u{00A0}Title"));

        let mut one = sample();
        one.title = "Wonder".into();
        one.subtitle.clear();
        let src = cover_typst_source(&one);
        assert!(!src.contains('\u{00A0}'));
    }

    #[test]
    fn wrapped_titles_use_looser_leading_and_balanced_widths() {
        let src = cover_typst_source(&sample());
        assert!(src.contains("let title-draw-w = if full-lines > 1"));
        assert!(src.contains("let title-leading = if full-lines > 1 { 0.120em } else { 0.050em }"));
        assert!(src.contains("let sub-draw-w = if sub-full-lines > 1"));
    }

    #[test]
    fn wrapped_line_heights_are_higher_than_single_line() {
        assert!(TitleStyle::Classic.wrapped_line_height() > TitleStyle::Classic.line_height());
        assert!(TitleStyle::Modern.wrapped_line_height() > TitleStyle::Modern.line_height());
        assert!(TitleStyle::Elegant.wrapped_line_height() > TitleStyle::Elegant.line_height());
        assert_eq!(TitleStyle::Classic.wrapped_line_height(), 1.12);
        assert_eq!(TitleStyle::Elegant.wrapped_line_height(), 1.15);
    }

    #[test]
    fn spine_hides_when_the_title_cannot_fit() {
        let mut o = sample();
        o.trim = (5.0, 8.0);
        o.pages = 300;
        o.title = "An Extremely Long Spine Title That Goes On And On ".repeat(20);
        let o = o.for_printer(Printer::AmazonKdp, Paper::Cream);
        let (_, measurements) = render_cover(&o).unwrap();
        let fit = measurements.spine_fit().expect("spine fit is measured");
        assert!(
            fit.title_pt <= 0.0 || fit.author_pt <= 0.0,
            "the spine should drop text that does not fit: {fit:?}"
        );
    }

    #[test]
    fn own_slots_join_to_the_full_wrap_width() {
        let trim = (6.0, 9.0);
        let spine = 0.6;
        let bleed = 0.125;
        let slots = own_slots(trim, spine, bleed);
        let back = slots
            .iter()
            .find(|slot| slot.part == OwnFilePart::Back)
            .unwrap();
        let spine_slot = slots
            .iter()
            .find(|slot| slot.part == OwnFilePart::Spine)
            .unwrap();
        let front = slots
            .iter()
            .find(|slot| slot.part == OwnFilePart::Front)
            .unwrap();
        let wrap_w = trim.0 * 2.0 + spine + bleed * 2.0;
        assert!(back.x.abs() < 1e-4);
        assert!((back.w - (trim.0 + bleed)).abs() < 1e-4);
        assert!((spine_slot.x - (bleed + trim.0)).abs() < 1e-4);
        assert!((spine_slot.w - spine).abs() < 1e-4);
        assert!((front.x - (bleed + trim.0 + spine)).abs() < 1e-4);
        assert!((front.w - (trim.0 + bleed)).abs() < 1e-4);
        assert!((back.w + spine_slot.w + front.w - wrap_w).abs() < 1e-4);
        assert!((front.x + front.w - wrap_w).abs() < 1e-4);
    }

    #[test]
    fn own_files_layout_draws_three_image_slots_and_no_text() {
        let mut o = sample();
        o.my_files = true;
        let image = |name: &str| CoverImage {
            name: name.into(),
            bytes: Vec::new(),
        };
        o.own_front = Some(image("own-front.png"));
        o.own_spine = Some(image("own-spine.png"));
        o.own_back = Some(image("own-back.png"));
        let src = cover_typst_source(&o);
        assert!(src.contains("own-front.png"));
        assert!(src.contains("own-spine.png"));
        assert!(src.contains("own-back.png"));
        assert_eq!(src.matches("fit: \"cover\"").count(), 3);
        assert!(!src.contains("cover-meta"));
        assert!(!src.contains("front.title"));
    }

    #[test]
    fn own_missing_slot_keeps_the_background_colour() {
        let mut o = sample();
        o.my_files = true;
        o.own_front = Some(CoverImage {
            name: "own-front.png".into(),
            bytes: Vec::new(),
        });
        o.own_back = Some(CoverImage {
            name: "own-back.png".into(),
            bytes: Vec::new(),
        });
        o.own_spine = None;
        let src = cover_typst_source(&o);
        assert_eq!(src.matches("fill: rgb(").count(), 1 + 2); // page fill + spine rect
    }

    #[test]
    fn cover_fit_crops_from_the_centre_without_stretching() {
        // A 2:3 image in a 6.125 x 9.25 slot is slightly wider than the slot.
        let fit = cover_fit(1000, 1500, 6.125, 9.25);
        assert!((fit.scale - 9.25 / 1500.0).abs() < 1e-6);
        assert!(fit.cropped_x > 0.0 && fit.cropped_x < 0.02);
        assert!(fit.cropped_y.abs() < 1e-6);

        // A 3:4 image is much wider than the slot.
        let fit = cover_fit(900, 1200, 6.125, 9.25);
        assert!((fit.scale - 9.25 / 1200.0).abs() < 1e-6);
        assert!(fit.cropped_x > 0.1);
        assert!(fit.cropped_y.abs() < 1e-6);
    }

    #[test]
    fn own_file_issues_cover_missing_shape_resolution_and_spine_width() {
        let trim = (6.0, 9.0);
        let spine = 0.6;
        let bleed = 0.125;
        let front = (1838, 2775);
        let spine_dims = (180, 2775);
        let back = (1838, 2775);

        // Correct files: no warnings, only the barcode reminder when asked.
        let issues = own_file_issues(
            trim,
            spine,
            bleed,
            Some(front),
            Some(spine_dims),
            Some(back),
            false,
        );
        assert!(issues.is_empty(), "unexpected issues: {issues:?}");

        // Missing spine.
        let issues = own_file_issues(trim, spine, bleed, Some(front), None, Some(back), false);
        assert!(
            issues.iter().any(|issue| issue.message
                == "Spine image is missing. The background colour will be used.")
        );

        // 4% too wide.
        let wide = ((front.0 as f32 * 1.04).round() as u32, front.1);
        let issues = own_file_issues(
            trim,
            spine,
            bleed,
            Some(wide),
            Some(spine_dims),
            Some(back),
            false,
        );
        assert!(issues.iter().any(|issue| {
            issue
                .message
                .contains("4% too wide; the sides will be cropped.")
        }));

        // Low resolution.
        let issues = own_file_issues(
            trim,
            spine,
            bleed,
            Some(front),
            Some(spine_dims),
            Some((500, 750)),
            false,
        );
        assert!(issues.iter().any(|issue| {
            issue.message.contains("81 dpi at print size")
                && issue.message.contains("1,838 × 2,775 px")
        }));

        // Spine image made for a different width.
        let issues = own_file_issues(
            trim,
            spine,
            bleed,
            Some(front),
            Some((210, 2775)),
            Some(back),
            false,
        );
        assert!(issues.iter().any(|issue| issue.message
            == "Your spine image was made for 0.70 in; the book now needs 0.60 in."));

        // Printer barcode reminder.
        let issues = own_file_issues(
            trim,
            spine,
            bleed,
            Some(front),
            Some(spine_dims),
            Some(back),
            true,
        );
        assert!(
            issues
                .iter()
                .any(|issue| issue.message.contains("keep the barcode area"))
        );
    }

    #[test]
    fn ebook_cover_keeps_the_trim_proportions() {
        for (trim, expected_w) in [((6.0, 9.0), 1707), ((5.5, 8.5), 1656), ((5.0, 8.0), 1600)] {
            let mut o = sample();
            o.trim = trim;
            o.spine = 0.6;
            let jpeg = cover_front_jpeg(&o, 2560).expect("the ebook cover should render");
            let image = image::load_from_memory(&jpeg).expect("valid JPEG");
            assert_eq!(image.width(), expected_w, "trim {trim:?}");
            assert_eq!(image.height(), 2560, "trim {trim:?}");
        }
    }
}
