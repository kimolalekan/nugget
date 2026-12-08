//! Reusable visual pieces shared by the views.

use std::sync::Arc;

use gpui::{
    AnyElement, FontWeight, Hsla, Image, ImageFormat, IntoElement, ParentElement, SharedString,
    Styled, div, img, px, relative, rgb,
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

pub fn logo_mark(size: f32) -> AnyElement {
    // Render the mark as an image rather than a tinted icon so its facets keep
    // their gold colours in both appearances.
    img(Arc::new(Image::from_bytes(
        ImageFormat::Svg,
        include_bytes!("images/logos/nugget-mark.svg").to_vec(),
    )))
    .w(px(size))
    .h(px(size))
    .into_any_element()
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
