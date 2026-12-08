//! Reusable visual pieces shared by the views.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Bounds, FontWeight, Hsla, Image, ImageFormat, IntoElement, LineJoin, ParentElement,
    PathBuilder, PathStyle, Pixels, SharedString, StrokeOptions, Styled, Window, canvas, div, img,
    point, px, relative, rgb,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;

use crate::theme::AppTheme;

pub fn icon(name: IconName, size: f32, color: Hsla) -> Icon {
    Icon::new(name).w(px(size)).h(px(size)).text_color(color)
}

/// Leading space reserved for the macOS window controls in a custom titlebar.
#[cfg(target_os = "macos")]
pub const TOP_BAR_INSET: f32 = 84.0;
#[cfg(not(target_os = "macos"))]
pub const TOP_BAR_INSET: f32 = 16.0;

/// The Welcome screen's mark. It assembles once when the app opens on the
/// Welcome screen, then stays still. Other screens do not animate the logo.
pub fn animated_logo_mark(
    size: f32,
    dark: bool,
    started: Option<Instant>,
    reduce_motion: bool,
) -> AnyElement {
    let duration = if reduce_motion {
        Duration::from_millis(400)
    } else {
        Duration::from_millis(1300)
    };
    let elapsed = started.map(|start| start.elapsed()).unwrap_or(duration);
    let progress = (elapsed.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0);
    let done = started.is_none() || elapsed >= duration;
    canvas(
        move |bounds: Bounds<Pixels>, _, _| bounds,
        move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
            paint_logo_mark(bounds, size, dark, progress, reduce_motion, window);
            if !done {
                // Keep the Welcome view drawing until the one-shot finishes.
                window.request_animation_frame();
            }
        },
    )
    .w(px(size))
    .h(px(size))
    .into_any_element()
}

const LIGHT_FACETS: [u32; 6] = [0xF2C462, 0xE3A93A, 0xC08A1E, 0x9E6B16, 0xB47D1C, 0xD99B2E];
const DARK_FACETS: [u32; 6] = [0xF6D27E, 0xEBB64A, 0xD49A2A, 0xB07A1C, 0xC38A22, 0xE3A93A];

const GEM_CENTRE: (f32, f32) = (52.0, 46.0);
const GEM_FACETS: [[(f32, f32); 3]; 6] = [
    [(52.0, 46.0), (30.0, 12.0), (68.0, 10.0)],
    [(52.0, 46.0), (68.0, 10.0), (90.0, 40.0)],
    [(52.0, 46.0), (90.0, 40.0), (78.0, 82.0)],
    [(52.0, 46.0), (78.0, 82.0), (36.0, 90.0)],
    [(52.0, 46.0), (36.0, 90.0), (10.0, 56.0)],
    [(52.0, 46.0), (10.0, 56.0), (30.0, 12.0)],
];
const GEM_OUTLINE: [(f32, f32); 6] = [
    (30.0, 12.0),
    (68.0, 10.0),
    (90.0, 40.0),
    (78.0, 82.0),
    (36.0, 90.0),
    (10.0, 56.0),
];

fn paint_logo_mark(
    bounds: Bounds<Pixels>,
    size: f32,
    dark: bool,
    progress: f32,
    reduce_motion: bool,
    window: &mut Window,
) {
    let colours = if dark { DARK_FACETS } else { LIGHT_FACETS };
    if reduce_motion {
        let opacity = ease(0.25, 0.1, 0.25, 1.0, progress);
        for (facet, colour) in GEM_FACETS.iter().zip(colours) {
            paint_facet(bounds, size, facet, colour, 1.0, 0.0, opacity, 1.0, window);
        }
        return;
    }

    let seconds = progress * 1.3;
    let lift = lift_scale(seconds);
    for (index, (facet, colour)) in GEM_FACETS.iter().zip(colours).enumerate() {
        let local = ((seconds - index as f32 * 0.06) / 0.55).clamp(0.0, 1.0);
        let eased = ease(0.2, 0.9, 0.3, 1.12, local);
        let scale = 0.3 + 0.7 * eased;
        let angle = (-30.0_f32).to_radians() * (1.0 - eased);
        let opacity = eased.clamp(0.0, 1.0);
        paint_facet(
            bounds, size, facet, colour, scale, angle, opacity, lift, window,
        );
    }

    if seconds > 0.8 {
        let local = ((seconds - 0.8) / 0.5).clamp(0.0, 1.0);
        let eased = ease(0.0, 0.0, 0.58, 1.0, local);
        paint_glint(bounds, size, eased, lift, window);
    }
}

