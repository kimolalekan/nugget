//! Compiling a book into finished files: PDF (typeset with Typst), EPUB 3,
//! DOCX and Markdown, plus print-cover geometry.
//!
//! Every format starts from a [`Manuscript`]: the book's sections in reading
//! order with their blocks, built from a project or by hand.

pub mod artwork;
pub mod cover;
mod cover_layout;
mod docx;
mod epub;
mod error;
pub mod fonts;
mod import;
mod manuscript;
mod markdown;
mod pdf;
mod screenplay;
mod script_text;

pub use artwork::{ArtworkAnalysis, analyze_artwork};
pub use cover::{
    BARCODE_HEIGHT_INCHES, BARCODE_INSET_INCHES, BARCODE_WIDTH_INCHES, CoverGeometry, CoverScale,
    GUIDE_BARCODE_OPACITY, GUIDE_BLEED_OPACITY, GUIDE_DASH, GUIDE_FOLD_OPACITY, GUIDE_LINE_WIDTH,
    GUIDE_SAFE_OPACITY, GUIDE_TRIM_OPACITY, Paper, Printer, PrinterSpec, TITLE_SIZES_PT,
    author_min_pt, design_margin, printer_spec, spine_width_for, spine_width_inches,
    subtitle_min_pt,
};
pub use cover_layout::{
    BarcodeMode, CoverBox, CoverFit, CoverImage, CoverIssueKind, CoverMeasurements, CoverOptions,
    CoverTextArea, CoverTextElement, CoverTextGeometry, CoverTextIssue, OwnFileIssue, OwnFilePart,
    OwnIssueSeverity, OwnSlot, SpineFit, TitleFit, TitleStyle, blurb_overflows, cover_fit,
    cover_front_jpeg, cover_text_issues, own_file_issues, own_slots, render_cover, safe_rect,
    to_cover_pdf, to_cover_svg,
};
pub use docx::to_docx;
pub use epub::to_epub;
pub use error::ExportError;
pub use fonts::FontAsset;
pub use import::{ImportKind, Imported, read_import};
pub use manuscript::{Manuscript, ScreenplayMeta, Section, SectionKind};
pub use markdown::to_markdown;
pub use pdf::{
    ManuscriptPagination, PdfOptions, SectionPages, manuscript_page_count, manuscript_pagination,
    register_fonts, source_for, to_pdf, to_screenplay_typst, to_typst_source,
};
pub use screenplay::{to_fdx, to_fountain};
pub use script_text::{spoken_minutes, to_script_text, to_srt};

use std::path::{Path, PathBuf};

use nugget_core::{Project, write_atomic};

/// The formats Nugget exports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    Pdf,
    Epub,
    Docx,
    Markdown,
    Fountain,
    FinalDraft,
    PlainText,
    Captions,
}

impl Format {
    pub const ALL: [Format; 8] = [
        Format::Pdf,
        Format::Epub,
        Format::Docx,
        Format::Markdown,
        Format::Fountain,
        Format::FinalDraft,
        Format::PlainText,
        Format::Captions,
    ];

    /// The formats offered for a template.
    pub fn for_template(template: &str) -> &'static [Format] {
        match template {
            "screenplay" => &[
                Format::Pdf,
                Format::FinalDraft,
                Format::Fountain,
                Format::Docx,
            ],
            nugget_core::AUDIO_VIDEO => &[
                Format::Pdf,
                Format::Docx,
                Format::Captions,
                Format::PlainText,
            ],
            _ => &[Format::Pdf, Format::Epub, Format::Docx, Format::Markdown],
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::Pdf => "PDF",
            Format::Epub => "EPUB 3",
            Format::Docx => "DOCX",
            Format::Markdown => "Markdown",
            Format::Fountain => "Fountain",
            Format::FinalDraft => "Final Draft",
            Format::PlainText => "Plain text",
            Format::Captions => "Captions",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Format::Pdf => "Print-ready, typeset with Typst",
            Format::Epub => "Ebook with cover, contents and metadata",
            Format::Docx => "For editors and publishers",
            Format::Markdown => "Single file, plain text",
            Format::Fountain => "Plain-text screenplay for any script app",
            Format::FinalDraft => "Opens in Final Draft and most script apps",
            Format::PlainText => "For a teleprompter or any app",
            Format::Captions => "Subtitles (.srt), timed at a speaking pace",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Pdf => "pdf",
            Format::Epub => "epub",
            Format::Docx => "docx",
            Format::Markdown => "md",
            Format::Fountain => "fountain",
            Format::FinalDraft => "fdx",
            Format::PlainText => "txt",
            Format::Captions => "srt",
        }
    }
}

/// Exports `project` in each format into its `exports/` folder and returns
/// the written paths.
pub fn export_project(project: &Project, formats: &[Format]) -> Result<Vec<PathBuf>, ExportError> {
    let manuscript = Manuscript::from_project(project)?;
    let dir = project.root().join("exports");
    let stem = sanitize(&project.book.title);
    let options = PdfOptions::from_template(&project.template.export);
    let mut written = Vec::new();
    for format in formats {
        let path = dir.join(format!("{stem}.{}", format.extension()));
        let bytes = match format {
            Format::Pdf => to_pdf(&manuscript, &options)?,
            Format::Epub => to_epub(&manuscript, None)?,
            Format::Docx => to_docx(&manuscript)?,
            Format::Markdown => to_markdown(&manuscript).into_bytes(),
            Format::Fountain => to_fountain(&manuscript).into_bytes(),
            Format::FinalDraft => to_fdx(&manuscript).into_bytes(),
            Format::PlainText => to_script_text(&manuscript).into_bytes(),
            Format::Captions => to_srt(&manuscript).into_bytes(),
        };
        write_atomic(&path, &bytes)?;
        written.push(path);
    }
    Ok(written)
}

fn sanitize(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
                c
            } else {
                ' '
            }
        })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        "Manuscript".into()
    } else {
        cleaned
    }
}

pub(crate) fn file_exists(path: &Path) -> bool {
    path.exists()
}
