//! The cover studio: artwork on the left, one live Typst wrap in the centre,
//! and the settings for the selected face on the right.
//!
//! Every view is a crop of the same Typst render, so Front, Spine, Back and
//! Full wrap match the exported PDF exactly. Guides are a GPUI overlay using
//! the selected printer's bleed and safe values.

use std::rc::Rc;

use gpui::{
    AnyElement, Context, Div, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, StatefulInteractiveElement, Styled, StyledImage, Window, div, img, px, rgb,
    rgba,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::IndexPath;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::select::Select;
use gpui_kit::component::tooltip::Tooltip;
use nugget_ai::ProviderKind;
use nugget_export::{
    BARCODE_HEIGHT_INCHES, BARCODE_INSET_INCHES, BARCODE_WIDTH_INCHES, GUIDE_BARCODE_OPACITY,
    GUIDE_BLEED_OPACITY, GUIDE_FOLD_OPACITY, GUIDE_LINE_WIDTH, GUIDE_SAFE_OPACITY,
    GUIDE_TRIM_OPACITY, TITLE_SIZES_PT, TitleStyle, printer_spec,
};

use crate::OpenKeys;
use crate::app::{CheckState, CoverCheck, NuggetApp};
use crate::components::{TOP_BAR_INSET, icon};
use crate::cover::{
    AuthorPosition, BarcodeChoice, COVER_COLORS, CoverArt, CoverMode, CoverStyle, CoverView,
    PaperStock, Printer, SpineDirection, TEXT_COLORS, TitlePosition,
};
use crate::settings::TITLE_FONTS;
use crate::theme::AppTheme;

pub fn render(
    app: &mut NuggetApp,
    _window: &mut Window,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let theme = app.theme;
    app.sync_cover_preview(cx);
    let Some(project) = app.project.as_ref() else {
        return div().into_any_element();
    };
    let title = project.book.title.clone();

    let top = top_bar(theme, &title, cx);
    let left = left_panel(app, theme, cx);
    let center = center_panel(app, theme, cx);
    let right = right_panel(app, theme, cx);

    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(theme.page_bg)
        .text_color(theme.text)
        .font_family(theme.ui_font())
        .child(top)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(left)
                .child(center)
                .child(right),
        )
        .into_any_element()
}

fn top_bar(theme: AppTheme, title: &str, cx: &mut Context<NuggetApp>) -> AnyElement {
    div()
        .h(px(52.))
        .flex()
        .items_center()
        .justify_between()
        .pl(px(TOP_BAR_INSET))
        .pr(px(14.))
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.chrome_bg)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Cover studio"),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.text_faint)
                        .child(title.to_string()),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .id("cover-back")
                        .text_size(px(12.5))
                        .text_color(theme.accent)
                        .cursor_pointer()
                        .hover(|this| this.text_color(theme.link))
                        .on_click(cx.listener(|app, _, window, cx| app.back_to_writing(window, cx)))
                        .child("Back to writing"),
                )
                .child(
                    div()
                        .id("cover-settings")
                        .w(px(26.))
                        .h(px(26.))
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|this| this.bg(theme.hover_bg))
                        .tooltip(|window, cx| Tooltip::new("Settings").build(window, cx))
                        .on_click(cx.listener(|app, _, window, cx| {
                            app.open_settings(&OpenKeys, window, cx);
                        }))
                        .child(icon(IconName::Settings, 14., theme.text_muted)),
                ),
        )
        .into_any_element()
}

// ------------------------------------------------------------------ artwork

