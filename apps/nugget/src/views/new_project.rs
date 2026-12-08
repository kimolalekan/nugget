//! The New project screen: template cards in two groups (books and
//! scripts), then the title, author and target form.

use gpui::{
    AnyElement, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px, relative,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use nugget_core::Template;

use crate::app::NuggetApp;
use crate::components::icon;
use crate::routes::Route;
use crate::theme::AppTheme;

fn capitalize(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The one-line description on each card.
fn blurb(template: &Template) -> String {
    match template.id.as_str() {
        "nonfiction" => "Guides, essays and argument, built on research.".into(),
        "fiction" => "Novels and stories, with a Codex and timeline.".into(),
        "poem" => "Collections where every space and line break stays put.".into(),
        "screenplay" => "Film and TV, in industry format as you type.".into(),
        nugget_core::AUDIO_VIDEO => {
            "Podcasts, voiceovers and video scripts, timed as you write.".into()
        }
        _ => template.description.clone(),
    }
}

/// "Part › Chapter › Section" for the summary line.
fn structure_path(template: &Template, use_parts: bool) -> String {
    let levels: Vec<String> = template
        .hierarchy
        .iter()
        .map(|level| capitalize(level))
        .collect();
    // Without parts the outer level is skipped (poems: the collection is the book).
    let skip = usize::from((!use_parts || template.id == "poem") && levels.len() > 2);
    levels[skip..].join(" › ")
}

fn export_summary(template: &Template) -> &'static str {
    match template.id.as_str() {
        "screenplay" => "Exports PDF, Final Draft, Fountain and Word",
        nugget_core::AUDIO_VIDEO => "Exports PDF, Word, captions and plain text",
        _ => "Exports PDF, EPUB, Word and Markdown",
    }
}

fn radio(active: bool, theme: AppTheme) -> AnyElement {
    let mut dot = div()
        .w(px(18.))
        .h(px(18.))
        .rounded(px(9.))
        .flex()
        .items_center()
        .justify_center();
    dot = if active {
        dot.bg(theme.accent)
            .border_2()
            .border_color(theme.accent)
            .child(
                div()
                    .w(px(6.))
                    .h(px(6.))
                    .rounded(px(3.))
                    .bg(theme.on_accent),
            )
    } else {
        dot.border_2().border_color(theme.border_strong)
    };
    dot.into_any_element()
}

fn template_card(
    index: usize,
    template: &Template,
    active: bool,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let id = template.id.clone();
    let mut card = div()
        .id(("template", index))
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(16.))
        .pt(px(14.))
        .pb(px(16.))
        .rounded(px(12.))
        .bg(theme.card_bg)
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, window, cx| app.set_new_template(&id, window, cx)));
    card = if active {
        card.border_2().border_color(theme.accent)
    } else {
        card.border_1()
            .border_color(theme.border)
            .hover(|this| this.bg(theme.hover_bg))
    };
    card.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .font_family(theme.display_font())
                    .text_size(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .truncate()
                    .child(template.name.clone()),
            )
            .child(radio(active, theme)),
    )
    .child(
        div()
            .text_size(px(12.5))
            .line_height(px(18.))
            .text_color(theme.text_muted)
            .child(blurb(template)),
    )
    .into_any_element()
}

/// "BOOKS" or "SCRIPTS" above a group of cards.
fn group(label: &'static str, cards: Vec<AnyElement>, share: f32, theme: AppTheme) -> AnyElement {
    div()
        .flex_basis(relative(share))
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .pl(px(2.))
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_faint)
                .child(label),
        )
        .child(div().flex().gap(px(12.)).children(cards))
        .into_any_element()
}

fn text_field(label: &'static str, input: &Entity<InputState>, theme: AppTheme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .child(label),
        )
        .child(
            Input::new(input)
                .w_full()
                .bg(theme.field_bg)
                .border_1()
                .border_color(theme.border)
                .rounded(px(8.))
                .text_size(px(13.)),
        )
        .into_any_element()
}

