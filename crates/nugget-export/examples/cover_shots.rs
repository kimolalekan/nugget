//! Renders sample covers to PNG crops for layout review.
//!
//! Run with:
//!   cargo run -p nugget-export --example cover_shots
//!
//! The four crops match the studio views: front (fold to bleed), back (bleed
//! to fold), spine (between the folds) and the full wrap.

use std::path::Path;

use nugget_export::{
    BarcodeMode, CoverImage, CoverOptions, Paper, Printer, TitleStyle, analyze_artwork,
    printer_spec, render_cover, spine_width_for,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    register_bundled_fonts();
    let out = Path::new("docs/cover-shots");
    std::fs::create_dir_all(out)?;
    render("how-i-met-your-mother-6x9", &six_by_nine(), out)?;
    render("long-title-5x8", &five_by_eight_long_title(), out)?;
    render(
        "artwork-dark-6x9",
        &with_artwork(six_by_nine(), dark_artwork(), true),
        out,
    )?;
    render(
        "artwork-light-6x9",
        &with_artwork(six_by_nine(), light_artwork(), true),
        out,
    )?;
    render(
        "artwork-uploaded-6x9",
        &with_artwork(six_by_nine(), uploaded_artwork(), false),
        out,
    )?;
    render(
        "artwork-dark-5x8",
        &with_artwork(five_by_eight_long_title(), dark_artwork(), true),
        out,
    )?;
    render(
        "artwork-light-5x8",
        &with_artwork(five_by_eight_long_title(), light_artwork(), true),
        out,
    )?;
    render(
        "artwork-uploaded-5x8",
        &with_artwork(five_by_eight_long_title(), uploaded_artwork(), false),
        out,
    )?;
    render("placeholder-preview-6x9", &placeholder_preview(), out)?;
    render(
        "my-files-correct-6x9",
        &my_files(six_by_nine(), 1.0, false, false),
        out,
    )?;
    render(
        "my-files-correct-5x8",
        &my_files(five_by_eight_long_title(), 1.0, false, false),
        out,
    )?;
    render(
        "my-files-wrong-shape-6x9",
        &my_files(six_by_nine(), 1.06, false, false),
        out,
    )?;
    render(
        "my-files-missing-spine-6x9",
        &my_files(six_by_nine(), 1.0, true, false),
        out,
    )?;
    render(
        "my-files-low-res-6x9",
        &my_files(six_by_nine(), 1.0, false, true),
        out,
    )?;

    let styles = [
        ("classic", TitleStyle::Classic),
        ("modern", TitleStyle::Modern),
        ("elegant", TitleStyle::Elegant),
    ];
    let trims = [("6x9", six_by_nine()), ("5x8", five_by_eight_short())];

    // Each title style, with dark artwork and with none, at both trims.
    for (trim_label, base) in &trims {
        for (style_label, style) in styles {
            for (art_label, art) in [("dark", Some(dark_artwork())), ("plain", None)] {
                render(
                    &format!("title-style-{style_label}-{art_label}-{trim_label}"),
                    &styled(base.clone(), style, art),
                    out,
                )?;
            }
        }
    }

    // Short and missing subtitles for every style and trim.
    for (trim_label, base) in &trims {
        for (style_label, style) in styles {
            render(
                &format!("subtitle-short-{style_label}-{trim_label}"),
                &short_subtitle(styled(base.clone(), style, None)),
                out,
            )?;
            render(
                &format!("subtitle-none-{style_label}-{trim_label}"),
                &no_subtitle(styled(base.clone(), style, None)),
                out,
            )?;
        }
    }

    // The very long title in each style and trim.
    for (trim_label, trim) in [("6x9", (6.0, 9.0)), ("5x8", (5.0, 8.0))] {
        for (style_label, style) in styles {
            render(
                &format!("title-long-{style_label}-{trim_label}"),
                &long_title_at(trim, style),
                out,
            )?;
        }
    }

    // A long subtitle that wraps to two balanced, upright lines.
    render(
        "subtitle-long-classic-6x9",
        &long_subtitle(styled(six_by_nine(), TitleStyle::Classic, None)),
        out,
    )?;
    render(
        "subtitle-long-elegant-6x9",
        &long_subtitle(styled(six_by_nine(), TitleStyle::Elegant, None)),
        out,
    )?;

    println!("wrote {}", out.display());
    Ok(())
}

