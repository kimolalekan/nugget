//! Average colour and brightness sampling for cover artwork.
//!
//! The cover studio uses this to choose automatic text colours and to tint the
//! back and spine from the artwork edge next to the spine.

use crate::cover::{AUTHOR_BASELINE_IN, CoverScale, TITLE_BOTTOM_IN, TITLE_TOP_IN};

/// The measured artwork behind the front text, plus the edge next to the spine.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ArtworkAnalysis {
    /// Average colour behind the title block, 0-255 per channel.
    pub title_color: [u8; 3],
    /// Average colour behind the author line.
    pub author_color: [u8; 3],
    /// Average colour of a thin strip along the artwork edge next to the spine.
    pub spine_edge: [u8; 3],
    /// Perceived brightness of the title region (0-1).
    pub title_luma: f32,
    /// Perceived brightness of the author region (0-1).
    pub author_luma: f32,
    /// Perceived brightness of the spine edge (0-1).
    pub spine_edge_luma: f32,
}

/// Reads the artwork and averages the regions that matter for cover text.
///
/// `trim_top` and `trim_center` select the title region; `author_top` selects
/// the author region. Returns `None` when the image cannot be decoded.
pub fn analyze_artwork(
    bytes: &[u8],
    trim: (f32, f32),
    bleed: f32,
    title_top: bool,
    title_center: bool,
    author_top: bool,
) -> Option<ArtworkAnalysis> {
    let (width, height, pixels) = decode(bytes)?;
    let scale = CoverScale::from_trim(trim);
    let art_w = trim.0 + bleed;
    let art_h = trim.1 + bleed * 2.0;
    let trim_x0 = bleed / art_w;
    let trim_x1 = (bleed + trim.0) / art_w;
    let trim_y0 = bleed / art_h;
    let trim_y1 = (bleed + trim.1) / art_h;
    let center = (trim_x0 + trim_x1) / 2.0;

    let half_w = (trim_x1 - trim_x0) * 0.38;
    let text_x = ((center - half_w).max(0.0), (center + half_w).min(1.0));
    let title_y = if title_center {
        (0.38, 0.62)
    } else if title_top {
        let top = (bleed + scale.vertical(TITLE_TOP_IN)) / art_h;
        (top, (top + 0.18).min(trim_y1))
    } else {
        let bottom = (bleed + trim.1 - scale.vertical(TITLE_BOTTOM_IN)) / art_h;
        ((bottom - 0.18).max(trim_y0), bottom)
    };
    let author_y = if author_top {
        let top = (bleed + scale.vertical(AUTHOR_BASELINE_IN)) / art_h;
        (top, (top + 0.06).min(trim_y1))
    } else {
        let bottom = (bleed + trim.1 - scale.vertical(AUTHOR_BASELINE_IN)) / art_h;
        ((bottom - 0.06).max(trim_y0), bottom)
    };

    let (title_color, title_luma) = sample(
        width,
        height,
        &pixels,
        art_w / art_h,
        text_x.0,
        text_x.1,
        title_y.0,
        title_y.1,
    );
    let (author_color, author_luma) = sample(
        width,
        height,
        &pixels,
        art_w / art_h,
        text_x.0,
        text_x.1,
        author_y.0,
        author_y.1,
    );
    // A thin strip along the left edge of the front artwork, next to the spine.
    let (spine_edge, spine_edge_luma) = sample(
        width,
        height,
        &pixels,
        art_w / art_h,
        0.0,
        0.012,
        0.15,
        0.85,
    );

    Some(ArtworkAnalysis {
        title_color,
        author_color,
        spine_edge,
        title_luma,
        author_luma,
        spine_edge_luma,
    })
}

fn decode(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let head = &bytes[..bytes.len().min(512)];
    if head.windows(4).any(|window| window == b"<svg") {
        return rasterize_svg(bytes);
    }
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    Some((width, height, image.into_raw()))
}

fn rasterize_svg(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let tree = resvg::usvg::Tree::from_data(bytes, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size();
    let scale = (640.0 / size.width()).max(0.1);
    let width = (size.width() * scale).ceil().max(1.0) as u32;
    let height = (size.height() * scale).ceil().max(1.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Some((width, height, pixmap.data().to_vec()))
}

#[allow(clippy::too_many_arguments)]
fn sample(
    width: u32,
    height: u32,
    pixels: &[u8],
    target_ratio: f32,
    fx0: f32,
    fx1: f32,
    fy0: f32,
    fy1: f32,
) -> ([u8; 3], f32) {
    let (visible_w, visible_h, offset_x, offset_y) = visible_region(width, height, target_ratio);
    let steps = 12;
    let mut sum = [0.0f32; 3];
    let mut count = 0.0f32;
    for iy in 0..steps {
        let fy = fy0 + (fy1 - fy0) * (iy as f32 + 0.5) / steps as f32;
        let y = (offset_y + fy * visible_h).clamp(0.0, height as f32 - 1.0) as usize;
        for ix in 0..steps {
            let fx = fx0 + (fx1 - fx0) * (ix as f32 + 0.5) / steps as f32;
            let x = (offset_x + fx * visible_w).clamp(0.0, width as f32 - 1.0) as usize;
            let index = (y * width as usize + x) * 4;
            sum[0] += pixels[index] as f32;
            sum[1] += pixels[index + 1] as f32;
            sum[2] += pixels[index + 2] as f32;
            count += 1.0;
        }
    }
    if count == 0.0 {
        return ([0, 0, 0], 0.0);
    }
    let average = [sum[0] / count, sum[1] / count, sum[2] / count];
    let color = [
        average[0].round() as u8,
        average[1].round() as u8,
        average[2].round() as u8,
    ];
    (color, luminance(average))
}

/// The visible part of the source after cover-fitting it to the artwork box.
fn visible_region(width: u32, height: u32, target_ratio: f32) -> (f32, f32, f32, f32) {
    let source_w = width as f32;
    let source_h = height as f32;
    if source_w / source_h > target_ratio {
        let visible_h = source_h;
        let visible_w = visible_h * target_ratio;
        (visible_w, visible_h, (source_w - visible_w) / 2.0, 0.0)
    } else {
        let visible_w = source_w;
        let visible_h = visible_w / target_ratio;
        (visible_w, visible_h, 0.0, (source_h - visible_h) / 2.0)
    }
}

fn luminance(rgb: [f32; 3]) -> f32 {
    (0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]) / 255.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_cover_fit_regions() {
        // 2 x 2 image: left half dark, right half light.
        let pixels = vec![
            0, 0, 0, 255, 240, 240, 240, 255, 0, 0, 0, 255, 240, 240, 240, 255,
        ];
        let (color, luma) = sample(2, 2, &pixels, 1.0, 0.0, 0.5, 0.0, 1.0);
        assert!(luma < 0.1, "left should be dark: {color:?} {luma}");
        let (color, luma) = sample(2, 2, &pixels, 1.0, 0.5, 1.0, 0.0, 1.0);
        assert!(luma > 0.9, "right should be light: {color:?} {luma}");
    }
}