/// A segmented control: one rounded track, the chosen option raised.
fn segment(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    active: bool,
    theme: AppTheme,
    on_click: impl Fn(&mut NuggetApp, &mut Window, &mut Context<NuggetApp>) + 'static,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let button = div()
        .id(id.into())
        .px(px(13.))
        .py(px(5.))
        .rounded(px(7.))
        .text_size(px(12.5))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, window, cx| on_click(app, window, cx)))
        .child(label);
    if active {
        button
            .bg(theme.card_bg)
            .text_color(theme.text)
            .font_weight(FontWeight::MEDIUM)
            .shadow_sm()
            .into_any_element()
    } else {
        button
            .text_color(theme.text_muted)
            .hover(|this| this.text_color(theme.text))
            .into_any_element()
    }
}

/// Structure (parts or sections) for books, Format for scripts.
fn structure_row(app: &NuggetApp, theme: AppTheme, cx: &mut Context<NuggetApp>) -> AnyElement {
    let formats = nugget_core::formats_for(&app.new_template);
    let script = !formats.is_empty();
    let mut track = div()
        .flex()
        .flex_wrap()
        .gap(px(2.))
        .p(px(3.))
        .rounded(px(9.))
        .bg(theme.elevated_bg);
    let mut hint = "";
    if script {
        for (index, format) in formats.iter().enumerate() {
            let id = format.id;
            let active = app.new_format == id;
            if active {
                hint = format.hint;
            }
            track = track.child(segment(
                ("format", index),
                format.label,
                active,
                theme,
                move |app, window, cx| app.set_new_format(id, window, cx),
                cx,
            ));
        }
    } else {
        let poem = app.new_template == "poem";
        let (on, off) = if poem {
            ("Use sections", "No sections")
        } else {
            ("Use parts", "No parts")
        };
        track = track
            .child(segment(
                "parts-on",
                on,
                app.new_use_parts,
                theme,
                |app, _, cx| {
                    app.new_use_parts = true;
                    cx.notify();
                },
                cx,
            ))
            .child(segment(
                "parts-off",
                off,
                !app.new_use_parts,
                theme,
                |app, _, cx| {
                    app.new_use_parts = false;
                    cx.notify();
                },
                cx,
            ));
    }
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .child(row_label(
            if script { "Format" } else { "Structure" },
            theme,
        ))
        .child(track)
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(hint),
        )
        .into_any_element()
}

fn row_label(text: &'static str, theme: AppTheme) -> AnyElement {
    div()
        .flex_none()
        .w(px(76.))
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text)
        .child(text)
        .into_any_element()
}

/// One page as a toggle chip; its hint shows on hover.
fn page_chip(
    page: nugget_core::MatterPage,
    app: &NuggetApp,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let on = app.new_matter.has(page);
    let label = page.title(&app.new_template);
    let hint = page.hint();
    let chip = div()
        .id(("page-chip", page as usize))
        .h(px(28.))
        .px(px(11.))
        .flex()
        .items_center()
        .rounded(px(14.))
        .border_1()
        .text_size(px(12.5))
        .cursor_pointer()
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(hint).build(window, cx)
        })
        .on_click(cx.listener(move |app, _, _, cx| app.toggle_new_matter(page, cx)))
        .child(if on {
            format!("✓ {label}")
        } else {
            label.to_string()
        });
    if on {
        chip.bg(theme.accent_soft)
            .border_color(theme.accent)
            .text_color(theme.text)
            .into_any_element()
    } else {
        chip.bg(theme.card_bg)
            .border_color(theme.border)
            .text_color(theme.text_muted)
            .hover(|this| this.bg(theme.hover_bg))
            .into_any_element()
    }
}