/// Registers the app's bundled fonts so the examples use the real cover
/// families rather than Typst's fallback serif.
fn register_bundled_fonts() {
    let directory = Path::new("apps/nugget/assets/fonts");
    let mut fonts = Vec::new();
    if let Ok(entries) = std::fs::read_dir(directory) {
        for entry in entries.flatten() {
            let path = entry.path();
            if matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("ttf" | "otf")
            ) && let Ok(bytes) = std::fs::read(&path)
            {
                fonts.push(bytes);
            }
        }
    }
    if !fonts.is_empty() {
        nugget_export::register_fonts(fonts);
    }
}

fn style_font(style: TitleStyle) -> &'static str {
    match style {
        TitleStyle::Classic => "Source Serif 4",
        TitleStyle::Modern => "Source Sans 3",
        TitleStyle::Elegant => "Cormorant Garamond",
    }
}

fn styled(
    mut options: CoverOptions,
    style: TitleStyle,
    artwork: Option<CoverImage>,
) -> CoverOptions {
    options.title_style = style;
    options.title_font = style_font(style).into();
    if let Some(art) = artwork {
        options = with_artwork(options, art, true);
    }
    options
}

fn short_subtitle(mut options: CoverOptions) -> CoverOptions {
    options.subtitle = "A novella".into();
    options
}

fn no_subtitle(mut options: CoverOptions) -> CoverOptions {
    options.subtitle.clear();
    options
}

fn long_subtitle(mut options: CoverOptions) -> CoverOptions {
    options.subtitle =
        "A memoir of small rooms, long evenings, and the people who made them feel like home"
            .into();
    options
}

fn five_by_eight_short() -> CoverOptions {
    let mut options = six_by_nine();
    options.trim = (5.0, 8.0);
    options
}

fn long_title_at(trim: (f32, f32), style: TitleStyle) -> CoverOptions {
    let mut options = five_by_eight_long_title();
    options.trim = trim;
    options.title_style = style;
    options.title_font = style_font(style).into();
    options
}

/// Switches a designed cover to "use my own files" with three generated
/// placeholder panels. `front_shape` widens the front to exercise the crop,
/// `missing_spine` leaves the spine slot empty and `low_res` shrinks the
/// images to trigger the resolution warning.
fn my_files(
    mut options: CoverOptions,
    front_shape: f32,
    missing_spine: bool,
    low_res: bool,
) -> CoverOptions {
    options.my_files = true;
    let h_in = options.trim.1 + options.bleed * 2.0;
    let outer_w = options.trim.0 + options.bleed;
    let dpi = if low_res { 50.0 } else { 300.0 };
    let h_px = (h_in * dpi).round().max(1.0) as u32;
    let front_w = (outer_w * dpi * front_shape).round().max(1.0) as u32;
    let back_w = (outer_w * dpi).round().max(1.0) as u32;
    let spine_w = (options.spine * dpi).round().max(1.0) as u32;

    options.own_front = Some(own_art(
        "own-front.svg",
        front_w,
        h_px,
        "#2E4A3A",
        "#D9C7A8",
    ));
    options.own_back = Some(own_art("own-back.svg", back_w, h_px, "#1E2A4A", "#D9A441"));
    options.own_spine = if missing_spine {
        None
    } else {
        Some(own_art(
            "own-spine.svg",
            spine_w,
            h_px,
            "#8C3B2E",
            "#EDE7DA",
        ))
    };
    options
}

fn own_art(name: &str, width: u32, height: u32, base: &str, accent: &str) -> CoverImage {
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">
<rect width="{width}" height="{height}" fill="{base}"/>
<circle cx="{cx}" cy="{cy}" r="{r}" fill="{accent}" opacity="0.45"/>
<path d="M0 {y} Q {mid} {q} {width} {y} L{width} {height} L0 {height} Z" fill="#141414" opacity="0.28"/>
</svg>"##,
        cx = width / 3,
        cy = height / 4,
        r = width.min(height) / 3,
        y = height * 3 / 4,
        mid = width / 2,
        q = height * 3 / 5,
    );
    CoverImage {
        name: name.into(),
        bytes: svg.into_bytes(),
    }
}