fn left_panel(app: &mut NuggetApp, theme: AppTheme, cx: &mut Context<NuggetApp>) -> AnyElement {
    let has_image_provider = app
        .ai_config
        .providers
        .values()
        .any(|provider| matches!(provider.kind, ProviderKind::OpenAiImages));
    let writing = app.cover_writing_available(cx);
    let count = app.cover_design.variations.clamp(1, 4) as usize;

    let mut panel = div()
        .id("cover-left")
        .w(px(300.))
        .h_full()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(16.))
        .bg(theme.panel_bg)
        .border_r_1()
        .border_color(theme.border)
        .overflow_y_scroll()
        .child(section_heading("Artwork", theme));

    let mode_labels: Vec<&'static str> = CoverMode::ALL.iter().map(|mode| mode.label()).collect();
    let mode_index = if matches!(app.cover_design.mode, CoverMode::MyFiles) {
        1
    } else {
        0
    };
    panel = panel.child(segmented(
        "cover-mode",
        &mode_labels,
        mode_index,
        true,
        None,
        theme,
        cx,
        Rc::new(|app, index, _| app.cover_design.mode = CoverMode::ALL[index]),
    ));

    if matches!(app.cover_design.mode, CoverMode::MyFiles) {
        return my_files_panel(panel, app, theme, cx);
    }

    panel = panel.child(field_label("Prompt", theme)).child(
        div()
            .w_full()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.field_bg)
            .p(px(8.))
            .child(
                Textarea::new(&app.cover_prompt)
                    .appearance(false)
                    .bordered(false)
                    .w_full()
                    .text_size(px(12.5)),
            ),
    );

    // Suggested prompts from the writing model.
    if !app.cover_prompt_suggestions.is_empty() {
        let mut list = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(4.))
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.elevated_bg);
        for (index, suggestion) in app.cover_prompt_suggestions.iter().enumerate() {
            let suggestion = suggestion.clone();
            let for_child = suggestion.clone();
            list = list.child(
                div()
                    .id(("cover-prompt-suggestion", index))
                    .px(px(7.))
                    .py(px(5.))
                    .rounded(px(5.))
                    .text_size(px(11.5))
                    .line_height(px(15.))
                    .text_color(theme.text)
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.hover_bg))
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.cover_design.prompt = suggestion.clone();
                        app.cover_prompt.update(cx, |state, cx| {
                            state.set_value(suggestion.clone(), window, cx)
                        });
                        app.cover_prompt_suggestions.clear();
                        cx.notify();
                    }))
                    .child(for_child),
            );
        }
        panel = panel.child(list);
    }

    panel = panel.child(ai_link(
        "cover-suggest",
        if app.cover_prompt_running {
            "Suggesting prompts…"
        } else {
            "Suggest prompts from the book's themes"
        },
        IconName::Sparkles,
        writing && !app.cover_prompt_running,
        "Add an AI provider in Settings",
        theme,
        cx,
        |app, window, cx| app.suggest_cover_prompt(window, cx),
    ));
    if !app.cover_prompt_status.is_empty() {
        panel = panel.child(action_status(&app.cover_prompt_status, theme));
    }
    panel = panel.child(field_label("Image model", theme));

    if has_image_provider {
        panel = panel.child(
            div().w_full().h(px(34.)).child(
                Select::new(&app.cover_model_select)
                    .w_full()
                    .search_placeholder("Search models"),
            ),
        );
    } else {
        panel = panel.child(
            div()
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(theme.text_muted)
                .child("No image provider yet. Add one in AI Providers to generate artwork."),
        );
    }

    panel = panel.child(field_label("Style", theme)).child({
        let mut row = div().flex().flex_wrap().gap(px(6.));
        for style in CoverStyle::ALL {
            row = row.child(style_chip(
                style,
                app.cover_design.style == style,
                theme,
                cx,
            ));
        }
        row
    });

    panel = panel.child(field_label("Variations", theme));
    let variation_labels = ["1", "2", "4"];
    let variation_index = match app.cover_design.variations {
        1 => 0,
        2 => 1,
        _ => 2,
    };
    panel = panel.child(segmented(
        "cover-variations",
        &variation_labels,
        variation_index,
        true,
        None,
        theme,
        cx,
        Rc::new(|app, index, _| app.cover_design.variations = [1, 2, 4][index]),
    ));

    panel = panel.child(
        div()
            .id("cover-generate")
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .py(px(9.))
            .rounded(px(8.))
            .bg(theme.primary_bg)
            .text_color(theme.primary_text)
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .on_click(cx.listener(|app, _, _, cx| app.generate_cover_variations(cx)))
            .child(icon(
                if app.cover_generating {
                    IconName::LoaderCircle
                } else {
                    IconName::WandSparkles
                },
                14.,
                theme.primary_text,
            ))
            .child(if app.cover_generating {
                "Generating…".to_string()
            } else {
                format!(
                    "Generate {count} variation{}",
                    if count == 1 { "" } else { "s" }
                )
            }),
    );

    panel = panel.child(
        div()
            .id("cover-upload")
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .py(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.card_bg)
            .text_size(px(12.5))
            .text_color(theme.text)
            .cursor_pointer()
            .hover(|this| this.bg(theme.hover_bg))
            .on_click(cx.listener(|app, _, window, cx| app.upload_cover_image(window, cx)))
            .child(icon(IconName::Upload, 14., theme.text))
            .child("Upload image"),
    );

    // Thumbnails live in the Artwork panel so they are visible in every view.
    if !app.cover_variations.is_empty() {
        let mut row = div().flex().flex_wrap().items_center().gap(px(6.));
        for (index, entry) in app.cover_variations.iter().enumerate() {
            let selected = index == app.cover_selected;
            row = row.child(
                div()
                    .id(("cover-thumb", index))
                    .w(px(52.))
                    .h(px(76.))
                    .rounded(px(3.))
                    .overflow_hidden()
                    .border_2()
                    .border_color(if selected { theme.accent } else { theme.border })
                    .cursor_pointer()
                    .on_click(
                        cx.listener(move |app, _, _, cx| app.select_cover_variation(index, cx)),
                    )
                    .child(
                        img(entry.art.image.clone())
                            .w_full()
                            .h_full()
                            .object_fit(ObjectFit::Cover),
                    ),
            );
        }
        panel = panel.child(row);
        if !app.cover_history.is_empty() {
            let label = if app.cover_show_history {
                "Latest"
            } else {
                "History"
            };
            panel = panel.child(
                div()
                    .id("cover-history")
                    .text_size(px(11.))
                    .text_color(theme.accent)
                    .cursor_pointer()
                    .hover(|this| this.text_color(theme.link))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.cover_show_history = !app.cover_show_history;
                        app.cover_variations = if app.cover_show_history {
                            app.cover_history.clone()
                        } else {
                            app.cover_latest.clone()
                        };
                        cx.notify();
                    }))
                    .child(label),
            );
        }
    }

    if !app.cover_status.is_empty() {
        panel = panel.child(
            div()
                .text_size(px(11.))
                .line_height(px(16.))
                .text_color(theme.text_muted)
                .child(app.cover_status.clone()),
        );
    }
    if app.cover_art_ai {
        panel = panel.child(
            div()
                .text_size(px(11.))
                .text_color(theme.text_muted)
                .child("Marked as AI-generated"),
        );
    }

    panel.into_any_element()
}

// ------------------------------------------------------------ my own files

fn my_files_panel(
    mut panel: gpui::Stateful<Div>,
    app: &mut NuggetApp,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let Some(project) = app.project.as_ref() else {
        return panel.into_any_element();
    };
    let (trim_w, trim_h) = project.template.export.trim_inches();
    let spec = printer_spec(app.cover_design.printer.export_printer());
    let bleed = spec.bleed;
    let spine = app.cover_spine_width();
    let outer_w = trim_w + bleed;
    let full_h = trim_h + bleed * 2.0;

    panel = panel.child(
        div()
            .text_size(px(11.5))
            .line_height(px(16.))
            .text_color(theme.text_muted)
            .child(
                "Upload front, spine and back at the sizes below. Nugget joins them into the print wrap; the barcode is shown only as a guide.",
            ),
    );

    let parts: [(usize, &str, Option<&CoverArt>, f32, f32); 3] = [
        (0, "Front", app.cover_own_front.as_ref(), outer_w, full_h),
        (1, "Spine", app.cover_own_spine.as_ref(), spine, full_h),
        (2, "Back", app.cover_own_back.as_ref(), outer_w, full_h),
    ];
    for (part, label, art, width, height) in parts {
        panel = panel.child(own_slot(
            part,
            label,
            art,
            own_size_hint(label, width, height),
            theme,
            cx,
        ));
    }

    panel.child(div().flex_1()).into_any_element()
}

fn own_slot(
    part: usize,
    label: &'static str,
    art: Option<&CoverArt>,
    hint: String,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let mut thumb = div()
        .w(px(54.))
        .h(px(76.))
        .flex_shrink_0()
        .rounded(px(4.))
        .overflow_hidden()
        .border_1()
        .border_color(theme.border)
        .bg(theme.elevated_bg);
    thumb = match art {
        Some(art) => thumb.child(
            img(art.image.clone())
                .w_full()
                .h_full()
                .object_fit(ObjectFit::Cover),
        ),
        None => thumb
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(9.5))
            .text_color(theme.text_faint)
            .child("No image"),
    };

    let mut actions = div().flex().items_center().gap(px(8.));
    let ids = [
        (
            "cover-own-front-add",
            "cover-own-front-replace",
            "cover-own-front-remove",
        ),
        (
            "cover-own-spine-add",
            "cover-own-spine-replace",
            "cover-own-spine-remove",
        ),
        (
            "cover-own-back-add",
            "cover-own-back-replace",
            "cover-own-back-remove",
        ),
    ][part];
    if art.is_some() {
        actions = actions
            .child(popover_button(
                ids.1,
                "Replace",
                theme,
                cx,
                move |app, window, cx| app.upload_cover_own(part, window, cx),
            ))
            .child(popover_button(
                ids.2,
                "Remove",
                theme,
                cx,
                move |app, _, cx| app.remove_cover_own(part, cx),
            ));
    } else {
        actions = actions.child(popover_button(
            ids.0,
            "Upload",
            theme,
            cx,
            move |app, window, cx| app.upload_cover_own(part, window, cx),
        ));
    }

    div()
        .flex()
        .items_start()
        .gap(px(10.))
        .child(thumb)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .line_height(px(14.))
                        .text_color(theme.text_muted)
                        .child(hint),
                )
                .child(actions),
        )
        .into_any_element()
}

