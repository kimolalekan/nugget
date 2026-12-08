//! Print-cover geometry: a wrap is back + spine + front, plus bleed.
//!
//! Every print constant lives here or next to the layout so the studio, the
//! checks and the exporters cannot drift apart.

/// Paper stock, which sets page thickness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paper {
    White,
    Cream,
    StandardColour,
    PremiumColour,
}

impl Paper {
    /// Approximate thickness per page in inches for the generic fallback.
    /// Print services publish their own figures; check yours before ordering
    /// a proof.
    pub fn inches_per_page(self) -> f32 {
        printer_spec(Printer::Generic).thickness(self)
    }
}

/// Print service, which decides bleed, safe margin and spine conventions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Printer {
    #[default]
    AmazonKdp,
    IngramSpark,
    Generic,
}

/// The published values the layout, checks and guides share.
#[derive(Debug, Clone, Copy)]
pub struct PrinterSpec {
    pub bleed: f32,
    /// Distance from the trim edge that should stay free of text.
    pub safe: f32,
    /// Minimum page count that can carry spine text.
    pub min_spine_pages: u32,
    /// Clearance from each spine edge for spine text.
    pub spine_text_margin: f32,
    /// Thickness per page for each paper stock, in inches.
    pub white: f32,
    pub cream: f32,
    pub standard_colour: f32,
    pub premium_colour: f32,
}

impl PrinterSpec {
    pub fn thickness(self, paper: Paper) -> f32 {
        match paper {
            Paper::White => self.white,
            Paper::Cream => self.cream,
            Paper::StandardColour => self.standard_colour,
            Paper::PremiumColour => self.premium_colour,
        }
    }
}

/// Barcode area, in inches, measured from the bottom-right of the back trim.
pub const BARCODE_WIDTH_INCHES: f32 = 2.0;
pub const BARCODE_HEIGHT_INCHES: f32 = 1.2;
/// The barcode's bottom-right corner sits this far inside the trim and the
/// spine fold.
pub const BARCODE_INSET_INCHES: f32 = 0.55;

/// Title size presets in points.
pub const TITLE_SIZES_PT: [f32; 3] = [26.0, 32.0, 40.0];

/// Scales a 6 x 9 reference measurement to the actual trim. Horizontal values
/// use the width ratio, vertical values the height ratio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoverScale {
    pub x: f32,
    pub y: f32,
}

impl CoverScale {
    pub fn from_trim(trim: (f32, f32)) -> Self {
        Self {
            x: trim.0 / 6.0,
            y: trim.1 / 9.0,
        }
    }

    /// A horizontal distance in inches.
    pub fn horizontal(self, inches: f32) -> f32 {
        inches * self.x
    }

    /// A vertical distance in inches.
    pub fn vertical(self, inches: f32) -> f32 {
        inches * self.y
    }

    /// A font size in points, scaled with the trim width.
    pub fn points(self, points: f32) -> f32 {
        points * self.x
    }
}

/// Minimum subtitle size in points, anchored at 9.5 pt for 5 x 8 and
/// 10.5 pt for 6 x 9, and scaled linearly for other trims.
pub fn subtitle_min_pt(trim: (f32, f32)) -> f32 {
    9.5 + (trim.0 - 5.0)
}

/// Minimum author size in points, anchored at 12 pt for 5 x 8 and 13 pt for
/// 6 x 9, and scaled linearly for other trims.
pub fn author_min_pt(trim: (f32, f32)) -> f32 {
    12.0 + (trim.0 - 5.0)
}

/// The design margin (inside the trim) used for text on the front and back.
/// It is deliberately larger than the printers' minimum safe area so text is
/// never cramped against the safe-area line.
pub fn design_margin(trim: (f32, f32)) -> (f32, f32) {
    let scale = CoverScale::from_trim(trim);
    (
        scale.horizontal(DESIGN_MARGIN_IN),
        scale.vertical(DESIGN_MARGIN_IN),
    )
}