fn lift_scale(seconds: f32) -> f32 {
    let t = ((seconds - 0.8) / 0.4).clamp(0.0, 1.0);
    let peak = 0.45;
    let amount = if t < peak {
        ease(0.0, 0.0, 0.58, 1.0, t / peak)
    } else {
        1.0 - ease(0.0, 0.0, 0.58, 1.0, (t - peak) / (1.0 - peak))
    };
    1.0 + 0.04 * amount
}

fn paint_facet(
    bounds: Bounds<Pixels>,
    size: f32,
    facet: &[(f32, f32); 3],
    colour: u32,
    scale: f32,
    angle: f32,
    opacity: f32,
    lift: f32,
    window: &mut Window,
) {
    if opacity <= 0.001 {
        return;
    }
    let points: Vec<(f32, f32)> = facet
        .iter()
        .map(|&point| {
            let point = scale_around(point, GEM_CENTRE, scale);
            let point = rotate_around(point, GEM_CENTRE, angle);
            let point = scale_around(point, GEM_CENTRE, lift);
            screen_point(bounds, size, point)
        })
        .collect();
    let stroke = 0.6 * 5.6 * size / 512.0;
    paint_polygon(window, &points, rgb(colour).into(), opacity, Some(stroke));
}

fn paint_glint(bounds: Bounds<Pixels>, size: f32, progress: f32, lift: f32, window: &mut Window) {
    const SLICES: usize = 24;
    const BAND_WIDTH: f32 = 28.0;
    let left = 10.0 - 60.0 + 160.0 * progress;
    let angle = 20.0_f32.to_radians();
    let pale_cream: Hsla = rgb(0xFFF8E6).into();
    for slice in 0..SLICES {
        let u0 = slice as f32 / SLICES as f32;
        let u1 = (slice + 1) as f32 / SLICES as f32;
        let band = [
            (left + BAND_WIDTH * u0, -40.0),
            (left + BAND_WIDTH * u1, -40.0),
            (left + BAND_WIDTH * u1, 140.0),
            (left + BAND_WIDTH * u0, 140.0),
        ]
        .map(|point| rotate_around(point, GEM_CENTRE, angle));
        let piece = clip_convex(&band, &GEM_OUTLINE);
        if piece.len() < 3 {
            continue;
        }
        let centre = (u0 + u1) / 2.0;
        let alpha = 0.8 * (1.0 - (2.0 * centre - 1.0).abs());
        if alpha <= 0.001 {
            continue;
        }
        let points: Vec<(f32, f32)> = piece
            .into_iter()
            .map(|point| {
                let point = scale_around(point, GEM_CENTRE, lift);
                screen_point(bounds, size, point)
            })
            .collect();
        paint_polygon(window, &points, pale_cream, alpha, None);
    }
}

fn paint_polygon(
    window: &mut Window,
    points: &[(f32, f32)],
    colour: Hsla,
    opacity: f32,
    stroke: Option<f32>,
) {
    if points.len() < 3 {
        return;
    }
    let mut fill = PathBuilder::fill();
    move_to(&mut fill, points[0]);
    for vertex in &points[1..] {
        fill.line_to(point(px(vertex.0), px(vertex.1)));
    }
    fill.close();
    if let Ok(path) = fill.build() {
        window.paint_path(path, colour.opacity(opacity));
    }

    if let Some(width) = stroke {
        let mut outline = PathBuilder::fill().with_style(PathStyle::Stroke(StrokeOptions {
            line_width: width,
            line_join: LineJoin::Round,
            ..Default::default()
        }));
        move_to(&mut outline, points[0]);
        for vertex in &points[1..] {
            outline.line_to(point(px(vertex.0), px(vertex.1)));
        }
        outline.close();
        if let Ok(path) = outline.build() {
            window.paint_path(path, colour.opacity(opacity));
        }
    }
}

fn move_to(builder: &mut PathBuilder, point: (f32, f32)) {
    builder.move_to(gpui::point(px(point.0), px(point.1)));
}

fn screen_point(bounds: Bounds<Pixels>, size: f32, point: (f32, f32)) -> (f32, f32) {
    let scale = size / 512.0;
    (
        f32::from(bounds.origin.x) + (5.6 * point.0 - 24.0) * scale,
        f32::from(bounds.origin.y) + (5.6 * point.1 - 24.0) * scale,
    )
}