/// "Pages: Introduction · Conclusion · …  Edit", opening to chips.
fn pages_row(app: &NuggetApp, theme: AppTheme, cx: &mut Context<NuggetApp>) -> AnyElement {
    use nugget_core::MatterPage;
    let names: Vec<&str> = MatterPage::FRONT
        .iter()
        .chain(MatterPage::BACK.iter())
        .filter(|page| app.new_matter.has(**page))
        .map(|page| page.title(&app.new_template))
        .collect();
    let summary = if names.is_empty() {
        "No extra pages".to_string()
    } else {
        names.join(" · ")
    };
    let mut line = div()
        .flex()
        .items_center()
        .gap(px(16.))
        .child(row_label("Pages", theme))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(13.))
                .text_color(theme.text)
                .child(summary),
        );
    if app.new_matter_edited {
        line = line.child(
            div()
                .id("reset-matter")
                .flex_none()
                .text_size(px(12.5))
                .text_color(theme.link)
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| app.reset_new_matter(cx)))
                .child("Reset to defaults"),
        );
    }
    line = line.child(
        div()
            .id("pages-edit")
            .flex_none()
            .px(px(12.))
            .py(px(5.))
            .rounded(px(7.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.card_bg)
            .text_size(px(12.5))
            .cursor_pointer()
            .hover(|this| this.bg(theme.hover_bg))
            .on_click(cx.listener(|app, _, _, cx| {
                app.new_pages_open = !app.new_pages_open;
                cx.notify();
            }))
            .child(if app.new_pages_open { "Done" } else { "Edit" }),
    );
    let mut section = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .pt(px(16.))
        .border_t_1()
        .border_color(theme.border)
        .child(line);
    if app.new_pages_open {
        let chips_row = |label: &'static str, pages: &[MatterPage], cx: &mut Context<NuggetApp>| {
            let mut chips = div().flex().flex_wrap().gap(px(6.));
            for page in pages {
                chips = chips.child(page_chip(*page, app, theme, cx));
            }
            div()
                .flex()
                .items_start()
                .gap(px(12.))
                .child(
                    div()
                        .flex_none()
                        .w(px(44.))
                        .pt(px(6.))
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_faint)
                        .child(label),
                )
                .child(chips)
        };
        // Back pages that suit this kind of book; all stay available later.
        section = section.child(
            div()
                .pl(px(92.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(chips_row("FRONT", &FRONT_CHIPS, cx))
                .child(chips_row("BACK", &BACK_CHIPS, cx))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.text_faint)
                        .child(
                            "Title page, copyright and contents are set in Export. You can add or remove pages later from the sidebar.",
                        ),
                ),
        );
    }
    section.into_any_element()
}

const FRONT_CHIPS: [nugget_core::MatterPage; 6] = [
    nugget_core::MatterPage::Dedication,
    nugget_core::MatterPage::Epigraph,
    nugget_core::MatterPage::Foreword,
    nugget_core::MatterPage::Preface,
    nugget_core::MatterPage::Introduction,
    nugget_core::MatterPage::Prologue,
];

const BACK_CHIPS: [nugget_core::MatterPage; 7] = [
    nugget_core::MatterPage::Epilogue,
    nugget_core::MatterPage::Afterword,
    nugget_core::MatterPage::Conclusion,
    nugget_core::MatterPage::Appendix,
    nugget_core::MatterPage::Glossary,
    nugget_core::MatterPage::Acknowledgements,
    nugget_core::MatterPage::AboutAuthor,
];

fn target_field(app: &NuggetApp, unit: &'static str, theme: AppTheme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .child("Target"),
        )
        .child(
            Input::new(&app.new_target_input)
                .w_full()
                .bg(theme.field_bg)
                .border_1()
                .border_color(theme.border)
                .rounded(px(8.))
                .text_size(px(13.))
                .suffix(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .child(unit),
                ),
        )
        .into_any_element()
}