// Design measurements. Every value is given for a 6 x 9 in trim and scaled by
// the trim width/height for other sizes. They are deliberately larger than a
// printer's minimum safe area so text never sits on the safe-area line.
/// Text margin from the trim on every side of the front and back.
pub const DESIGN_MARGIN_IN: f32 = 0.55;
/// Top of the title, below the top trim, for the Top position.
pub const TITLE_TOP_IN: f32 = 0.9;
/// Bottom of the title block, above the bottom trim, for the Bottom position.
pub const TITLE_BOTTOM_IN: f32 = 1.4;
/// Horizontal inset from the trim for the widest title line.
pub const TITLE_MAX_INSET_IN: f32 = 0.7;
/// Author baseline from the top/bottom trim.
pub const AUTHOR_BASELINE_IN: f32 = 0.65;
/// Gap between the title and subtitle.
pub const SUBTITLE_GAP_IN: f32 = 0.22;
/// The subtitle is about 38% of the title size.
pub const SUBTITLE_RATIO: f32 = 0.38;
/// The subtitle's extra leading, in em. Keeps two lines comfortably apart.
pub const SUBTITLE_LEADING_EM: f32 = 0.3;
/// Top of the back-cover headline below the top trim.
pub const BACK_HEADLINE_TOP_IN: f32 = 0.75;
/// Gap below the headline before the blurb.
pub const BACK_BLURB_GAP_IN: f32 = 0.2;
/// Gap below the blurb before the author photo and bio.
pub const BACK_PHOTO_GAP_IN: f32 = 0.3;
/// Spine text start/end from the top/bottom trim.
pub const SPINE_TEXT_TOP_IN: f32 = 0.6;
pub const SPINE_TEXT_BOTTOM_IN: f32 = 0.6;
/// Spine text clearance from each spine edge (independent of the printer).
pub const SPINE_TEXT_EDGE_IN: f32 = 0.0625;
/// Author photo diameter and the gutter beside it.
pub const BACK_PHOTO_SIZE_IN: f32 = 0.8;
pub const BACK_PHOTO_GUTTER_IN: f32 = 0.2;
/// Gap kept between the title area and the author line.
pub const TITLE_AUTHOR_GAP_IN: f32 = 0.3;
/// Extra gap below a top author line before the title may start.
pub const TITLE_AUTHOR_TOP_GAP_IN: f32 = 0.2;
/// The author line is about 42% of the drawn title size.
pub const AUTHOR_RATIO: f32 = 0.42;
/// Author letter spacing (14%), reduced first when the name is too wide.
pub const AUTHOR_TRACKING_EM: f32 = 0.14;
/// Gap between the spine title and author.
pub const SPINE_AUTHOR_GAP_IN: f32 = 0.25;
/// Spine publisher: distance from the bottom trim, maximum length and size.
pub const SPINE_PUBLISHER_BOTTOM_IN: f32 = 0.15;
pub const SPINE_PUBLISHER_MAX_IN: f32 = 0.4;
pub const SPINE_PUBLISHER_SCALE: f32 = 0.5;

// Font sizes at a 6 x 9 trim; scaled with the trim width.
pub const BACK_HEADLINE_PT: f32 = 15.0;
pub const BACK_BLURB_PT: f32 = 11.0;
pub const BACK_BIO_PT: f32 = 9.5;
pub const BACK_PUBLISHER_PT: f32 = 8.0;
pub const TITLE_LINE_HEIGHT: f32 = 1.05;
pub const BACK_HEADLINE_LINE_HEIGHT: f32 = 1.2;
pub const BACK_BLURB_LINE_HEIGHT: f32 = 1.45;
pub const SPINE_MAX_FONT_SCALE: f32 = 0.65;

/// Guide styles shared by the studio overlay.
pub const GUIDE_LINE_WIDTH: f32 = 1.0;
pub const GUIDE_DASH: [f32; 2] = [4.0, 4.0];
pub const GUIDE_TRIM_OPACITY: f32 = 0.45;
pub const GUIDE_BLEED_OPACITY: f32 = 0.35;
pub const GUIDE_SAFE_OPACITY: f32 = 0.35;
pub const GUIDE_FOLD_OPACITY: f32 = 0.45;
pub const GUIDE_BARCODE_OPACITY: f32 = 0.35;