fn base(
    trim: (f32, f32),
    pages: u32,
    paper: Paper,
    printer: Printer,
    title: &str,
    subtitle: &str,
    author: &str,
    title_size_pt: f32,
    text_color: u32,
    bg_color: u32,
) -> CoverOptions {
    let spec = printer_spec(printer);
    CoverOptions {
        trim,
        spine: spine_width_for(pages, paper, printer),
        bleed: spec.bleed,
        safe: spec.safe,
        pages,
        min_spine_pages: spec.min_spine_pages,
        spine_text_margin: spec.spine_text_margin,
        title: title.into(),
        subtitle: subtitle.into(),
        author: author.into(),
        title_font: "Literata".into(),
        body_font: "Literata".into(),
        title_style: TitleStyle::Classic,
        title_size_pt,
        title_top: true,
        title_center: false,
        author_top: false,
        keep_text_readable: false,
        title_color: text_color,
        author_color: text_color,
        text_color,
        bg_color,
        back_bg: bg_color,
        back_text: text_color,
        spine_bg: bg_color,
        spine_text: text_color,
        headline: String::new(),
        blurb: String::new(),
        author_bio: String::new(),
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

fn with_artwork(mut options: CoverOptions, artwork: CoverImage, ai: bool) -> CoverOptions {
    if let Some(analysis) = analyze_artwork(
        &artwork.bytes,
        options.trim,
        options.bleed,
        options.title_top,
        options.title_center,
        options.author_top,
    ) {
        options.title_color = contrast_text(analysis.title_luma);
        options.author_color = contrast_text(analysis.author_luma);
        let calm = calm_color(analysis.spine_edge, analysis.spine_edge_luma);
        options.back_bg = calm;
        options.spine_bg = calm;
        let text = contrast_text(luma_color(calm));
        options.back_text = text;
        options.spine_text = text;
    }
    options.artwork = Some(artwork);
    options.keep_text_readable = true;
    options.ai_generated = ai;
    options
}

fn contrast_text(luma: f32) -> u32 {
    if luma < 0.5 { 0xF7F2E7 } else { 0x2A2A2A }
}

fn luma_color(color: u32) -> f32 {
    let r = ((color >> 16) & 0xFF) as f32;
    let g = ((color >> 8) & 0xFF) as f32;
    let b = (color & 0xFF) as f32;
    (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0
}

fn calm_color(rgb: [u8; 3], luma: f32) -> u32 {
    let factor = if luma > 0.6 {
        0.9
    } else if luma < 0.4 {
        1.1
    } else {
        1.0
    };
    let channel = |value: u8| ((value as f32 * factor).clamp(0.0, 255.0)) as u32;
    (channel(rgb[0]) << 16) | (channel(rgb[1]) << 8) | channel(rgb[2])
}

/// A portrait dark sample (about 2:3, matching 6 x 9).
fn dark_artwork() -> CoverImage {
    CoverImage {
        name: "artwork.svg".into(),
        bytes: br##"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1536">
<defs>
  <linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#1E2A4A"/>
    <stop offset="1" stop-color="#8C3B2E"/>
  </linearGradient>
</defs>
<rect width="1024" height="1536" fill="url(#g)"/>
<circle cx="300" cy="420" r="260" fill="#D9A441" opacity="0.55"/>
<circle cx="740" cy="1120" r="360" fill="#EDE7DA" opacity="0.22"/>
<path d="M0 1180 Q 512 880 1024 1180 L1024 1536 L0 1536 Z" fill="#141414" opacity="0.35"/>
</svg>"##
            .to_vec(),
    }
}

/// A portrait light sample (about 2:3).
fn light_artwork() -> CoverImage {
    CoverImage {
        name: "artwork.svg".into(),
        bytes: br##"<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1536">
<defs>
  <linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#F7F0E4"/>
    <stop offset="1" stop-color="#E7D3B0"/>
  </linearGradient>
</defs>
<rect width="1024" height="1536" fill="url(#g)"/>
<circle cx="280" cy="380" r="240" fill="#D9A441" opacity="0.45"/>
<circle cx="760" cy="1080" r="330" fill="#8C3B2E" opacity="0.18"/>
<path d="M0 1180 Q 512 900 1024 1180 L1024 1536 L0 1536 Z" fill="#FFFFFF" opacity="0.25"/>
</svg>"##
            .to_vec(),
    }
}

/// An "uploaded" sample with a different aspect ratio (3:4), to exercise the
/// cover crop.
fn uploaded_artwork() -> CoverImage {
    CoverImage {
        name: "artwork.svg".into(),
        bytes: br##"<svg xmlns="http://www.w3.org/2000/svg" width="900" height="1200">
<rect width="900" height="1200" fill="#2E4A3A"/>
<circle cx="180" cy="260" r="240" fill="#D9C7A8" opacity="0.55"/>
<circle cx="700" cy="900" r="320" fill="#D9A441" opacity="0.30"/>
<path d="M0 950 L260 700 L460 900 L680 620 L900 860 L900 1200 L0 1200 Z" fill="#141414" opacity="0.35"/>
</svg>"##
            .to_vec(),
    }
}

fn six_by_nine() -> CoverOptions {
    let mut o = base(
        (6.0, 9.0),
        232,
        Paper::White,
        Printer::AmazonKdp,
        "How I met your mother",
        "A memoir of small rooms and long evenings",
        "Robin Scherbatsky",
        32.0,
        0xF7F2E7,
        0x1E2A4A,
    );
    o.headline = "The story of a friendship".into();
    o.blurb = "Some friendships begin by accident and then quietly organise your whole life. \
        This is the story of five people, one apartment, a blue French horn and the long, \
        crooked road that led them home. It is about the versions of ourselves we keep for \
        each other and the ones we finally learn to let go."
        .into();
    o.author_bio =
        "Robin Scherbatsky writes about friendship, cities and the stories we tell.".into();
    o.publisher = "Nugget Press".into();
    o
}

fn placeholder_preview() -> CoverOptions {
    let mut o = six_by_nine();
    o.headline.clear();
    o.blurb.clear();
    o.author_bio.clear();
    o.preview = true;
    o
}

fn five_by_eight_long_title() -> CoverOptions {
    let mut o = base(
        (5.0, 8.0),
        120,
        Paper::Cream,
        Printer::AmazonKdp,
        "The Extraordinary and Unforeseen Adventures of a Very Long Title Indeed",
        "A novella",
        "A. N. Author",
        40.0,
        0x2A2A2A,
        0xD9C7A8,
    );
    o.headline = "A story that refuses to be brief.".into();
    o.blurb = "When the town council announces a competition for the longest book title, \
        every writer in the valley sharpens a pencil. What follows is a gentle comedy of \
        ambition, stationery and the stories we tell to avoid writing the one that matters. \
        The narrator, who has never won anything, decides to enter anyway. Along the way \
        there are libraries, arguments about semicolons and a surprising number of cakes. \
        By the final chapter the competition has become something else entirely: a reason \
        for neighbours to talk, for old friends to return and for one very stubborn author \
        to finish what she started. It is a book about beginnings, endings and the strange \
        middle part where most of us actually live."
        .into();
    o.author_bio = "A. N. Author lives beside a very small library.".into();
    o.publisher = "Nugget Press".into();
    o
}

fn render(
    name: &str,
    options: &CoverOptions,
    out: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let (svg, _) = render_cover(options)?;
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default())?;
    let ppi = 130.0f32;
    let (wrap_w, wrap_h) = options.wrap_size();
    let px_w = (wrap_w * ppi).ceil() as u32;
    let px_h = (wrap_h * ppi).ceil() as u32;
    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(px_w, px_h).ok_or("could not allocate the cover bitmap")?;
    let scale = px_w as f32 / tree.size().width();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );

    let (trim_w, trim_h) = options.trim;
    let spine = options.spine;
    let bleed = options.bleed;
    let crops = [
        (
            "front",
            bleed + trim_w + spine,
            0.0,
            trim_w + bleed,
            trim_h + bleed * 2.0,
        ),
        ("back", 0.0, 0.0, trim_w + bleed, trim_h + bleed * 2.0),
        ("spine", bleed + trim_w, 0.0, spine, trim_h + bleed * 2.0),
        ("full-wrap", 0.0, 0.0, wrap_w, wrap_h),
    ];

    let src = pixmap.data();
    for (label, x, y, w, h) in crops {
        let x_px = ((x * ppi).round() as u32).min(px_w.saturating_sub(1));
        let y_px = ((y * ppi).round() as u32).min(px_h.saturating_sub(1));
        let cw = ((w * ppi).round() as u32).max(1).min(px_w - x_px);
        let ch = ((h * ppi).round() as u32).max(1).min(px_h - y_px);
        let mut rgba = vec![0u8; (cw * ch * 4) as usize];
        for row in 0..ch as usize {
            let start = ((y_px as usize + row) * px_w as usize + x_px as usize) * 4;
            let dest = row * cw as usize * 4;
            rgba[dest..dest + cw as usize * 4]
                .copy_from_slice(&src[start..start + cw as usize * 4]);
        }
        let image = image::RgbaImage::from_raw(cw, ch, rgba)
            .ok_or("could not build the cover crop bitmap")?;
        let path = out.join(format!("{name}-{label}.png"));
        image.save_with_format(&path, image::ImageFormat::Png)?;
        println!("{}", path.display());
    }
    Ok(())
}