fn scale_around(point: (f32, f32), centre: (f32, f32), scale: f32) -> (f32, f32) {
    (
        centre.0 + (point.0 - centre.0) * scale,
        centre.1 + (point.1 - centre.1) * scale,
    )
}

fn rotate_around(point: (f32, f32), centre: (f32, f32), angle: f32) -> (f32, f32) {
    let (sin, cos) = angle.sin_cos();
    let x = point.0 - centre.0;
    let y = point.1 - centre.1;
    (centre.0 + x * cos - y * sin, centre.1 + x * sin + y * cos)
}

fn clip_convex(subject: &[(f32, f32)], clip: &[(f32, f32)]) -> Vec<(f32, f32)> {
    if subject.len() < 3 || clip.len() < 3 {
        return Vec::new();
    }
    let centroid = (
        clip.iter().map(|point| point.0).sum::<f32>() / clip.len() as f32,
        clip.iter().map(|point| point.1).sum::<f32>() / clip.len() as f32,
    );
    let mut output = subject.to_vec();
    for index in 0..clip.len() {
        let a = clip[index];
        let b = clip[(index + 1) % clip.len()];
        let input = std::mem::take(&mut output);
        if input.is_empty() {
            break;
        }
        let mut previous = *input.last().unwrap();
        for current in input {
            let previous_inside = inside_edge(previous, a, b, centroid);
            let current_inside = inside_edge(current, a, b, centroid);
            if current_inside {
                if !previous_inside
                    && let Some(intersection) = line_intersection(previous, current, a, b)
                {
                    output.push(intersection);
                }
                output.push(current);
            } else if previous_inside
                && let Some(intersection) = line_intersection(previous, current, a, b)
            {
                output.push(intersection);
            }
            previous = current;
        }
    }
    output
}

fn inside_edge(point: (f32, f32), a: (f32, f32), b: (f32, f32), centroid: (f32, f32)) -> bool {
    let edge = (b.0 - a.0, b.1 - a.1);
    let to_point = (point.0 - a.0, point.1 - a.1);
    let to_centroid = (centroid.0 - a.0, centroid.1 - a.1);
    cross(edge, to_point) * cross(edge, to_centroid) >= 0.0
}

fn line_intersection(
    p: (f32, f32),
    q: (f32, f32),
    a: (f32, f32),
    b: (f32, f32),
) -> Option<(f32, f32)> {
    let r = (q.0 - p.0, q.1 - p.1);
    let s = (b.0 - a.0, b.1 - a.1);
    let denominator = cross(r, s);
    if denominator.abs() < 1e-6 {
        return None;
    }
    let t = cross((a.0 - p.0, a.1 - p.1), s) / denominator;
    Some((p.0 + t * r.0, p.1 + t * r.1))
}

fn cross(a: (f32, f32), b: (f32, f32)) -> f32 {
    a.0 * b.1 - a.1 * b.0
}

/// Solves a CSS cubic-bezier easing curve for a normalized time.
fn ease(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let mut t = x;
    for _ in 0..8 {
        let difference = bezier_value(x1, x2, t) - x;
        if difference.abs() < 1e-5 {
            break;
        }
        let derivative = bezier_derivative(x1, x2, t);
        if derivative.abs() < 1e-6 {
            break;
        }
        t = (t - difference / derivative).clamp(0.0, 1.0);
    }
    bezier_value(y1, y2, t)
}

fn bezier_value(a: f32, b: f32, t: f32) -> f32 {
    let inverse = 1.0 - t;
    3.0 * inverse * inverse * t * a + 3.0 * inverse * t * t * b + t * t * t
}

fn bezier_derivative(a: f32, b: f32, t: f32) -> f32 {
    let inverse = 1.0 - t;
    3.0 * inverse * inverse * a + 6.0 * inverse * t * (b - a) + 3.0 * t * t * (1.0 - b)
}

fn brand_bytes(name: &str) -> Option<&'static [u8]> {
    match name {
        "claude" => Some(include_bytes!("images/claude.svg")),
        "openai" | "openai_images" => Some(include_bytes!("images/openai.svg")),
        "deepseek" => Some(include_bytes!("images/deepseek.svg")),
        "gemini" | "gemini_voice" => Some(include_bytes!("images/gemini.svg")),
        "mistral" => Some(include_bytes!("images/mistral.svg")),
        "flux" => Some(include_bytes!("images/flux.svg")),
        "elevenlabs" => Some(include_bytes!("images/elevenlabs.svg")),
        "apple" => Some(include_bytes!("images/apple.svg")),
        "google-drive" => Some(include_bytes!("images/google-drive.svg")),
        _ => None,
    }
}