fn own_size_hint(label: &str, width: f32, height: f32) -> String {
    format!(
        "{label}: {} × {} px ({} × {} in)",
        group_thousands((width * 300.0).round() as u32),
        group_thousands((height * 300.0).round() as u32),
        inches_short(width),
        inches_short(height),
    )
}

fn inches_short(value: f32) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn group_thousands(value: u32) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

// ------------------------------------------------------------------ preview

struct Crop {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

fn crop_for(view: CoverView, trim_w: f32, trim_h: f32, spine: f32, bleed: f32) -> Crop {
    match view {
        CoverView::Front => Crop {
            x: bleed + trim_w + spine,
            y: 0.0,
            w: trim_w + bleed,
            h: trim_h + bleed * 2.0,
        },
        CoverView::Back => Crop {
            x: 0.0,
            y: 0.0,
            w: trim_w + bleed,
            h: trim_h + bleed * 2.0,
        },
        CoverView::Spine => Crop {
            x: bleed + trim_w,
            y: 0.0,
            w: spine,
            h: trim_h + bleed * 2.0,
        },
        CoverView::FullWrap => Crop {
            x: 0.0,
            y: 0.0,
            w: trim_w * 2.0 + spine + bleed * 2.0,
            h: trim_h + bleed * 2.0,
        },
    }
}

fn center_panel(app: &mut NuggetApp, theme: AppTheme, cx: &mut Context<NuggetApp>) -> AnyElement {
    let tabs = view_switcher(app, theme, cx);
    let preview = preview_panel(app, theme);
    div()
        .id("cover-center")
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_y_scroll()
        .flex()
        .justify_center()
        .items_start()
        .bg(theme.page_bg)
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.))
                .p(px(20.))
                .child(tabs)
                .child(preview),
        )
        .into_any_element()
}

fn view_switcher(app: &mut NuggetApp, theme: AppTheme, cx: &mut Context<NuggetApp>) -> AnyElement {
    let mut tabs = div()
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(3.))
        .rounded(px(9.))
        .bg(theme.elevated_bg);
    for (index, view) in CoverView::ALL.iter().enumerate() {
        let active = app.cover_design.view == *view;
        let mut button = div()
            .id(("cover-view", index))
            .px(px(12.))
            .py(px(5.))
            .rounded(px(7.))
            .text_size(px(12.))
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| {
                app.cover_design.view = *view;
                cx.notify();
            }))
            .child(view.label());
        button = if active {
            button
                .bg(theme.card_bg)
                .text_color(theme.text)
                .font_weight(FontWeight::MEDIUM)
        } else {
            button.text_color(theme.text_muted)
        };
        tabs = tabs.child(button);
    }

    let guides = toggle_row(
        "cover-guides",
        "Show trim, bleed and safe area",
        app.cover_design.guides,
        true,
        None,
        theme,
        cx,
        |app, _| app.cover_design.guides = !app.cover_design.guides,
    );

    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(14.))
        .child(tabs)
        .child(guides)
        .into_any_element()
}

fn preview_panel(app: &NuggetApp, theme: AppTheme) -> AnyElement {
    let Some(project) = app.project.as_ref() else {
        return div().into_any_element();
    };
    let (trim_w, trim_h) = project.template.export.trim_inches();
    let spec = printer_spec(app.cover_design.printer.export_printer());
    let (wrap_w, wrap_h, spine) = app.cover_preview_dims;
    let view = app.cover_design.view;

    let crop = crop_for(view, trim_w, trim_h, spine, spec.bleed);
    let (max_w, max_h) = match view {
        CoverView::Front | CoverView::Back => (360.0, 520.0),
        CoverView::Spine => (480.0, 640.0),
        CoverView::FullWrap => (720.0, 520.0),
    };

    let (scale_x, scale_y, enlarged) = if view == CoverView::Spine {
        let scale_y = (max_h / crop.h.max(0.01)).max(0.01);
        let natural_w = crop.w * scale_y;
        let width = natural_w.max(48.0);
        (width / crop.w.max(0.01), scale_y, width > natural_w + 0.5)
    } else {
        let scale = (max_w / crop.w.max(0.01))
            .min(max_h / crop.h.max(0.01))
            .max(0.01);
        (scale, scale, false)
    };
    let box_w = crop.w * scale_x;
    let box_h = crop.h * scale_y;
    let img_w = wrap_w.max(crop.w) * scale_x;
    let img_h = wrap_h.max(crop.h) * scale_y;

    let mut stack = div().flex().flex_col().items_center().gap(px(8.));
    if view == CoverView::FullWrap {
        stack = stack.child(full_wrap_labels(
            trim_w, spine, spec.bleed, &crop, scale_x, box_w, theme,
        ));
    }

    let Some(image) = app.cover_preview.clone() else {
        stack = stack.child(preview_placeholder(
            theme,
            box_w,
            box_h,
            "Rendering preview…",
        ));
        return stack.into_any_element();
    };

    let mut preview = div()
        .id("cover-preview")
        .relative()
        .w(px(box_w))
        .h(px(box_h))
        .overflow_hidden()
        .rounded(px(3.))
        .border_1()
        .border_color(theme.border_strong)
        .bg(theme.elevated_bg);
    // Keep the last render underneath until the new SVG has decoded, so an
    // option change never leaves a blank frame.
    if let Some(previous) = app.cover_preview_prev.clone() {
        preview = preview.child(
            div()
                .absolute()
                .left(px(-crop.x * scale_x))
                .top(px(-crop.y * scale_y))
                .w(px(img_w))
                .h(px(img_h))
                .child(img(previous).w_full().h_full().object_fit(ObjectFit::Fill)),
        );
    }
    preview = preview.child(
        div()
            .absolute()
            .left(px(-crop.x * scale_x))
            .top(px(-crop.y * scale_y))
            .w(px(img_w))
            .h(px(img_h))
            .child(img(image).w_full().h_full().object_fit(ObjectFit::Fill)),
    );
    if app.cover_design.guides {
        preview = preview.child(guide_overlay(
            app, theme, view, &crop, trim_w, trim_h, spine, spec, scale_x, scale_y,
        ));
    }
    stack = stack.child(preview);
    if view == CoverView::Spine && enlarged {
        stack = stack.child(
            div()
                .text_size(px(10.5))
                .text_color(theme.text_muted)
                .child("Shown enlarged"),
        );
    }
    if app.cover_design.guides {
        stack = stack.child(guide_legend(theme));
    }
    stack.into_any_element()
}