/// The Generic row is the fallback for anything a printer does not publish.
pub fn printer_spec(printer: Printer) -> PrinterSpec {
    // Generic is deliberately conservative: a generous safe margin and thick
    // paper so a spine is never under-measured. Confirm the real stock before
    // ordering a proof.
    let generic = PrinterSpec {
        bleed: 0.125,
        safe: 0.25,
        min_spine_pages: 79,
        spine_text_margin: 0.125,
        white: 0.002252,
        cream: 0.0025,
        standard_colour: 0.002347,
        premium_colour: 0.002347,
    };
    match printer {
        Printer::Generic => generic,
        // Amazon KDP paperback cover specifications.
        // Sources: KDP "Create a paperback cover" help page and the KDP
        // paperback cover calculator (spine width per page).
        //   https://kdp.amazon.com/en_US/help/topic/G201953020
        // Bleed 0.125 in on the top, bottom and outside edges. Keep front and
        // back text at least 0.125 in inside the trim, never on the spine.
        // Spine text needs 0.0625 in from each spine edge and is only allowed
        // from 79 pages. KDP adds a 2 x 1.2 in barcode bottom right (bottom
        // left for right-to-left books) when none is uploaded.
        Printer::AmazonKdp => PrinterSpec {
            bleed: 0.125,
            safe: 0.125,
            min_spine_pages: 79,
            spine_text_margin: 0.0625,
            // Black-and-white on white 0.002252; black-and-white on cream
            // 0.0025; standard colour 0.002252; premium colour 0.002347.
            white: 0.002252,
            cream: 0.0025,
            standard_colour: 0.002252,
            premium_colour: 0.002347,
        },
        // IngramSpark cover specifications and spine-width calculator.
        // Source: IngramSpark "Cover guidelines" / "Spine width calculator":
        //   https://www.ingramspark.com/plan-your-book/print/cover-guidelines
        // Bleed 0.125 in. Keep type 0.25 in inside the trim. Spine text from
        // 100 pages with 0.125 in clearance from each spine edge.
        // The 50# white and cream thicknesses are the published figures. The
        // standard and premium colour thicknesses could not be confirmed from
        // the live calculator, so they fall back to Generic; replace them with
        // the values shown in the IngramSpark spine-width calculator for the
        // selected stock before ordering a proof.
        Printer::IngramSpark => PrinterSpec {
            bleed: 0.125,
            safe: 0.25,
            min_spine_pages: 100,
            spine_text_margin: 0.125,
            white: 0.002252,
            cream: 0.0025,
            standard_colour: 0.002347,
            premium_colour: 0.002347,
        },
    }
}

pub fn spine_width_inches(pages: u32, paper: Paper) -> f32 {
    spine_width_for(pages, paper, Printer::Generic)
}