#[cfg(test)]
mod logo_tests {
    use super::{GEM_OUTLINE, clip_convex, ease, lift_scale};

    #[test]
    fn easing_hits_both_ends() {
        assert!((ease(0.2, 0.9, 0.3, 1.12, 0.0) - 0.0).abs() < 1e-4);
        assert!((ease(0.2, 0.9, 0.3, 1.12, 1.0) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn the_gem_lifts_and_settles() {
        assert!((lift_scale(0.8) - 1.0).abs() < 1e-4);
        assert!((lift_scale(0.98) - 1.04).abs() < 1e-4);
        assert!((lift_scale(1.2) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn the_glint_is_clipped_to_the_gem() {
        let everything = [
            (-100.0, -100.0),
            (200.0, -100.0),
            (200.0, 200.0),
            (-100.0, 200.0),
        ];
        assert_eq!(
            clip_convex(&everything, &GEM_OUTLINE).len(),
            GEM_OUTLINE.len()
        );

        let left_of_gem = [
            (-100.0, -40.0),
            (-60.0, -40.0),
            (-60.0, 140.0),
            (-100.0, 140.0),
        ];
        assert!(clip_convex(&left_of_gem, &GEM_OUTLINE).is_empty());
    }
}

/// A brand SVG (Apple, Google Drive, ...) at a fixed size.
pub fn brand_image(name: &str, size: f32) -> AnyElement {
    match brand_bytes(name) {
        Some(bytes) => img(Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            bytes.to_vec(),
        )))
        .w(px(size))
        .h(px(size))
        .into_any_element(),
        None => div().w(px(size)).h(px(size)).into_any_element(),
    }
}

/// The tinted square and mark used in provider cards.
pub fn provider_badge(provider_id: &str, size: f32, theme: AppTheme) -> AnyElement {
    let (background, letter) = match provider_id {
        "claude" => (rgb(0xF4E9D9).into(), "C"),
        "openai" | "openai_images" => (rgb(0xDDEFE5).into(), "O"),
        "deepseek" => (rgb(0xDCE6F6).into(), "D"),
        "gemini" | "gemini_voice" => (rgb(0xE6E8F0).into(), "G"),
        "mistral" => (rgb(0xF8E4D3).into(), "M"),
        "flux" => (rgb(0xE9E3F7).into(), "F"),
        "elevenlabs" => (rgb(0xECECEC).into(), "E"),
        _ => (theme.elevated_bg, "?"),
    };

    let tile = div()
        .w(px(size))
        .h(px(size))
        .rounded(px(size * 0.24))
        .bg(background)
        .flex()
        .items_center()
        .justify_center();

    match brand_bytes(provider_id) {
        Some(bytes) => tile.child(
            img(Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                bytes.to_vec(),
            )))
            .w(px(size * 0.52))
            .h(px(size * 0.52)),
        ),
        None => tile.child(
            div()
                .font_family(theme.display_font())
                .text_size(px(size * 0.42))
                .text_color(theme.text)
                .child(letter),
        ),
    }
    .into_any_element()
}

pub fn pill(text: impl Into<SharedString>, bg: Hsla, fg: Hsla) -> AnyElement {
    div()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(999.))
        .bg(bg)
        .text_color(fg)
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
        .into_any_element()
}

pub fn section_label(text: impl Into<SharedString>, color: Hsla) -> AnyElement {
    div()
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(text.into())
        .into_any_element()
}

pub fn status_dot(color: Hsla) -> AnyElement {
    div()
        .w(px(6.))
        .h(px(6.))
        .rounded(px(3.))
        .bg(color)
        .into_any_element()
}

pub fn progress_bar(fraction: f32, track: Hsla, fill: Hsla) -> AnyElement {
    div()
        .w_full()
        .h(px(4.))
        .rounded(px(2.))
        .bg(track)
        .overflow_hidden()
        .child(
            div()
                .w(relative(fraction.clamp(0.0, 1.0)))
                .h_full()
                .rounded(px(2.))
                .bg(fill),
        )
        .into_any_element()
}