fn full_wrap_labels(
    trim_w: f32,
    spine: f32,
    bleed: f32,
    crop: &Crop,
    scale_x: f32,
    box_w: f32,
    theme: AppTheme,
) -> AnyElement {
    // Labels are absolutely positioned over their part and never limited to the
    // part's width, so a narrow spine cannot wrap into stacked letters.
    let label = |text: String, center_in: f32| {
        let center_px = (center_in - crop.x) * scale_x;
        div()
            .absolute()
            .left(px(center_px - 80.0))
            .top_0()
            .w(px(160.0))
            .text_center()
            .whitespace_nowrap()
            .text_size(px(10.5))
            .text_color(theme.text_muted)
            .child(text)
    };
    div()
        .relative()
        .w(px(box_w.max(1.0)))
        .h(px(16.))
        .child(label(
            format!("Back · {trim_w:.2} in"),
            bleed + trim_w / 2.0,
        ))
        .child(label(
            format!("Spine · {spine:.2} in"),
            bleed + trim_w + spine / 2.0,
        ))
        .child(label(
            format!("Front · {trim_w:.2} in"),
            bleed + trim_w + spine + trim_w / 2.0,
        ))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn guide_overlay(
    app: &NuggetApp,
    _theme: AppTheme,
    view: CoverView,
    crop: &Crop,
    trim_w: f32,
    trim_h: f32,
    spine: f32,
    spec: nugget_export::PrinterSpec,
    scale_x: f32,
    scale_y: f32,
) -> AnyElement {
    let dark = luminance(app.cover_design.bg_color) < 0.5;
    let neutral = |opacity: f32| -> Hsla {
        let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
        Hsla::from(rgba(0x9A9A9A00 | alpha))
    };
    let trim_line = neutral(GUIDE_TRIM_OPACITY);
    let safe_line = neutral(GUIDE_SAFE_OPACITY);
    let fold_line = neutral(GUIDE_FOLD_OPACITY);
    let barcode_line = neutral(GUIDE_BARCODE_OPACITY);
    let alpha = (GUIDE_BLEED_OPACITY.clamp(0.0, 1.0) * 255.0).round() as u32;
    let shade_base = if dark { 0xFFFFFF00 } else { 0x00000000 };
    let shade: Hsla = rgba(shade_base | alpha).into();
    let bleed = spec.bleed;

    let (tx, ty, tw, th) = match view {
        CoverView::Front => (bleed + trim_w + spine, bleed, trim_w, trim_h),
        CoverView::Back => (bleed, bleed, trim_w, trim_h),
        CoverView::Spine => (bleed + trim_w, bleed, spine, trim_h),
        CoverView::FullWrap => (bleed, bleed, trim_w * 2.0 + spine, trim_h),
    };
    let x = (tx - crop.x) * scale_x;
    let y = (ty - crop.y) * scale_y;
    let w = tw * scale_x;
    let h = th * scale_y;

    let mut layer = div()
        .id("cover-guides")
        .absolute()
        .top_0()
        .left_0()
        .size_full();

    // Bleed shading: everything inside the crop but outside the trim rectangle.
    let box_w = crop.w * scale_x;
    let box_h = crop.h * scale_y;
    let bands = [
        (0.0, 0.0, box_w, y),
        (0.0, y + h, box_w, (box_h - y - h).max(0.0)),
        (0.0, y, x, h),
        (x + w, y, (box_w - x - w).max(0.0), h),
    ];
    for (bx, by, bw, bh) in bands {
        if bw > 0.5 && bh > 0.5 {
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(bx))
                    .top(px(by))
                    .w(px(bw))
                    .h(px(bh))
                    .bg(shade),
            );
        }
    }

    // Trim line.
    layer = layer.child(
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .border_1()
            .border_color(trim_line),
    );

    // Safe area, when it fits. On the spine the relevant clearance is the
    // spine-text margin, not the front/back safe area.
    let safe_inset_x = if matches!(view, CoverView::Spine) {
        spec.spine_text_margin
    } else {
        spec.safe
    };
    let safe_x = safe_inset_x * scale_x;
    let safe_y = spec.safe * scale_y;
    if w > safe_x * 2.0 + 2.0 && h > safe_y * 2.0 + 2.0 {
        layer = layer.child(
            div()
                .absolute()
                .left(px(x + safe_x))
                .top(px(y + safe_y))
                .w(px(w - safe_x * 2.0))
                .h(px(h - safe_y * 2.0))
                .border_1()
                .border_dashed()
                .border_color(safe_line),
        );
    }

    if view == CoverView::FullWrap {
        // Folds between back, spine and front.
        for fold in [bleed + trim_w, bleed + trim_w + spine] {
            let fx = (fold - crop.x) * scale_x;
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(fx))
                    .top(px(y))
                    .w(px(GUIDE_LINE_WIDTH))
                    .h(px(h))
                    .border_l_1()
                    .border_dashed()
                    .border_color(fold_line),
            );
        }
    }

    // Reserved barcode area on the back.
    if !matches!(app.cover_design.barcode, BarcodeChoice::None)
        && matches!(view, CoverView::Back | CoverView::FullWrap)
    {
        let bx = bleed + trim_w - BARCODE_INSET_INCHES - BARCODE_WIDTH_INCHES;
        let by = bleed + trim_h - BARCODE_INSET_INCHES - BARCODE_HEIGHT_INCHES;
        let px_x = (bx - crop.x) * scale_x;
        let px_y = (by - crop.y) * scale_y;
        let px_w = BARCODE_WIDTH_INCHES * scale_x;
        let px_h = BARCODE_HEIGHT_INCHES * scale_y;
        layer = layer.child(
            div()
                .absolute()
                .left(px(px_x))
                .top(px(px_y))
                .w(px(px_w))
                .h(px(px_h))
                .border_1()
                .border_dashed()
                .border_color(barcode_line),
        );
        if matches!(app.cover_design.barcode, BarcodeChoice::Printer) {
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(px_x))
                    .top(px(px_y))
                    .w(px(px_w))
                    .h(px(px_h))
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(2.))
                    .text_size(px(7.5))
                    .line_height(px(9.))
                    .text_color(barcode_line)
                    .child("Barcode added by printer"),
            );
        }
    }
    layer.into_any_element()
}

fn guide_legend(theme: AppTheme) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(14.))
        .text_size(px(10.))
        .text_color(theme.text_muted)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .child(
                    div()
                        .w(px(16.))
                        .h(px(GUIDE_LINE_WIDTH))
                        .bg(rgba(0x9A9A9A73)),
                )
                .child("Trim"),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .child(
                    div()
                        .w(px(16.))
                        .h(px(1.))
                        .border_t_1()
                        .border_dashed()
                        .border_color(rgba(0x9A9A9A59)),
                )
                .child("Safe area"),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .child(
                    div()
                        .w(px(16.))
                        .h(px(9.))
                        .rounded(px(2.))
                        .bg(rgba(0x9A9A9A59)),
                )
                .child("Bleed"),
        )
        .into_any_element()
}