pub fn render(
    app: &mut NuggetApp,
    _window: &mut Window,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let theme = app.theme;
    let templates = Template::built_in();

    let title_block = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .id("new-book-home")
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| {
                    app.route = Route::Welcome;
                    cx.notify();
                }))
                .child(icon(IconName::ChevronLeft, 14., theme.text_muted))
                .child("Back"),
        )
        .child(
            div()
                .font_family(theme.display_font())
                .text_size(px(34.))
                .font_weight(FontWeight::BOLD)
                .child("Start something new"),
        );
    let import = div()
        .id("new-project-import")
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(12.))
        .py(px(7.))
        .rounded(px(8.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.card_bg)
        .text_size(px(12.5))
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .tooltip(|window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(
                "Word, Markdown, plain text, Final Draft, Fountain or Highland",
            )
            .build(window, cx)
        })
        .on_click(cx.listener(|app, _, window, cx| app.import_file_dialog(window, cx)))
        .child(icon(IconName::ArrowDown, 13., theme.text_muted))
        .child("Import a file…");
    let header = div()
        .flex()
        .items_end()
        .justify_between()
        .gap(px(24.))
        .child(title_block)
        .child(import);

    let mut books = Vec::new();
    let mut scripts = Vec::new();
    for (index, template) in templates.iter().enumerate() {
        let card = template_card(index, template, template.id == app.new_template, theme, cx);
        if template.is_script() {
            scripts.push(card);
        } else {
            books.push(card);
        }
    }
    let cards = div()
        .flex()
        .gap(px(28.))
        .child(group("BOOKS", books, 0.6, theme))
        .child(group("SCRIPTS", scripts, 0.4, theme));

    // One line describing the chosen template.
    let summary = templates
        .iter()
        .find(|template| template.id == app.new_template)
        .map(|template| {
            format!(
                "{}  ·  {}",
                structure_path(template, app.new_use_parts),
                export_summary(template)
            )
        })
        .unwrap_or_default();
    let summary = div()
        .px(px(4.))
        .text_size(px(12.5))
        .text_color(theme.text_muted)
        .child(summary);

    let chosen = templates
        .iter()
        .find(|template| template.id == app.new_template);
    let script = chosen.is_some_and(Template::is_script);
    let unit = chosen.map_or("words", Template::target_unit);
    let create_label = match app.new_template.as_str() {
        "screenplay" => "Create screenplay",
        nugget_core::AUDIO_VIDEO => "Create script",
        "poem" => "Create collection",
        "fiction" => "Create novel",
        _ => "Create book",
    };
    let save_note = format!(
        "Saved in {}",
        crate::paths::documents_dir()
            .join("Nugget")
            .components()
            .rev()
            .take(2)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|part| part.as_os_str().to_string_lossy().to_string())
            .collect::<Vec<_>>()
            .join(" › ")
    );
    let mut form = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(18.))
        .p(px(22.))
        .rounded(px(14.))
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.border)
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(14.))
                .child(
                    div()
                        .flex_1()
                        .child(text_field("Title", &app.new_title_input, theme)),
                )
                .child(div().w(px(230.)).child(text_field(
                    if script {
                        "Writer"
                    } else {
                        "Author or pen name"
                    },
                    &app.new_author_input,
                    theme,
                )))
                .child(div().w(px(200.)).child(target_field(app, unit, theme))),
        )
        .child(structure_row(app, theme, cx));
    if !script {
        form = form.child(pages_row(app, theme, cx));
    }
    form = form.child(
        div()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(12.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.text_faint)
                    .child(save_note),
            )
            .child(
                div()
                    .id("new-book-create")
                    .px(px(20.))
                    .py(px(10.))
                    .rounded(px(9.))
                    .bg(theme.primary_bg)
                    .text_color(theme.primary_text)
                    .text_size(px(13.5))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .on_click(
                        cx.listener(|app, _, window, cx| app.create_project_from_form(window, cx)),
                    )
                    .child(create_label),
            ),
    );

    let notice = app.notice.clone().map(|notice| {
        div()
            .text_size(px(12.5))
            .text_color(theme.accent)
            .child(notice)
    });

    let mut content = div()
        .w_full()
        .max_w(px(1140.))
        .flex()
        .flex_col()
        .gap(px(20.))
        .px(px(40.))
        .py(px(36.))
        .child(header)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(cards)
                .child(summary),
        )
        .child(form);

    if let Some(notice) = notice {
        content = content.child(notice);
    }

    div()
        .id("new-book")
        .size_full()
        .overflow_y_scroll()
        .flex()
        .items_start()
        .justify_center()
        .bg(theme.page_bg)
        .child(content)
        .into_any_element()
}