pub fn spine_width_for(pages: u32, paper: Paper, printer: Printer) -> f32 {
    pages as f32 * printer_spec(printer).thickness(paper)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoverGeometry {
    pub trim_width: f32,
    pub trim_height: f32,
    pub spine: f32,
    pub bleed: f32,
}

impl CoverGeometry {
    pub fn new(trim: (f32, f32), pages: u32, paper: Paper) -> Self {
        Self::for_printer(trim, pages, paper, Printer::Generic)
    }

    pub fn for_printer(trim: (f32, f32), pages: u32, paper: Paper, printer: Printer) -> Self {
        Self {
            trim_width: trim.0,
            trim_height: trim.1,
            spine: spine_width_for(pages, paper, printer),
            bleed: printer_spec(printer).bleed,
        }
    }

    /// Full wrap size in inches: back + spine + front, with bleed on all sides.
    pub fn wrap_size(&self) -> (f32, f32) {
        (
            self.trim_width * 2.0 + self.spine + self.bleed * 2.0,
            self.trim_height + self.bleed * 2.0,
        )
    }

    /// Ebook front cover at a given height in pixels, keeping the trim ratio.
    pub fn ebook_pixels(&self, height: u32) -> (u32, u32) {
        let width = (height as f32 * self.trim_width / self.trim_height).round() as u32;
        (width, height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_for_six_by_nine() {
        let g = CoverGeometry::new((6.0, 9.0), 232, Paper::Cream);
        assert!((g.spine - 0.58).abs() < 0.001);
        let (w, h) = g.wrap_size();
        assert!((w - 12.83).abs() < 0.01);
        assert!((h - 9.25).abs() < 0.001);
        assert_eq!(g.ebook_pixels(2560), (1707, 2560));
    }

    #[test]
    fn printer_changes_spine_and_minimum() {
        let kdp = spine_width_for(100, Paper::Cream, Printer::AmazonKdp);
        let ingram = spine_width_for(100, Paper::Cream, Printer::IngramSpark);
        assert!((kdp - ingram).abs() < 0.0001);
        assert_eq!(printer_spec(Printer::AmazonKdp).min_spine_pages, 79);
        assert_eq!(printer_spec(Printer::IngramSpark).min_spine_pages, 100);
    }

    /// Locks down the published per-page thicknesses at the page counts that
    /// matter for spine text (KDP starts at 79, IngramSpark at 100).
    #[test]
    fn spine_width_matrix() {
        struct Row {
            printer: Printer,
            paper: Paper,
            per_page: f32,
        }
        let rows = [
            Row {
                printer: Printer::AmazonKdp,
                paper: Paper::White,
                per_page: 0.002252,
            },
            Row {
                printer: Printer::AmazonKdp,
                paper: Paper::Cream,
                per_page: 0.0025,
            },
            Row {
                printer: Printer::AmazonKdp,
                paper: Paper::StandardColour,
                per_page: 0.002252,
            },
            Row {
                printer: Printer::AmazonKdp,
                paper: Paper::PremiumColour,
                per_page: 0.002347,
            },
            Row {
                printer: Printer::IngramSpark,
                paper: Paper::White,
                per_page: 0.002252,
            },
            Row {
                printer: Printer::IngramSpark,
                paper: Paper::Cream,
                per_page: 0.0025,
            },
            Row {
                printer: Printer::IngramSpark,
                paper: Paper::StandardColour,
                per_page: 0.002347,
            },
            Row {
                printer: Printer::IngramSpark,
                paper: Paper::PremiumColour,
                per_page: 0.002347,
            },
            Row {
                printer: Printer::Generic,
                paper: Paper::White,
                per_page: 0.002252,
            },
            Row {
                printer: Printer::Generic,
                paper: Paper::Cream,
                per_page: 0.0025,
            },
            Row {
                printer: Printer::Generic,
                paper: Paper::StandardColour,
                per_page: 0.002347,
            },
            Row {
                printer: Printer::Generic,
                paper: Paper::PremiumColour,
                per_page: 0.002347,
            },
        ];
        for row in rows {
            for pages in [79, 100, 300] {
                let expected = pages as f32 * row.per_page;
                let actual = spine_width_for(pages, row.paper, row.printer);
                assert!(
                    (actual - expected).abs() < 0.0001,
                    "{row:?} at {pages} pages: expected {expected}, got {actual}",
                    row = (row.printer, row.paper)
                );
            }
        }
    }

    #[test]
    fn paper_thickness_is_mapped_per_stock() {
        let spec = printer_spec(Printer::AmazonKdp);
        assert_eq!(spec.thickness(Paper::White), 0.002252);
        assert_eq!(spec.thickness(Paper::Cream), 0.0025);
        assert_eq!(spec.thickness(Paper::StandardColour), 0.002252);
        assert_eq!(spec.thickness(Paper::PremiumColour), 0.002347);
    }

    #[test]
    fn author_minimum_scales_with_trim() {
        assert_eq!(author_min_pt((5.0, 8.0)), 12.0);
        assert_eq!(author_min_pt((6.0, 9.0)), 13.0);
        assert!((author_min_pt((5.5, 8.5)) - 12.5).abs() < 1e-4);
    }
}