fn preview_placeholder(theme: AppTheme, width: f32, height: f32, label: &str) -> AnyElement {
    div()
        .w(px(width.max(90.)))
        .h(px(height.max(120.)))
        .rounded(px(3.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.elevated_bg)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.))
        .text_color(theme.text_muted)
        .child(label.to_string())
        .into_any_element()
}

// ------------------------------------------------------------------- panels

fn right_panel(app: &mut NuggetApp, theme: AppTheme, cx: &mut Context<NuggetApp>) -> AnyElement {
    let mut panel = div()
        .w(px(340.))
        .h_full()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(16.))
        .bg(theme.panel_bg)
        .border_l_1()
        .border_color(theme.border);

    if matches!(app.cover_design.mode, CoverMode::MyFiles) {
        return my_files_right_panel(panel, app, theme, cx);
    }

    panel = match app.cover_design.view {
        CoverView::Front => front_panel(panel, app, theme, cx),
        CoverView::Spine => spine_panel(panel, app, theme, cx),
        CoverView::Back => back_panel(panel, app, theme, cx),
        CoverView::FullWrap => fullwrap_panel(panel, app, theme, cx),
    };
    panel
        .id("cover-right")
        .overflow_y_scroll()
        .into_any_element()
}

fn my_files_right_panel(
    mut panel: Div,
    app: &mut NuggetApp,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    panel = panel.child(section_heading("Barcode", theme));
    for (index, choice) in BarcodeChoice::ALL.iter().enumerate() {
        let choice = *choice;
        panel = panel.child(radio_row(
            ("cover-own-barcode", index),
            choice.label(),
            app.cover_design.barcode == choice,
            theme,
            cx,
            move |app, _| app.cover_design.barcode = choice,
        ));
    }
    if matches!(app.cover_design.barcode, BarcodeChoice::Printer) {
        panel = panel.child(
            div()
                .text_size(px(10.5))
                .line_height(px(15.))
                .text_color(theme.text_faint)
                .child("The barcode area is shown as a guide. Keep it clear in your back image."),
        );
    }
    if matches!(app.cover_design.view, CoverView::FullWrap) {
        panel = fullwrap_panel(panel, app, theme, cx);
    } else {
        panel = panel.child(div().flex_1());
    }
    panel
        .id("cover-right")
        .overflow_y_scroll()
        .into_any_element()
}

fn title_style_picker(
    app: &mut NuggetApp,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(8.))
        .bg(theme.elevated_bg);
    for (index, style) in TitleStyle::ALL.iter().enumerate() {
        let style = *style;
        let active = app.cover_design.title_style == style;
        let mut button = div()
            .id(("cover-title-style", index))
            .flex_1()
            .py(px(5.))
            .rounded(px(6.))
            .text_size(px(12.))
            .text_center()
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, window, cx| {
                app.cover_design.title_style = style;
                app.cover_design.title_font = style.default_font().to_string();
                if let Some(font_index) = TITLE_FONTS
                    .iter()
                    .position(|font| *font == style.default_font())
                {
                    app.cover_font_select.update(cx, |state, cx| {
                        state.set_selected_index(Some(IndexPath::new(font_index)), window, cx)
                    });
                }
                cx.notify();
            }))
            .child(style.label());
        button = if active {
            button.bg(theme.card_bg).text_color(theme.text)
        } else {
            button.text_color(theme.text_muted)
        };
        row = row.child(button);
    }
    row.into_any_element()
}

fn front_panel(
    mut panel: Div,
    app: &mut NuggetApp,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> Div {
    let auto = app.cover_art.is_some() && app.cover_design.text_color_auto.unwrap_or(true);
    let text_name = if auto {
        "Auto"
    } else {
        color_name(TEXT_COLORS, app.cover_design.text_color)
    };
    let bg_name = color_name6(COVER_COLORS, app.cover_design.bg_color);
    panel = panel
        .child(section_heading("Typography", theme))
        .child(field_label("Title style", theme))
        .child(title_style_picker(app, theme, cx))
        .child(field_label("Title font", theme))
        .child(
            div().w_full().h(px(34.)).child(
                Select::new(&app.cover_font_select)
                    .w_full()
                    .search_placeholder("Search fonts"),
            ),
        )
        .child(field_label("Subtitle", theme))
        .child(input_box(&app.cover_subtitle_input, theme))
        .child(field_label("Author name", theme))
        .child(input_box(&app.cover_author_input, theme))
        .child(field_label("Title size", theme));

    let size_labels = ["Small", "Medium", "Large"];
    let size_active = TITLE_SIZES_PT
        .iter()
        .position(|size| (*size - app.cover_design.title_size).abs() < 0.5)
        .unwrap_or(1);
    panel = panel.child(segmented(
        "cover-title-size",
        &size_labels,
        size_active,
        true,
        None,
        theme,
        cx,
        Rc::new(|app, index, _| app.cover_design.title_size = TITLE_SIZES_PT[index]),
    ));

    let title_labels: Vec<&'static str> = TitlePosition::ALL.iter().map(|p| p.label()).collect();
    panel = panel
        .child(field_label("Title position", theme))
        .child(segmented(
            "cover-title-position",
            &title_labels,
            title_position_index(app.cover_design.title_position),
            true,
            None,
            theme,
            cx,
            Rc::new(|app, index, _| {
                app.cover_design.title_position = TitlePosition::ALL[index];
            }),
        ))
        .child(field_label("Author position", theme));
    let author_labels: Vec<&'static str> = AuthorPosition::ALL.iter().map(|p| p.label()).collect();
    panel = panel
        .child(segmented(
            "cover-author-position",
            &author_labels,
            if matches!(app.cover_design.author_position, AuthorPosition::Top) {
                0
            } else {
                1
            },
            true,
            None,
            theme,
            cx,
            Rc::new(|app, index, _| {
                app.cover_design.author_position = AuthorPosition::ALL[index];
            }),
        ))
        .child(field_label_owned(
            format!("Text colour · {text_name}"),
            theme,
        ));

    let mut text_swatches = div().flex().items_center().gap(px(8.));
    if app.cover_art.is_some() {
        text_swatches = text_swatches.child(auto_chip(auto, theme, cx));
    }
    for (index, &(color, _)) in TEXT_COLORS.iter().enumerate() {
        let selected = !auto && app.cover_design.text_color == color;
        text_swatches = text_swatches.child(swatch(
            ("cover-text-color", index),
            color,
            selected,
            theme,
            cx,
            move |app| {
                app.cover_design.text_color = color;
                app.cover_design.text_color_auto = Some(false);
            },
        ));
    }
    panel = panel.child(text_swatches);
    if app.cover_art.is_some() {
        panel = panel.child(toggle_row(
            "cover-readable",
            "Keep text readable over artwork",
            app.cover_design.keep_text_readable,
            true,
            None,
            theme,
            cx,
            |app, _| app.cover_design.keep_text_readable = !app.cover_design.keep_text_readable,
        ));
    }
    panel = panel.child(field_label_owned(format!("Background · {bg_name}"), theme));

    let mut cover_swatches = div().flex().flex_wrap().items_center().gap(px(8.));
    for (index, &(color, _)) in COVER_COLORS.iter().enumerate() {
        let selected = app.cover_design.bg_color == color;
        cover_swatches = cover_swatches.child(swatch(
            ("cover-bg-color", index),
            color,
            selected,
            theme,
            cx,
            move |app| app.cover_design.bg_color = color,
        ));
    }

    panel
        .child(cover_swatches)
        .child(div().flex_1())
        .child(export_action(
            "cover-export-ebook",
            "Export ebook",
            true,
            theme,
            cx,
            |app, window, cx| app.export_cover_ebook(window, cx),
        ))
}

fn spine_panel(
    mut panel: Div,
    app: &mut NuggetApp,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> Div {
    let ready = app.cover_pages_ready();
    let pages = if ready {
        format!("{} pages", app.cover_pages)
    } else {
        "Counting pages…".to_string()
    };
    let spine = if ready {
        format!("{:.3} in", app.cover_spine_width())
    } else {
        "—".to_string()
    };
    let allowed = app.cover_spine_text_allowed();
    let min_pages = app.cover_min_spine_pages();
    let reason = if ready {
        format!("Spine text needs {min_pages}+ pages and a wider spine.")
    } else {
        "Counting pages…".to_string()
    };

    panel = panel
        .child(section_heading("Spine", theme))
        .child(output_row("Page count", pages, theme))
        .child(output_row("Spine width", spine, theme))
        .child(
            div()
                .id("cover-change-print")
                .text_size(px(11.5))
                .text_color(theme.accent)
                .cursor_pointer()
                .hover(|this| this.text_color(theme.link))
                .on_click(cx.listener(|app, _, _, cx| {
                    app.cover_design.view = CoverView::FullWrap;
                    cx.notify();
                }))
                .child("Change paper or printer"),
        );

    if !allowed {
        let message = if ready {
            format!(
                "Spine is {:.3} in: too thin for text. It will print as plain colour (needs {}+ pages).",
                app.cover_spine_width(),
                min_pages
            )
        } else {
            "Counting pages…".to_string()
        };
        panel = panel.child(
            div()
                .text_size(px(11.))
                .line_height(px(16.))
                .text_color(theme.text_muted)
                .child(message),
        );
    }

    panel = panel.child(toggle_row(
        "cover-spine-text",
        "Show title and author on the spine",
        app.cover_design.show_spine_text,
        allowed,
        Some(reason.clone()),
        theme,
        cx,
        |app, _| app.cover_design.show_spine_text = !app.cover_design.show_spine_text,
    ));
    panel = panel.child(field_label("Text direction", theme));
    let direction_labels: Vec<&'static str> =
        SpineDirection::ALL.iter().map(|d| d.label()).collect();
    panel = panel.child(segmented(
        "cover-spine-direction",
        &direction_labels,
        if matches!(
            app.cover_design.spine_direction,
            SpineDirection::TopToBottom
        ) {
            0
        } else {
            1
        },
        allowed,
        Some(reason.clone()),
        theme,
        cx,
        Rc::new(|app, index, _| {
            app.cover_design.spine_direction = SpineDirection::ALL[index];
        }),
    ));
    panel.child(div().flex_1())
}

fn back_panel(
    mut panel: Div,
    app: &mut NuggetApp,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> Div {
    let writing = app.cover_writing_available(cx);
    panel = panel
        .child(section_heading("Back cover", theme))
        .child(field_label("Headline", theme))
        .child(input_box(&app.cover_headline_input, theme))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(field_label("Blurb", theme))
                .child(ai_link(
                    "cover-draft-blurb",
                    if app.cover_draft_running {
                        "Drafting…"
                    } else {
                        "Draft from synopsis"
                    },
                    IconName::Sparkles,
                    writing && !app.cover_draft_running,
                    "Add an AI provider in Settings",
                    theme,
                    cx,
                    |app, window, cx| app.draft_cover_blurb(window, cx),
                )),
        );
    if !app.cover_draft_status.is_empty() {
        panel = panel.child(action_status(&app.cover_draft_status, theme));
    }
    panel = panel.child(textarea_box(&app.cover_blurb_input, theme));
    if app.cover_blurb_ai {
        panel = panel.child(
            div()
                .text_size(px(10.5))
                .text_color(theme.text_faint)
                .child("Drafted by AI · up to 150 words"),
        );
    }
    panel = panel
        .child(field_label("Author bio", theme))
        .child(textarea_box(&app.cover_bio_input, theme))
        .child(field_label("Author photo", theme));

    if app.cover_photo_art.is_some() {
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(popover_button(
                    "cover-photo-replace",
                    "Replace",
                    theme,
                    cx,
                    |app, window, cx| app.upload_cover_photo(window, cx),
                ))
                .child(popover_button(
                    "cover-photo-remove",
                    "Remove",
                    theme,
                    cx,
                    |app, _, cx| app.remove_cover_photo(cx),
                )),
        );
    } else {
        panel = panel.child(popover_button(
            "cover-photo-add",
            "Add author photo",
            theme,
            cx,
            |app, window, cx| app.upload_cover_photo(window, cx),
        ));
    }

    panel = panel.child(section_heading("Barcode", theme));
    for (index, choice) in BarcodeChoice::ALL.iter().enumerate() {
        let choice = *choice;
        panel = panel.child(radio_row(
            ("cover-barcode", index),
            choice.label(),
            app.cover_design.barcode == choice,
            theme,
            cx,
            move |app, _| app.cover_design.barcode = choice,
        ));
    }
    match app.cover_design.barcode {
        BarcodeChoice::Upload => {
            panel = panel.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(popover_button(
                        "cover-barcode-choose",
                        if app.cover_barcode_art.is_some() {
                            "Replace barcode"
                        } else {
                            "Choose barcode"
                        },
                        theme,
                        cx,
                        |app, window, cx| app.upload_cover_barcode(window, cx),
                    ))
                    .child(popover_button(
                        "cover-barcode-remove",
                        "Remove",
                        theme,
                        cx,
                        |app, _, cx| app.remove_cover_barcode(cx),
                    )),
            );
        }
        BarcodeChoice::Printer => {
            panel = panel.child(
                div()
                    .text_size(px(10.5))
                    .text_color(theme.text_faint)
                    .child("The preview shows a placeholder; the printer adds the barcode."),
            );
        }
        BarcodeChoice::None => {}
    }

    panel = panel
        .child(toggle_row(
            "cover-front-background",
            "Match the front cover's colours and fonts",
            app.cover_design.use_front_background,
            true,
            None,
            theme,
            cx,
            |app, _| app.cover_design.use_front_background = !app.cover_design.use_front_background,
        ))
        .child(field_label("Publisher or imprint (optional)", theme))
        .child(input_box(&app.cover_publisher_input, theme))
        .child(div().flex_1());

    panel
}

fn fullwrap_panel(
    mut panel: Div,
    app: &mut NuggetApp,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> Div {
    let checks = app.cover_checks();
    let Some(project) = app.project.as_ref() else {
        return panel;
    };
    let (trim_w, trim_h) = project.template.export.trim_inches();
    let ready = app.cover_pages_ready();
    let pages_line = if ready {
        format!(
            "{} pages · {:.3} in",
            app.cover_pages,
            app.cover_spine_width()
        )
    } else {
        "Counting pages…".to_string()
    };
    let ai = app.cover_design.ai_generated || app.cover_history.iter().any(|entry| entry.ai);

    panel = panel
        .child(section_heading("Print check", theme))
        .child(check_row(&checks.safe, theme))
        .child(check_row(&checks.barcode, theme))
        .child(check_row(&checks.spine, theme))
        .child(check_row(&checks.artwork, theme))
        .child(check_row(&checks.title, theme))
        .child(check_row(&checks.blurb, theme))
        .child(check_row(&checks.contrast, theme))
        .child(check_row(&checks.files, theme))
        .child(div().h(px(1.)).my(px(3.)).bg(theme.border))
        .child(section_heading("Print settings", theme))
        .child(output_row(
            "Trim size",
            format!("{trim_w} × {trim_h} in"),
            theme,
        ))
        .child(output_row("Pages · spine", pages_line, theme))
        .child(field_label("Paper", theme));

    let paper_labels: Vec<&'static str> = PaperStock::ALL.iter().map(|p| p.label()).collect();
    let paper_index = PaperStock::ALL
        .iter()
        .position(|p| *p == app.cover_design.paper)
        .unwrap_or(0);
    panel = panel.child(segmented(
        "cover-wrap-paper",
        &paper_labels,
        paper_index,
        true,
        None,
        theme,
        cx,
        Rc::new(|app, index, _| app.cover_design.paper = PaperStock::ALL[index]),
    ));

    panel = panel.child(field_label("Printer", theme));
    let printer_labels: Vec<&'static str> = Printer::ALL.iter().map(|p| p.label()).collect();
    let printer_index = Printer::ALL
        .iter()
        .position(|p| *p == app.cover_design.printer)
        .unwrap_or(0);
    panel = panel.child(segmented(
        "cover-printer",
        &printer_labels,
        printer_index,
        true,
        None,
        theme,
        cx,
        Rc::new(|app, index, _| app.cover_design.printer = Printer::ALL[index]),
    ));

    if ai {
        panel = panel.child(
            div()
                .mt(px(4.))
                .text_size(px(10.5))
                .line_height(px(15.))
                .text_color(theme.text_muted)
                .child("Most stores ask you to declare AI-generated cover art."),
        );
    }

    panel.child(div().flex_1()).child(export_action(
        "cover-export-print",
        "Export print PDF",
        true,
        theme,
        cx,
        |app, window, cx| app.export_cover_print(window, cx),
    ))
}

// ------------------------------------------------------------------ widgets

fn segmented(
    id_prefix: &'static str,
    labels: &[&'static str],
    active: usize,
    enabled: bool,
    reason: Option<String>,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
    on_pick: Rc<dyn Fn(&mut NuggetApp, usize, &mut Context<NuggetApp>)>,
) -> AnyElement {
    let mut row = div()
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(8.))
        .bg(theme.elevated_bg);
    for (index, label) in labels.iter().enumerate() {
        let is_active = index == active;
        let on_pick = on_pick.clone();
        let mut button = div()
            .id((id_prefix, index))
            .flex_1()
            .py(px(5.))
            .rounded(px(6.))
            .text_size(px(12.))
            .text_center()
            .child(*label);
        if enabled {
            button = button
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    on_pick(app, index, cx);
                    cx.notify();
                }));
            button = if is_active {
                button.bg(theme.card_bg).text_color(theme.text)
            } else {
                button.text_color(theme.text_muted)
            };
        } else {
            button = button.text_color(theme.text_faint);
            if let Some(reason) = reason.clone() {
                button = button
                    .tooltip(move |window, cx| Tooltip::new(reason.clone()).build(window, cx));
            }
        }
        row = row.child(button);
    }
    row.into_any_element()
}

fn toggle_row(
    id: &'static str,
    label: &'static str,
    checked: bool,
    enabled: bool,
    reason: Option<String>,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
    on_click: impl Fn(&mut NuggetApp, &mut Context<NuggetApp>) + 'static,
) -> AnyElement {
    let mut row = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.))
        .child(check_box(checked, theme))
        .child(
            div()
                .text_size(px(12.))
                .text_color(if enabled {
                    theme.text
                } else {
                    theme.text_faint
                })
                .child(label),
        );
    if enabled {
        row = row
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| {
                on_click(app, cx);
                cx.notify();
            }));
    } else if let Some(reason) = reason {
        row = row.tooltip(move |window, cx| Tooltip::new(reason.clone()).build(window, cx));
    }
    row.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn ai_link(
    id: &'static str,
    label: &str,
    icon_name: IconName,
    enabled: bool,
    disabled_reason: &'static str,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
    action: impl Fn(&mut NuggetApp, &mut Window, &mut Context<NuggetApp>) + 'static,
) -> AnyElement {
    let mut node = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(11.5))
        .text_color(if enabled {
            theme.accent
        } else {
            theme.text_faint
        })
        .child(icon(
            icon_name,
            12.,
            if enabled {
                theme.accent
            } else {
                theme.text_faint
            },
        ))
        .child(label.to_string());
    if enabled {
        node = node
            .cursor_pointer()
            .hover(|this| this.text_color(theme.link))
            .on_click(cx.listener(move |app, _, window, cx| action(app, window, cx)));
    } else {
        node = node.tooltip(move |window, cx| Tooltip::new(disabled_reason).build(window, cx));
    }
    node.into_any_element()
}

fn radio_row(
    id: (&'static str, usize),
    label: &'static str,
    checked: bool,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
    on_click: impl Fn(&mut NuggetApp, &mut Context<NuggetApp>) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            on_click(app, cx);
            cx.notify();
        }))
        .child(radio_circle(checked, theme))
        .child(div().text_size(px(12.)).text_color(theme.text).child(label))
        .into_any_element()
}

fn check_box(checked: bool, theme: AppTheme) -> AnyElement {
    let mut box_ = div()
        .w(px(15.))
        .h(px(15.))
        .rounded(px(4.))
        .border_1()
        .flex()
        .items_center()
        .justify_center();
    box_ = if checked {
        box_.bg(theme.primary_bg).border_color(theme.primary_bg)
    } else {
        box_.border_color(theme.border_strong).bg(theme.field_bg)
    };
    if checked {
        box_ = box_.child(icon(IconName::Check, 11., theme.primary_text));
    }
    box_.into_any_element()
}

fn radio_circle(checked: bool, theme: AppTheme) -> AnyElement {
    let mut circle = div()
        .w(px(15.))
        .h(px(15.))
        .rounded(px(999.))
        .border_1()
        .flex()
        .items_center()
        .justify_center();
    circle = if checked {
        circle.border_color(theme.accent)
    } else {
        circle.border_color(theme.border_strong)
    };
    if checked {
        circle = circle.child(div().w(px(7.)).h(px(7.)).rounded(px(999.)).bg(theme.accent));
    }
    circle.into_any_element()
}

fn auto_chip(selected: bool, theme: AppTheme, cx: &mut Context<NuggetApp>) -> AnyElement {
    let mut chip = div()
        .id("cover-text-auto")
        .px(px(9.))
        .py(px(4.))
        .rounded(px(999.))
        .text_size(px(11.5))
        .cursor_pointer()
        .child("Auto");
    chip = if selected {
        chip.bg(theme.primary_bg).text_color(theme.primary_text)
    } else {
        chip.border_1()
            .border_color(theme.border)
            .bg(theme.card_bg)
            .text_color(theme.text_muted)
    };
    chip.on_click(cx.listener(|app, _, _, cx| {
        app.cover_design.text_color_auto = Some(true);
        cx.notify();
    }))
    .into_any_element()
}

fn swatch(
    id: (&'static str, usize),
    color: u32,
    selected: bool,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
    on_click: impl Fn(&mut NuggetApp) + 'static,
) -> AnyElement {
    let mut node = div()
        .id(id)
        .w(px(26.))
        .h(px(26.))
        .rounded(px(13.))
        .bg(Hsla::from(rgb(color)))
        .border_2()
        .border_color(if selected { theme.accent } else { theme.border })
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            on_click(app);
            cx.notify();
        }));
    if selected {
        let check = if luminance(color) < 0.5 {
            Hsla::from(rgb(0xFFFFFF))
        } else {
            Hsla::from(rgb(0x1F1D1A))
        };
        node = node.child(icon(IconName::Check, 13., check));
    }
    node.into_any_element()
}

fn input_box(input: &Entity<InputState>, theme: AppTheme) -> AnyElement {
    div()
        .w_full()
        .rounded(px(8.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.field_bg)
        .px(px(8.))
        .py(px(4.))
        .child(
            Input::new(input)
                .appearance(false)
                .bordered(false)
                .w_full()
                .text_size(px(12.5)),
        )
        .into_any_element()
}

fn textarea_box(input: &Entity<TextareaState>, theme: AppTheme) -> AnyElement {
    div()
        .w_full()
        .rounded(px(8.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.field_bg)
        .p(px(8.))
        .child(
            Textarea::new(input)
                .appearance(false)
                .bordered(false)
                .w_full()
                .text_size(px(12.5)),
        )
        .into_any_element()
}

fn export_action(
    id: &'static str,
    label: &str,
    enabled: bool,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
    on_click: impl Fn(&mut NuggetApp, &mut Window, &mut Context<NuggetApp>) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .w_full()
        .py(px(9.))
        .rounded(px(8.))
        .text_center()
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .bg(if enabled {
            theme.primary_bg
        } else {
            theme.elevated_bg
        })
        .text_color(if enabled {
            theme.primary_text
        } else {
            theme.text_faint
        })
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, window, cx| {
            if enabled {
                on_click(app, window, cx);
            }
        }))
        .child(label.to_string())
        .into_any_element()
}

fn popover_button(
    id: &'static str,
    label: &str,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
    on_click: impl Fn(&mut NuggetApp, &mut Window, &mut Context<NuggetApp>) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .px(px(10.))
        .py(px(5.))
        .rounded(px(6.))
        .border_1()
        .border_color(theme.border)
        .text_size(px(11.5))
        .text_color(theme.text)
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(move |app, _, window, cx| on_click(app, window, cx)))
        .child(label.to_string())
        .into_any_element()
}

fn action_status(message: &str, theme: AppTheme) -> AnyElement {
    div()
        .text_size(px(11.))
        .line_height(px(16.))
        .text_color(theme.text_muted)
        .child(message.to_string())
        .into_any_element()
}

fn check_row(check: &CoverCheck, theme: AppTheme) -> AnyElement {
    let (icon_name, color) = match check.state {
        CheckState::Passed => (IconName::Check, theme.success),
        CheckState::Warning => (IconName::TriangleAlert, theme.danger),
        CheckState::Info => (IconName::Info, theme.text_muted),
        CheckState::NotApplicable => (IconName::CircleMinus, theme.text_faint),
    };
    div()
        .flex()
        .items_start()
        .gap(px(8.))
        .child(icon(icon_name, 13., color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(theme.text)
                .child(check.message.clone()),
        )
        .into_any_element()
}

fn title_position_index(position: TitlePosition) -> usize {
    TitlePosition::ALL
        .iter()
        .position(|p| *p == position)
        .unwrap_or(0)
}

fn style_chip(
    style: CoverStyle,
    active: bool,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let mut chip = div()
        .id(("cover-style", style as usize))
        .px(px(11.))
        .py(px(5.))
        .rounded(px(999.))
        .text_size(px(12.))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            app.cover_design.style = style;
            cx.notify();
        }))
        .child(style.label());
    chip = if active {
        chip.bg(theme.primary_bg).text_color(theme.primary_text)
    } else {
        chip.border_1()
            .border_color(theme.border)
            .bg(theme.card_bg)
            .text_color(theme.text_muted)
            .hover(|this| this.bg(theme.hover_bg))
    };
    chip.into_any_element()
}

fn section_heading(text: &'static str, theme: AppTheme) -> AnyElement {
    div()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text)
        .child(text)
        .into_any_element()
}

fn field_label(text: &'static str, theme: AppTheme) -> AnyElement {
    div()
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_muted)
        .child(text)
        .into_any_element()
}

fn field_label_owned(text: String, theme: AppTheme) -> AnyElement {
    div()
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_muted)
        .child(text)
        .into_any_element()
}

fn output_row(label: &'static str, value: String, theme: AppTheme) -> AnyElement {
    div()
        .flex()
        .items_start()
        .gap(px(12.))
        .w_full()
        .child(
            div()
                .w(px(84.))
                .flex_shrink_0()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(theme.text)
                .child(value),
        )
        .into_any_element()
}

fn color_name(colors: [(u32, &'static str); 5], value: u32) -> &'static str {
    colors
        .iter()
        .find(|(color, _)| *color == value)
        .map(|(_, name)| *name)
        .unwrap_or("Custom")
}

fn color_name6(colors: [(u32, &'static str); 6], value: u32) -> &'static str {
    colors
        .iter()
        .find(|(color, _)| *color == value)
        .map(|(_, name)| *name)
        .unwrap_or("Custom")
}

/// Perceived luminance (0–1) of an `0xRRGGBB` colour.
fn luminance(rgb: u32) -> f32 {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    0.2126 * r + 0.7152 * g + 0.0722 * b
}
