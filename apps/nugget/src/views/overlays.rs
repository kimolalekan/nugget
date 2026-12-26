//! Floating menus and modal dialogs used by the workspace: the binder/card
//! context menu, rename and delete confirmations, note editors, daily progress
//! and manuscript export.

use std::collections::HashSet;
use std::path::PathBuf;

use gpui::{
    Anchor, AnyElement, Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, StatefulInteractiveElement, Styled, StyledImage, Window, anchored, deferred,
    div, img, point, px, rgba,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Sizable, Size};
use nugget_ai::prompts::Action;
use nugget_ai::{provider_order, tag_for_provider};
use nugget_core::{Node, NodeKind, Status};
use nugget_doc::{TagExportMode, convert};
use nugget_editor::{InsertKind, ReferenceKind};
use nugget_export::Format as ExportFormat;

use crate::app::{NoteDialog, NoteTarget, NuggetApp};
use crate::components::{TOP_BAR_INSET, icon, pill, progress_bar};
use crate::proofread::CorrectionStatus;
use crate::routes::{CenterTab, Route};
use crate::theme::AppTheme;
use crate::util;

pub fn render(
    app: &mut NuggetApp,
    _window: &mut Window,
    cx: &mut Context<NuggetApp>,
) -> Option<AnyElement> {
    if app.fonts_modal.is_some() {
        return fonts_modal(app, cx);
    }
    if app.font_menu.is_some() {
        return font_menu_overlay(app, cx);
    }
    if app.voice_confirm.is_some() {
        return super::narration::cost_dialog(app, cx);
    }
    if app.matter_picker_open {
        return crate::book_details::matter_picker(app, cx);
    }
    if app.narration_panel.is_some() {
        return super::narration::narration_dialog(app, cx);
    }
    if app.new_node.is_some() || app.rename_target.is_some() {
        return rename_dialog(app, cx);
    }
    if app.synopsis_target.is_some() {
        return synopsis_dialog(app, cx);
    }
    if app.book_details_open {
        return book_details_dialog(app, cx);
    }
    if app.delete_target.is_some() {
        return delete_dialog(app, cx);
    }
    if app.note_dialog.is_some() {
        return note_dialog(app, cx);
    }
    if app.note_delete.is_some() {
        return note_delete_dialog(app, cx);
    }
    if app.inline_review.is_some() {
        return inline_review(app, cx);
    }
    if app.go_to_page.is_some() {
        return go_to_page(app, cx);
    }
    if app.selection_menu.is_some()
        && app.route == Route::Project
        && app.center_tab == CenterTab::Write
    {
        return selection_menu(app, cx);
    }
    if app.insert_picker.is_some() {
        return insert_picker_popover(app, cx);
    }
    if app.reference_hover.is_some() {
        return reference_hover(app, cx);
    }
    if app.tag_hover.is_some() {
        return tag_hover(app, cx);
    }
    if app.progress_open {
        return progress_dialog(app, cx);
    }
    if app.export_open {
        return export_dialog(app, cx);
    }
    if app.delete_book_open {
        return delete_book_dialog(app, cx);
    }
    if app.view_menu.is_some() {
        return view_menu(app, cx);
    }
    if app.format_menu.is_some() {
        return format_menu(app, cx);
    }
    if app.context_menu.is_some() {
        return context_menu(app, cx);
    }
    if app.book_menu_open {
        return book_menu(app, cx);
    }
    if app.proofread.as_ref().is_some_and(|session| {
        session.active.is_some()
            && !session.running
            && session.error.is_none()
            && session.message.is_none()
    }) {
        return proofread_card(app, cx);
    }
    None
}

fn reference_hover(app: &mut NuggetApp, _cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let hover = app.reference_hover.clone()?;
    let theme = app.theme;
    let mut card = div()
        .id("reference-hover-card")
        .w(px(280.))
        .max_h(px(360.))
        .overflow_hidden()
        .p(px(12.))
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.card_bg)
        .flex()
        .flex_col()
        .gap(px(6.));

    match hover.kind {
        ReferenceKind::Codex => {
            let entry = app
                .codex
                .entries
                .iter()
                .find(|entry| entry.id.to_string() == hover.id)?;
            if let Some(image) = entry.image.as_ref() {
                let path = app
                    .project
                    .as_ref()
                    .map(|project| project.root().join(image))
                    .unwrap_or_else(|| PathBuf::from(image));
                card = card.child(
                    div()
                        .w_full()
                        .h(px(150.))
                        .rounded(px(7.))
                        .overflow_hidden()
                        .bg(theme.field_bg)
                        .child(img(path).w_full().h_full().object_fit(ObjectFit::Cover)),
                );
            }
            card = card.child(
                div()
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_faint)
                    .child(entry.kind.label().to_uppercase()),
            );
            card = card.child(
                div()
                    .font_family(theme.display_font())
                    .text_size(px(17.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text)
                    .child(entry.name.clone()),
            );
            if !entry.aliases.is_empty() {
                card = card.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.text_muted)
                        .child(format!("Also known as {}", entry.aliases.join(", "))),
                );
            }
            if !entry.description.is_empty() {
                card = card.child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(theme.text_muted)
                        .child(entry.description.clone()),
                );
            }
        }
        ReferenceKind::Cite => {
            let source = app
                .research
                .sources
                .iter()
                .find(|source| source.id.to_string() == hover.id)?;
            let authors = source
                .authors
                .iter()
                .map(|author| {
                    if author.given.is_empty() {
                        author.family.clone()
                    } else {
                        format!("{} {}", author.given, author.family)
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            let url = if !source.doi.is_empty() {
                format!("https://doi.org/{}", source.doi)
            } else {
                source.url.clone()
            };
            card = card.child(
                div()
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_faint)
                    .child("CITATION"),
            );
            card = card.child(
                div()
                    .font_family(theme.display_font())
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text)
                    .child(source.title.clone()),
            );
            if !authors.is_empty() {
                card = card.child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .child(authors),
                );
            }
            if !url.is_empty() {
                card = card.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.accent)
                        .truncate()
                        .child(url),
                );
            }
        }
    }

    Some(
        deferred(
            anchored()
                .snap_to_window()
                .position(point(hover.at.x + px(16.), hover.at.y + px(18.)))
                .child(card.occlude()),
        )
        .into_any_element(),
    )
}

fn go_to_page(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let at = app.go_to_page.as_ref()?.at;
    let theme = app.theme;
    let x = if at.x > px(240.) {
        at.x - px(232.)
    } else {
        px(8.)
    };
    let panel = div()
        .id("go-to-page")
        .w(px(220.))
        .p(px(10.))
        .rounded(px(9.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.card_bg)
        .flex()
        .flex_col()
        .gap(px(8.))
        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child("Go to page"),
        )
        .child(
            div()
                .px(px(8.))
                .py(px(5.))
                .rounded(px(7.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.field_bg)
                .child(
                    Input::new(&app.page_input)
                        .appearance(false)
                        .bordered(false)
                        .w_full()
                        .text_size(px(12.5)),
                ),
        )
        .child(
            div().flex().justify_end().child(
                div()
                    .id("go-to-page-run")
                    .px(px(12.))
                    .py(px(5.))
                    .rounded(px(7.))
                    .bg(theme.primary_bg)
                    .text_color(theme.primary_text)
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, window, cx| app.commit_go_to_page(window, cx)))
                    .child("Go"),
            ),
        );
    Some(
        deferred(
            div()
                .id("go-to-page-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .on_click(cx.listener(|app, _, window, cx| app.close_go_to_page(window, cx)))
                .child(
                    anchored()
                        .snap_to_window()
                        .position(point(x, at.y + px(18.)))
                        .child(panel.occlude()),
                ),
        )
        .into_any_element(),
    )
}

fn tag_hover(app: &mut NuggetApp, _cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let hover = app.tag_hover.clone()?;
    let theme = app.theme;
    let tag = nugget_doc::tags::by_name(&hover.tag)?;
    let order = provider_order(app.settings.ai_voice_provider.as_deref());
    let mut card = div()
        .id("tag-hover-card")
        .w(px(264.))
        .p(px(12.))
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.card_bg)
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(format!("[{}]", tag.name)),
                )
                .child(pill(tag.group.label(), theme.accent_soft, theme.accent)),
        );
    for brand in order {
        let rendered = tag_for_provider(brand, tag.name).unwrap_or("—");
        card = card.child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(theme.text_faint)
                        .child(brand.label()),
                )
                .child(
                    div()
                        .flex_1()
                        .text_right()
                        .text_size(px(12.))
                        .text_color(theme.text)
                        .child(rendered),
                ),
        );
    }
    card = card.child(
        div()
            .text_size(px(10.5))
            .text_color(theme.text_faint)
            .child("Read aloud and voice previews are coming next."),
    );
    Some(
        deferred(
            anchored()
                .snap_to_window()
                .position(point(hover.at.x + px(16.), hover.at.y + px(18.)))
                .child(card.occlude()),
        )
        .into_any_element(),
    )
}

fn context_menu(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let menu = app.context_menu?;
    let theme = app.theme;
    let (part_label, unit_label, rename_title, node_done, can_add, can_finish, can_synopsis) = {
        let project = app.project.as_ref()?;
        let node = menu.node.and_then(|id| project.node(id));
        (
            project
                .template
                .part_kind()
                .map(|kind| project.template.label_for(kind))
                .unwrap_or_else(|| "Part".into()),
            project.template.label_for(project.template.unit_kind()),
            node.map(|node| short_title(&node.title)),
            node.is_some_and(|node| node.status == Status::Done),
            // Front and back matter pages are added from their group's plus,
            // so their menus only edit the page.
            menu.allow_add
                && node.is_none_or(|node| !matches!(node.kind, NodeKind::Front | NodeKind::Back)),
            // Grouping nodes (parts, acts, collections) have no status of
            // their own, so they cannot be marked done.
            node.is_some_and(|node| !node.kind.is_container()),
            // Only content nodes carry a synopsis.
            node.is_some_and(|node| node.kind.has_synopsis()),
        )
    };
    let target = menu.node;
    let mut panel = div()
        .w(px(196.))
        .p(px(4.))
        .rounded(px(9.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.elevated_bg)
        .flex()
        .flex_col()
        .gap(px(1.));

    // "New part" only belongs to the binder-level menu, not to a chapter's.
    if target.is_none() && can_add {
        panel = panel.child(menu_item(
            "menu-add-part",
            format!("New {part_label}"),
            false,
            theme,
            move |app, window, cx| app.add_part(window, cx),
            cx,
        ));
    }
    if can_add {
        panel = panel.child(menu_item(
            "menu-add-unit",
            format!("New {unit_label}"),
            false,
            theme,
            move |app, window, cx| match target {
                Some(id) => app.add_chapter_after(id, window, cx),
                None => app.add_chapter(None, window, cx),
            },
            cx,
        ));
    }

    if let (Some(node), Some(title)) = (target, rename_title) {
        if can_add {
            panel = panel.child(div().h(px(1.)).mx(px(6.)).my(px(3.)).bg(theme.border));
        }
        panel = panel.child(menu_item(
            "menu-rename",
            format!("Rename {title}"),
            false,
            theme,
            move |app, window, cx| app.begin_rename(node, window, cx),
            cx,
        ));
        if menu.allow_add && can_synopsis {
            panel = panel.child(menu_item(
                "menu-synopsis",
                "Edit synopsis…".to_string(),
                false,
                theme,
                move |app, window, cx| app.begin_synopsis(node, window, cx),
                cx,
            ));
        }
        if can_finish {
            panel = panel.child(menu_item(
                "menu-toggle-done",
                if node_done {
                    "Mark as not done".to_string()
                } else {
                    "Mark as done".to_string()
                },
                false,
                theme,
                move |app, _, cx| app.set_node_done(node, !node_done, cx),
                cx,
            ));
        }
        panel = panel
            .child(div().h(px(1.)).mx(px(6.)).my(px(3.)).bg(theme.border))
            .child(menu_item(
                "menu-delete",
                "Delete…".to_string(),
                true,
                theme,
                move |app, _window, cx| {
                    app.delete_target = Some(node);
                    cx.notify();
                },
                cx,
            ));
    }

    Some(
        deferred(
            div()
                .id("context-menu-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .on_click(cx.listener(|app, _, _, cx| {
                    app.context_menu = None;
                    cx.notify();
                }))
                .child(
                    anchored()
                        .snap_to_window()
                        .position(menu.position)
                        .child(panel),
                ),
        )
        .into_any_element(),
    )
}

fn view_menu(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let at = app.view_menu?;
    let theme = app.theme;
    let checked = app
        .project
        .as_ref()
        .is_some_and(|project| project.book.show_page_markers);
    let row = div()
        .id("view-menu-page-markers")
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(10.))
        .py(px(7.))
        .rounded(px(7.))
        .text_size(px(12.5))
        .text_color(theme.text)
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(|app, _, _, cx| app.toggle_page_markers(cx)))
        .child(
            div()
                .w(px(14.))
                .text_color(theme.accent)
                .child(if checked { "✓" } else { "" }),
        )
        .child("Show page markers");
    let current = app.current;
    let menu_row = |id: &'static str, label: &'static str| {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(7.))
            .text_size(px(12.5))
            .text_color(theme.text)
            .cursor_pointer()
            .hover(|this| this.bg(theme.hover_bg))
            .child(div().w(px(14.)))
            .child(label)
    };
    let read_row =
        menu_row("view-menu-read-aloud", "Read aloud").on_click(cx.listener(|app, _, _, cx| {
            app.view_menu = None;
            app.read_aloud(cx);
        }));
    let narration_row = menu_row("view-menu-narration", "Your narration…").on_click(cx.listener(
        move |app, _, window, cx| {
            app.view_menu = None;
            if let Some(node) = current {
                app.open_narration_panel(node, window, cx);
            }
        },
    ));
    let panel = div()
        .id("view-menu-panel")
        .w(px(220.))
        .p(px(5.))
        .rounded(px(9.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.elevated_bg)
        .flex()
        .flex_col()
        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
        .child(row)
        .child(read_row)
        .child(narration_row);
    Some(
        deferred(
            div()
                .id("view-menu-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .on_click(cx.listener(|app, _, _, cx| {
                    app.view_menu = None;
                    cx.notify();
                }))
                .child(
                    anchored()
                        .snap_to_window()
                        .position(point(at.x, at.y + px(6.)))
                        .child(panel),
                ),
        )
        .into_any_element(),
    )
}

fn format_menu(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let at = app.format_menu?;
    let theme = app.theme;
    let row = div()
        .id("format-clean-empty")
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(10.))
        .py(px(7.))
        .rounded(px(7.))
        .text_size(px(12.5))
        .text_color(theme.text)
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(|app, _, window, cx| {
            app.format_menu = None;
            app.editor.update(cx, |editor, cx| {
                editor.remove_empty_paragraphs(window, cx);
                editor.focus(window, cx);
            });
            cx.notify();
        }))
        .child("Remove empty paragraphs");
    let panel = div()
        .id("format-menu-panel")
        .w(px(190.))
        .p(px(5.))
        .rounded(px(9.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.elevated_bg)
        .flex()
        .flex_col()
        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
        .child(row);
    Some(
        deferred(
            div()
                .id("format-menu-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .on_click(cx.listener(|app, _, _, cx| {
                    app.format_menu = None;
                    cx.notify();
                }))
                .child(
                    anchored()
                        .snap_to_window()
                        .position(point(at.x, at.y + px(6.)))
                        .child(panel),
                ),
        )
        .into_any_element(),
    )
}

fn book_menu(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    if !app.book_menu_open {
        return None;
    }
    let theme = app.theme;
    let query = app
        .book_search_input
        .read(cx)
        .text()
        .to_string()
        .to_lowercase();
    let current_path = app
        .project
        .as_ref()
        .map(|project| project.root().to_path_buf());
    let books: Vec<(String, String, PathBuf)> = app
        .book_options
        .iter()
        .filter(|recent| {
            query.is_empty()
                || recent.title.to_lowercase().contains(&query)
                || recent.template.to_lowercase().contains(&query)
        })
        .map(|recent| (recent.title.clone(), recent.subtitle(), recent.path.clone()))
        .collect();

    let mut panel = div()
        .id("book-menu-panel")
        .w(px(330.))
        .p(px(6.))
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.elevated_bg)
        .flex()
        .flex_col()
        .gap(px(3.))
        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .py(px(5.))
                .rounded(px(7.))
                .bg(theme.field_bg)
                .border_1()
                .border_color(theme.border)
                .child(icon(IconName::Search, 13., theme.text_muted))
                .child(
                    Input::new(&app.book_search_input)
                        .appearance(false)
                        .bordered(false)
                        .w_full()
                        .text_size(px(12.5)),
                ),
        )
        .child(book_row(
            "book-menu-all",
            IconName::BookOpen,
            "All books".to_string(),
            "Your whole library".to_string(),
            false,
            theme,
            move |app, window, cx| app.show_all_books(window, cx),
            cx,
        ))
        .child(div().h(px(1.)).mx(px(6.)).my(px(2.)).bg(theme.border));

    if books.is_empty() {
        panel = panel.child(
            div()
                .px(px(10.))
                .py(px(10.))
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child("No books match that search."),
        );
    } else {
        for (index, (title, subtitle, path)) in books.into_iter().enumerate() {
            let current = current_path.as_ref() == Some(&path);
            panel = panel.child(book_row(
                ("book-menu-row", index),
                IconName::BookOpen,
                title,
                subtitle,
                current,
                theme,
                move |app, window, cx| app.choose_book(path.clone(), window, cx),
                cx,
            ));
        }
    }

    if app.project.is_some() {
        panel = panel
            .child(div().h(px(1.)).mx(px(6.)).my(px(2.)).bg(theme.border))
            .child(menu_item(
                "book-menu-details",
                "Book details…".to_string(),
                false,
                theme,
                move |app, window, cx| app.begin_book_details(window, cx),
                cx,
            ))
            .child(menu_item(
                "book-menu-delete",
                "Delete this book…".to_string(),
                true,
                theme,
                move |app, _, cx| app.request_book_delete(cx),
                cx,
            ));
    }

    Some(
        deferred(
            div()
                .id("book-menu-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .on_click(cx.listener(|app, _, window, cx| app.close_book_menu(window, cx)))
                .child(
                    anchored()
                        .snap_to_window()
                        .position(point(px(TOP_BAR_INSET), px(56.)))
                        .child(panel),
                ),
        )
        .into_any_element(),
    )
}

fn book_row(
    id: impl Into<gpui::ElementId>,
    icon_name: IconName,
    title: String,
    subtitle: String,
    current: bool,
    theme: AppTheme,
    on_click: impl Fn(&mut NuggetApp, &mut Window, &mut Context<NuggetApp>) + 'static,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let mut row = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(9.))
        .px(px(8.))
        .py(px(6.))
        .rounded(px(7.))
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(move |app, _, window, cx| {
            on_click(app, window, cx);
            cx.notify();
        }))
        .child(icon(icon_name, 14., theme.text_muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text)
                        .truncate()
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(theme.text_muted)
                        .truncate()
                        .child(subtitle),
                ),
        );
    if current {
        row = row.child(icon(IconName::Check, 13., theme.accent));
    }
    row.into_any_element()
}

/// Keeps a rename label inside the menu's fixed width.
fn short_title(title: &str) -> String {
    const MAX: usize = 30;
    if title.chars().count() <= MAX {
        return title.to_string();
    }
    let mut short: String = title.chars().take(MAX - 1).collect();
    short.push('…');
    short
}

fn menu_item(
    id: &'static str,
    label: String,
    danger: bool,
    theme: AppTheme,
    on_click: impl Fn(&mut NuggetApp, &mut Window, &mut Context<NuggetApp>) + 'static,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    div()
        .id(id)
        .px(px(10.))
        .py(px(6.))
        .rounded(px(6.))
        .text_size(px(12.5))
        .text_color(if danger { theme.danger } else { theme.text })
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(move |app, _, window, cx| {
            app.context_menu = None;
            on_click(app, window, cx);
            cx.notify();
        }))
        .child(label)
        .into_any_element()
}

fn book_details_dialog(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    if !app.book_details_open {
        return None;
    }
    let theme = app.theme;
    let label = |text: &'static str| {
        div()
            .text_size(px(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text_faint)
            .child(text)
    };
    let mut spelling_row = div().flex().gap(px(6.));
    for spelling in nugget_doc::Spelling::ALL {
        let selected = app.book_details_spelling == spelling;
        spelling_row = spelling_row.child(
            div()
                .id(format!("book-spelling-{}", spelling.label()))
                .flex_1()
                .px(px(10.))
                .py(px(7.))
                .rounded(px(8.))
                .border_1()
                .border_color(if selected { theme.accent } else { theme.border })
                .bg(if selected {
                    theme.accent_soft
                } else {
                    theme.field_bg
                })
                .flex()
                .flex_col()
                .gap(px(2.))
                .cursor_pointer()
                .on_click(
                    cx.listener(move |app, _, _, cx| app.set_book_details_spelling(spelling, cx)),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.text)
                        .child(spelling.label()),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(theme.text_muted)
                        .child(spelling.detail()),
                ),
        );
    }
    let screenplay = app
        .project
        .as_ref()
        .is_some_and(|project| project.template.is_script());
    let publishing = app.book_details_tab == crate::book_details::DetailsTab::Publishing;
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .font_family(theme.display_font())
                .text_size(px(20.))
                .font_weight(FontWeight::BOLD)
                .child(if screenplay {
                    "Script details"
                } else {
                    "Book details"
                }),
        )
        .child(crate::book_details::details_tabs(app, screenplay, cx));
    let panel = div()
        .id("book-details-panel")
        .w(px(if publishing && !screenplay {
            560.
        } else {
            440.
        }))
        .max_h(px(680.))
        .overflow_y_scroll()
        .p(px(18.))
        .rounded(px(12.))
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(header);
    let panel = if publishing {
        panel.child(crate::book_details::publishing_tab(app, screenplay))
    } else {
        panel
            .child(label("TITLE"))
            .child(
                Input::new(&app.book_details_title_input)
                    .w_full()
                    .bg(theme.field_bg)
                    .border_1()
                    .border_color(theme.border)
                    .rounded(px(8.))
                    .text_size(px(13.)),
            )
            .child(label("AUTHOR"))
            .child(
                Input::new(&app.book_details_author_input)
                    .w_full()
                    .bg(theme.field_bg)
                    .border_1()
                    .border_color(theme.border)
                    .rounded(px(8.))
                    .text_size(px(13.)),
            )
            .child(label(if screenplay {
                "PAGE TARGET"
            } else {
                "WORD TARGET"
            }))
            .child(
                Input::new(&app.book_details_target_input)
                    .w_full()
                    .bg(theme.field_bg)
                    .border_1()
                    .border_color(theme.border)
                    .rounded(px(8.))
                    .text_size(px(13.)),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(theme.text_faint)
                    .child("Leave the target empty for no goal."),
            )
            .child(label("SPELLING"))
            .child(spelling_row)
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(theme.text_faint)
                    .child("Proofreading follows this choice."),
            )
    };
    let panel = panel
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(dialog_button(
                    "book-details-cancel",
                    "Cancel",
                    false,
                    false,
                    theme,
                    move |app, cx| app.cancel_book_details(cx),
                    cx,
                ))
                .child(dialog_button(
                    "book-details-save",
                    "Save",
                    true,
                    false,
                    theme,
                    move |app, cx| app.commit_book_details(cx),
                    cx,
                )),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(theme.text_faint)
                .child("Press Enter to save."),
        )
        .into_any_element();

    Some(backdrop(panel, cx))
}

fn rename_dialog(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let theme = app.theme;
    let project = app.project.as_ref()?;
    let creating = app.new_node.is_some();
    let kind = match &app.new_node {
        Some(pending) => pending.kind,
        None => project.node(app.rename_target?)?.kind,
    };
    let label = project.template.label_for(kind);
    let heading = if creating { "New" } else { "Rename" };
    let empty = app
        .rename_input
        .read(cx)
        .text()
        .to_string()
        .trim()
        .is_empty();

    let panel = div()
        .w(px(400.))
        .p(px(18.))
        .rounded(px(12.))
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .font_family(theme.display_font())
                .text_size(px(20.))
                .font_weight(FontWeight::BOLD)
                .child(format!("{heading} {label}")),
        )
        .child(
            Input::new(&app.rename_input)
                .w_full()
                .bg(theme.field_bg)
                .border_1()
                .border_color(theme.border)
                .rounded(px(8.))
                .text_size(px(13.)),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(dialog_button(
                    "rename-cancel",
                    "Cancel",
                    false,
                    false,
                    theme,
                    |app, cx| {
                        app.new_node = None;
                        app.cancel_rename(cx);
                    },
                    cx,
                ))
                .child(if creating && empty {
                    div()
                        .px(px(14.))
                        .py(px(7.))
                        .text_size(px(12.5))
                        .text_color(theme.text_faint)
                        .child("Create")
                        .into_any_element()
                } else {
                    dialog_button_with_window(
                        "rename-save",
                        if creating { "Create" } else { "Save" },
                        true,
                        false,
                        theme,
                        move |app, window, cx| {
                            if creating {
                                app.create_node(window, cx);
                            } else {
                                app.commit_rename(cx);
                            }
                        },
                        cx,
                    )
                }),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(theme.text_faint)
                .child(if creating {
                    "Press Enter to create."
                } else {
                    "Press Enter to save."
                }),
        )
        .into_any_element();

    Some(backdrop(panel, cx))
}

fn synopsis_dialog(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let id = app.synopsis_target?;
    let theme = app.theme;
    let title = {
        let project = app.project.as_ref()?;
        project.node(id)?.title.clone()
    };

    let panel = div()
        .w(px(460.))
        .p(px(18.))
        .rounded(px(12.))
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .font_family(theme.display_font())
                .text_size(px(20.))
                .font_weight(FontWeight::BOLD)
                .child("Synopsis"),
        )
        .child(
            div()
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child(format!(
                    "A short summary of “{}”. It shows on the corkboard and under the chapter title.",
                    short_title(&title)
                )),
        )
        .child(
            div()
                .rounded(px(8.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.field_bg)
                .p(px(8.))
                .child(
                    Textarea::new(&app.synopsis_input)
                        .appearance(false)
                        .bordered(false)
                        .w_full()
                        .text_size(px(13.)),
                ),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(dialog_button(
                    "synopsis-cancel",
                    "Cancel",
                    false,
                    false,
                    theme,
                    move |app, cx| app.cancel_synopsis(cx),
                    cx,
                ))
                .child(dialog_button(
                    "synopsis-save",
                    "Save",
                    true,
                    false,
                    theme,
                    move |app, cx| app.commit_synopsis(cx),
                    cx,
                )),
        )
        .into_any_element();

    Some(backdrop(panel, cx))
}

fn delete_dialog(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let id = app.delete_target?;
    let theme = app.theme;
    let (title, label, children) = {
        let project = app.project.as_ref()?;
        let node = project.node(id)?;
        (
            node.title.clone(),
            project.template.label_for(node.kind),
            count_descendants(node),
        )
    };

    let body = if children > 0 {
        format!(
            "“{title}” and {} nested item{} will be moved to the trash. You can’t undo this from here.",
            children,
            if children == 1 { "" } else { "s" }
        )
    } else {
        format!("“{title}” will be moved to the trash. You can’t undo this from here.")
    };

    let panel = div()
        .w(px(420.))
        .p(px(18.))
        .rounded(px(12.))
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .font_family(theme.display_font())
                .text_size(px(20.))
                .font_weight(FontWeight::BOLD)
                .child(format!("Delete {label}?")),
        )
        .child(
            div()
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(theme.text_muted)
                .child(body),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(dialog_button(
                    "delete-cancel",
                    "Cancel",
                    false,
                    false,
                    theme,
                    move |app, cx| {
                        app.delete_target = None;
                        cx.notify();
                    },
                    cx,
                ))
                .child(dialog_button(
                    "delete-confirm",
                    "Delete",
                    false,
                    true,
                    theme,
                    move |app, cx| app.delete_node(id, cx),
                    cx,
                )),
        )
        .into_any_element();

    Some(backdrop(panel, cx))
}

fn dialog_button(
    id: &'static str,
    label: &'static str,
    primary: bool,
    danger: bool,
    theme: AppTheme,
    on_click: impl Fn(&mut NuggetApp, &mut Context<NuggetApp>) + 'static,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let mut button = div()
        .id(id)
        .px(px(14.))
        .py(px(7.))
        .rounded(px(7.))
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| on_click(app, cx)))
        .child(label);

    button = if danger {
        button
            .border_1()
            .border_color(theme.danger)
            .bg(theme.elevated_bg)
            .text_color(theme.danger)
    } else if primary {
        button.bg(theme.primary_bg).text_color(theme.primary_text)
    } else {
        button
            .border_1()
            .border_color(theme.border)
            .bg(theme.elevated_bg)
            .text_color(theme.text)
            .hover(|this| this.bg(theme.hover_bg))
    };

    button.into_any_element()
}

fn dialog_button_with_window(
    id: &'static str,
    label: &'static str,
    primary: bool,
    danger: bool,
    theme: AppTheme,
    on_click: impl Fn(&mut NuggetApp, &mut Window, &mut Context<NuggetApp>) + 'static,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let mut button = div()
        .id(id)
        .px(px(14.))
        .py(px(7.))
        .rounded(px(7.))
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, window, cx| on_click(app, window, cx)))
        .child(label);

    button = if danger {
        button
            .border_1()
            .border_color(theme.danger)
            .bg(theme.elevated_bg)
            .text_color(theme.danger)
    } else if primary {
        button.bg(theme.primary_bg).text_color(theme.primary_text)
    } else {
        button
            .border_1()
            .border_color(theme.border)
            .bg(theme.elevated_bg)
            .text_color(theme.text)
            .hover(|this| this.bg(theme.hover_bg))
    };

    button.into_any_element()
}

fn close_icon_button(
    id: &'static str,
    theme: AppTheme,
    on_click: impl Fn(&mut NuggetApp, &mut Context<NuggetApp>) + 'static,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    div()
        .id(id)
        .w(px(24.))
        .h(px(24.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(move |app, _, _, cx| on_click(app, cx)))
        .child(icon(IconName::X, 14., theme.text_muted))
        .into_any_element()
}

fn close_icon_button_with_window(
    id: &'static str,
    theme: AppTheme,
    on_click: impl Fn(&mut NuggetApp, &mut Window, &mut Context<NuggetApp>) + 'static,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    div()
        .id(id)
        .w(px(24.))
        .h(px(24.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(move |app, _, window, cx| on_click(app, window, cx)))
        .child(icon(IconName::X, 14., theme.text_muted))
        .into_any_element()
}

fn backdrop(panel: AnyElement, cx: &mut Context<NuggetApp>) -> AnyElement {
    div()
        .id("modal-backdrop")
        .occlude()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .bg(rgba(0x00000055))
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(|app, _, _, cx| {
            app.new_node = None;
            app.rename_target = None;
            app.synopsis_target = None;
            app.book_details_open = false;
            app.delete_target = None;
            app.note_dialog = None;
            app.note_delete = None;
            app.insert_picker = None;
            app.delete_book_open = false;
            app.progress_open = false;
            app.export_open = false;
            app.font_menu = None;
            if app.fonts_modal.take().is_some() {
                app.fonts_modal_token = app.fonts_modal_token.wrapping_add(1);
            }
            cx.notify();
        }))
        .child(
            div()
                .id("modal-panel")
                .occlude()
                .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                .child(panel),
        )
        .into_any_element()
}

fn count_descendants(node: &Node) -> usize {
    node.children
        .iter()
        .map(|child| 1 + count_descendants(child))
        .sum()
}

fn note_dialog(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let dialog = app.note_dialog?;
    let theme = app.theme;

    let (heading, subtitle, fields) = match dialog {
        NoteDialog::Research { .. } => (
            "Research source".to_string(),
            "Title, author and link for a source you are drawing on.".to_string(),
            research_fields(app, theme),
        ),
        NoteDialog::Idea { .. } => (
            "Idea".to_string(),
            "A quote, question or loose thought worth keeping.".to_string(),
            idea_fields(app, theme),
        ),
        NoteDialog::Codex { kind, .. } => (
            format!("{} entry", kind.label()),
            "Details for your story bible.".to_string(),
            codex_fields(app, theme, cx),
        ),
    };

    let creating = matches!(
        dialog,
        NoteDialog::Research { id: None }
            | NoteDialog::Idea { id: None }
            | NoteDialog::Codex { id: None, .. }
    );
    let action_label = if creating { "Add" } else { "Save" };
    let panel_width = if matches!(dialog, NoteDialog::Idea { .. }) {
        760.
    } else {
        460.
    };

    let panel = div()
        .w(px(panel_width))
        .p(px(18.))
        .rounded(px(12.))
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .font_family(theme.display_font())
                        .text_size(px(20.))
                        .font_weight(FontWeight::BOLD)
                        .child(heading),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .child(subtitle),
                ),
        )
        .child(fields)
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(dialog_button(
                    "note-cancel",
                    "Cancel",
                    false,
                    false,
                    theme,
                    move |app, cx| app.close_note_dialog(cx),
                    cx,
                ))
                .child(dialog_button(
                    "note-save",
                    action_label,
                    true,
                    false,
                    theme,
                    move |app, cx| app.save_note_dialog(cx),
                    cx,
                )),
        )
        .into_any_element();

    Some(backdrop(panel, cx))
}

fn note_delete_dialog(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let target = app.note_delete?;
    let theme = app.theme;
    let (label, name) = match target {
        NoteTarget::Research(id) => (
            "source",
            app.research
                .sources
                .iter()
                .find(|source| source.id == id)
                .map(|source| source.title.clone()),
        ),
        NoteTarget::Idea(id) => (
            "idea",
            app.ideas
                .ideas
                .iter()
                .find(|idea| idea.id == id)
                .map(|idea| idea_snippet(&idea.text)),
        ),
        NoteTarget::Codex(id) => (
            "entry",
            app.codex
                .entries
                .iter()
                .find(|entry| entry.id == id)
                .map(|entry| entry.name.clone()),
        ),
    };
    let name = name.unwrap_or_default();

    let body = if name.is_empty() {
        format!("This {label} will be removed. You can’t undo this.")
    } else {
        format!("“{name}” will be removed. You can’t undo this.")
    };

    let panel = div()
        .w(px(420.))
        .p(px(18.))
        .rounded(px(12.))
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .font_family(theme.display_font())
                .text_size(px(20.))
                .font_weight(FontWeight::BOLD)
                .child(format!("Delete {label}?")),
        )
        .child(
            div()
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(theme.text_muted)
                .child(body),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(dialog_button(
                    "note-delete-cancel",
                    "Cancel",
                    false,
                    false,
                    theme,
                    move |app, cx| app.cancel_note_delete(cx),
                    cx,
                ))
                .child(dialog_button(
                    "note-delete-confirm",
                    "Delete",
                    false,
                    true,
                    theme,
                    move |app, cx| app.confirm_note_delete(cx),
                    cx,
                )),
        )
        .into_any_element();

    Some(backdrop(panel, cx))
}

fn delete_book_dialog(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    if !app.delete_book_open {
        return None;
    }
    let theme = app.theme;
    let title = app
        .project
        .as_ref()
        .map(|project| project.book.title.clone())
        .unwrap_or_default();
    let body = if title.is_empty() {
        "This book and all of its files will be deleted from disk. This can’t be undone."
            .to_string()
    } else {
        format!("“{title}” and all of its files will be deleted from disk. This can’t be undone.")
    };

    let panel = div()
        .w(px(440.))
        .p(px(18.))
        .rounded(px(12.))
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .font_family(theme.display_font())
                .text_size(px(20.))
                .font_weight(FontWeight::BOLD)
                .child("Delete book?"),
        )
        .child(
            div()
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(theme.text_muted)
                .child(body),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(dialog_button(
                    "book-delete-cancel",
                    "Cancel",
                    false,
                    false,
                    theme,
                    move |app, cx| app.cancel_book_delete(cx),
                    cx,
                ))
                .child(dialog_button_with_window(
                    "book-delete-confirm",
                    "Delete book",
                    false,
                    true,
                    theme,
                    move |app, window, cx| app.confirm_book_delete(window, cx),
                    cx,
                )),
        )
        .into_any_element();

    Some(backdrop(panel, cx))
}

fn selection_menu(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let at = app.selection_menu?;
    let theme = app.theme;

    let has_selection = !app.editor.read(cx).selected_range().is_empty();
    let mut panel = div()
        .id("selection-menu")
        .w(px(216.))
        .p(px(4.))
        .rounded(px(9.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.elevated_bg)
        .flex()
        .flex_col()
        .gap(px(1.))
        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
        .occlude()
        .child(selection_group("AI ACTION", theme))
        .child(selection_item(
            "selection-proofread",
            "Proofread",
            None,
            theme,
            cx,
            |app, window, cx| app.start_proofread(window, cx),
        ))
        .child(selection_item(
            "selection-tighten",
            "Tighten",
            None,
            theme,
            cx,
            |app, _, cx| {
                let capture = app
                    .selection_capture
                    .clone()
                    .map(|capture| (capture.range, capture.text));
                app.assistant.update(cx, |assistant, cx| {
                    assistant.run_sidebar_with(Action::Tighten, capture, cx)
                });
                app.inspector_visible = true;
                app.focus_mode = false;
            },
        ))
        .child(selection_item(
            "selection-clarify",
            "Clarify",
            None,
            theme,
            cx,
            |app, _, cx| {
                let capture = app
                    .selection_capture
                    .clone()
                    .map(|capture| (capture.range, capture.text));
                app.assistant.update(cx, |assistant, cx| {
                    assistant.run_sidebar_with(Action::Clarify, capture, cx)
                });
                app.inspector_visible = true;
                app.focus_mode = false;
            },
        ))
        .child(selection_item(
            "selection-expand",
            "Expand",
            None,
            theme,
            cx,
            |app, _, cx| {
                let capture = app
                    .selection_capture
                    .clone()
                    .map(|capture| (capture.range, capture.text));
                app.assistant.update(cx, |assistant, cx| {
                    assistant.run_sidebar_with(Action::Expand, capture, cx)
                });
                app.inspector_visible = true;
                app.focus_mode = false;
            },
        ))
        .child(selection_item(
            "selection-ask",
            "Ask me questions",
            None,
            theme,
            cx,
            |app, _, cx| {
                let capture = app
                    .selection_capture
                    .clone()
                    .map(|capture| (capture.range, capture.text));
                app.assistant.update(cx, |assistant, cx| {
                    assistant.run_sidebar_with(Action::AskQuestions, capture, cx)
                });
                app.inspector_visible = true;
                app.focus_mode = false;
            },
        ))
        .child(selection_divider(theme));

    if has_selection {
        panel = panel
            .child(selection_item(
                "selection-copy",
                "Copy",
                Some("⌘C"),
                theme,
                cx,
                |app, window, cx| {
                    app.editor.update(cx, |editor, cx| {
                        editor.copy_selection(cx);
                        editor.focus(window, cx);
                    });
                },
            ))
            .child(selection_item(
                "selection-cut",
                "Cut",
                Some("⌘X"),
                theme,
                cx,
                |app, window, cx| {
                    app.editor.update(cx, |editor, cx| {
                        editor.cut_selection(window, cx);
                        editor.focus(window, cx);
                    });
                },
            ));
    }

    panel = panel
        .child(selection_item(
            "selection-paste",
            "Paste",
            Some("⌘V"),
            theme,
            cx,
            |app, window, cx| {
                app.editor.update(cx, |editor, cx| {
                    editor.paste_clipboard(window, cx);
                    editor.focus(window, cx);
                });
            },
        ))
        .child(selection_divider(theme))
        .child(selection_item(
            "selection-read-aloud",
            "Read aloud",
            Some("⌥⌘R"),
            theme,
            cx,
            |app, _, cx| {
                // A selection is read on its own; otherwise from here on.
                let range = app
                    .selection_capture
                    .as_ref()
                    .filter(|capture| !capture.text.trim().is_empty())
                    .map(|capture| capture.range.clone());
                app.selection_menu = None;
                app.selection_capture = None;
                match range {
                    Some(range) => app.speak_selection(Some(range), cx),
                    None => app.read_aloud_here(cx),
                }
            },
        ));

    Some(
        div()
            .id("selection-menu-layer")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_click(cx.listener(|app, _, _, cx| {
                app.selection_menu = None;
                app.selection_capture = None;
                cx.notify();
            }))
            .occlude()
            .child(deferred(
                anchored()
                    .snap_to_window()
                    .position(point(at.x, at.y + px(4.)))
                    .child(panel),
            ))
            .into_any_element(),
    )
}

fn selection_item(
    id: &'static str,
    label: &'static str,
    shortcut: Option<&'static str>,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
    action: impl Fn(&mut NuggetApp, &mut Window, &mut Context<NuggetApp>) + 'static,
) -> AnyElement {
    let mut row = div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(18.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(6.))
        .text_size(px(12.5))
        .text_color(theme.text)
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(move |app, _, window, cx| {
            app.selection_menu = None;
            action(app, window, cx);
            cx.notify();
        }))
        .child(label);
    if let Some(shortcut) = shortcut {
        row = row.child(
            div()
                .text_size(px(11.))
                .text_color(theme.text_faint)
                .child(shortcut),
        );
    }
    row.into_any_element()
}

fn selection_group(label: &'static str, theme: AppTheme) -> AnyElement {
    div()
        .px(px(10.))
        .pt(px(6.))
        .pb(px(3.))
        .text_size(px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_faint)
        .child(label)
        .into_any_element()
}

fn selection_divider(theme: AppTheme) -> AnyElement {
    div()
        .h(px(1.))
        .mx(px(6.))
        .my(px(2.))
        .bg(theme.border)
        .into_any_element()
}

fn proofread_card(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let session = app.proofread.as_ref()?;
    let index = session.active?;
    let correction = session.corrections.get(index)?;
    if correction.status != CorrectionStatus::Pending {
        return None;
    }
    let theme = app.theme;
    let bounds = app.editor.read(cx).selection_bounds(&correction.range);
    let at = bounds
        .map(|bounds| point(bounds.origin.x, bounds.bottom() + px(8.)))
        .unwrap_or_else(|| point(px(360.), px(220.)));

    let mut panel = div()
        .id("proofread-card")
        .w(px(320.))
        .p(px(11.))
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.elevated_bg)
        .flex()
        .flex_col()
        .gap(px(7.))
        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
        .occlude()
        .child(
            div()
                .text_size(px(9.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_faint)
                .child(format!(
                    "PROOFREAD · CORRECTION {} OF {}",
                    index + 1,
                    session.corrections.len()
                )),
        )
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .text_color(theme.danger)
                        .line_through()
                        .child(correction.original.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(theme.text_faint)
                        .child("→"),
                )
                .child(
                    div()
                        .px(px(3.))
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .text_color(theme.text)
                        .bg(theme.accent_soft)
                        .child(correction.corrected.clone()),
                ),
        );
    if !correction.reason.is_empty() {
        panel = panel.child(
            div()
                .text_size(px(10.5))
                .text_color(theme.text_muted)
                .child(correction.reason.clone()),
        );
    }
    let actions = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .id("proofread-accept")
                .px(px(10.))
                .py(px(5.))
                .rounded(px(7.))
                .bg(theme.primary_bg)
                .text_color(theme.primary_text)
                .text_size(px(11.5))
                .cursor_pointer()
                .on_click(
                    cx.listener(move |app, _, window, cx| app.proofread_accept(index, window, cx)),
                )
                .child("Accept"),
        )
        .child(
            div()
                .id("proofread-reject")
                .px(px(10.))
                .py(px(5.))
                .rounded(px(7.))
                .border_1()
                .border_color(theme.border)
                .text_size(px(11.5))
                .text_color(theme.text)
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover_bg))
                .on_click(cx.listener(move |app, _, _, cx| app.proofread_reject(index, cx)))
                .child("Reject"),
        );
    panel = panel.child(actions);

    Some(deferred(anchored().snap_to_window().position(at).child(panel)).into_any_element())
}

fn inline_review(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let review = app.inline_review.clone()?;
    let theme = app.theme;
    let bounds = app.editor.read(cx).selection_bounds(&review.range);
    let at = bounds
        .map(|bounds| point(bounds.origin.x, bounds.bottom() + px(8.)))
        .unwrap_or_else(|| point(px(360.), px(220.)));

    let mut panel = div()
        .id("inline-review")
        .w(px(380.))
        .p(px(12.))
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.elevated_bg)
        .flex()
        .flex_col()
        .gap(px(8.))
        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()));

    if review.running {
        panel = panel.child(
            div()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child("Rewriting…"),
        );
    } else if let Some(error) = &review.error {
        panel = panel.child(
            div()
                .text_size(px(12.))
                .text_color(theme.danger)
                .child(error.clone()),
        );
    } else {
        panel = panel
            .child(
                div()
                    .text_size(px(9.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_faint)
                    .child(format!(
                        "AI REWRITE · {}",
                        review.action.replace('_', " ").to_uppercase()
                    )),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .line_height(px(18.))
                    .text_color(theme.danger)
                    .line_through()
                    .child(review.original.clone()),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .line_height(px(18.))
                    .text_color(theme.text)
                    .bg(theme.accent_soft)
                    .child(review.replacement.clone()),
            );
        if !review.reason.is_empty() {
            panel = panel.child(
                div()
                    .text_size(px(10.5))
                    .text_color(theme.text_muted)
                    .child(review.reason.clone()),
            );
        }
    }

    let mut actions = div().flex().items_center().gap(px(8.));
    if !review.running && review.error.is_none() {
        actions = actions.child(
            div()
                .id("inline-accept")
                .px(px(10.))
                .py(px(5.))
                .rounded(px(7.))
                .bg(theme.primary_bg)
                .text_color(theme.primary_text)
                .text_size(px(11.5))
                .cursor_pointer()
                .on_click(cx.listener(|app, _, window, cx| app.accept_inline(window, cx)))
                .child("Accept"),
        );
    }
    actions = actions.child(
        div()
            .id("inline-reject")
            .px(px(10.))
            .py(px(5.))
            .rounded(px(7.))
            .border_1()
            .border_color(theme.border)
            .text_size(px(11.5))
            .text_color(theme.text)
            .cursor_pointer()
            .hover(|this| this.bg(theme.hover_bg))
            .on_click(cx.listener(|app, _, _, cx| app.reject_inline(cx)))
            .child("Reject"),
    );
    panel = panel.child(actions);

    Some(deferred(anchored().snap_to_window().position(at).child(panel)).into_any_element())
}

fn insert_picker_popover(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let picker = app.insert_picker.clone()?;
    let kind = picker.kind;
    let theme = app.theme;
    let (title, subtitle, tab, tab_label) = match kind {
        InsertKind::Research => (
            "Cite a source",
            "Insert a citation at the caret.",
            CenterTab::Research,
            "Open Research",
        ),
        InsertKind::Idea => (
            "Insert idea",
            "Pull an idea from the board into the manuscript.",
            CenterTab::Ideas,
            "Open Ideas",
        ),
        InsertKind::Codex => (
            "Insert codex entry",
            "Reference a character, place or object.",
            CenterTab::Codex,
            "Open Codex",
        ),
    };

    let query = app
        .insert_picker_search
        .read(cx)
        .text()
        .to_string()
        .trim()
        .to_lowercase();

    let mut list = div()
        .id("insert-picker-list")
        .flex()
        .flex_col()
        .gap(px(6.))
        .max_h(px(320.))
        .overflow_y_scroll();

    let empty = match kind {
        InsertKind::Research => app.research.sources.is_empty(),
        InsertKind::Idea => app.ideas.ideas.is_empty(),
        InsertKind::Codex => app.codex.entries.is_empty(),
    };
    if empty {
        list = list.child(
            div()
                .py(px(22.))
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child(match kind {
                    InsertKind::Research => "No sources yet. Add one in Research first.",
                    InsertKind::Idea => "No ideas yet. Capture one in Ideas first.",
                    InsertKind::Codex => "No codex entries yet. Add one in Codex first.",
                }),
        );
    }

    let mut results = 0usize;

    match kind {
        InsertKind::Research => {
            for (index, source) in app.research.sources.iter().enumerate() {
                let matches = query.is_empty()
                    || source.short_label().to_lowercase().contains(&query)
                    || source.title.to_lowercase().contains(&query)
                    || source.url.to_lowercase().contains(&query)
                    || source.authors.iter().any(|author| {
                        author.family.to_lowercase().contains(&query)
                            || author.given.to_lowercase().contains(&query)
                    });
                if !matches {
                    continue;
                }
                results += 1;
                let id = source.id;
                let title = source.short_label();
                let detail = if source.title.is_empty() {
                    "Source".to_string()
                } else {
                    source.title.clone()
                };
                list = list.child(picker_row(
                    ("insert-research", index),
                    IconName::BookOpenText,
                    title,
                    detail,
                    theme,
                    cx,
                    move |app, window, cx| app.insert_research(id, window, cx),
                ));
            }
        }
        InsertKind::Idea => {
            for (index, idea) in app.ideas.ideas.iter().enumerate() {
                if !query.is_empty() && !idea.text.to_lowercase().contains(&query) {
                    continue;
                }
                results += 1;
                let id = idea.id;
                let lines = idea_plain_lines(&idea.text);
                let title = lines
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "Untitled idea".to_string());
                let detail = lines.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
                list = list.child(picker_row(
                    ("insert-idea", index),
                    IconName::Lightbulb,
                    title,
                    detail,
                    theme,
                    cx,
                    move |app, window, cx| app.insert_idea(id, window, cx),
                ));
            }
        }
        InsertKind::Codex => {
            for (index, entry) in app.codex.entries.iter().enumerate() {
                let matches = query.is_empty()
                    || entry.name.to_lowercase().contains(&query)
                    || entry.description.to_lowercase().contains(&query)
                    || entry.kind.label().to_lowercase().contains(&query)
                    || entry
                        .aliases
                        .iter()
                        .any(|alias| alias.to_lowercase().contains(&query));
                if !matches {
                    continue;
                }
                results += 1;
                let id = entry.id;
                let title = entry.name.clone();
                let detail = if entry.description.is_empty() {
                    entry.kind.label().to_string()
                } else {
                    format!("{} · {}", entry.kind.label(), entry.description)
                };
                list = list.child(picker_row(
                    ("insert-codex", index),
                    IconName::BookMarked,
                    title,
                    detail,
                    theme,
                    cx,
                    move |app, window, cx| app.insert_codex(id, window, cx),
                ));
            }
        }
    }

    if !empty && results == 0 {
        list = list.child(
            div()
                .py(px(22.))
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child(format!("No matches for “{query}”.")),
        );
    }

    let panel = div()
        .id("insert-picker-panel")
        .w(px(380.))
        .max_h(px(520.))
        .p(px(14.))
        .rounded(px(10.))
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(10.))
        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
        .occlude()
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .font_family(theme.display_font())
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .child(subtitle),
                        ),
                )
                .child(close_icon_button_with_window(
                    "insert-picker-close",
                    theme,
                    |app, window, cx| app.close_insert_picker(window, cx),
                    cx,
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(8.))
                .bg(theme.field_bg)
                .border_1()
                .border_color(theme.border)
                .child(icon(IconName::Search, 14., theme.text_muted))
                .child(
                    Input::new(&app.insert_picker_search)
                        .appearance(false)
                        .bordered(false)
                        .w_full()
                        .text_size(px(12.5)),
                ),
        )
        .child(list)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(dialog_button_with_window(
                    "insert-picker-tab",
                    tab_label,
                    false,
                    false,
                    theme,
                    move |app, window, cx| {
                        app.center_tab = tab;
                        app.close_insert_picker(window, cx);
                    },
                    cx,
                ))
                .child(dialog_button_with_window(
                    "insert-picker-cancel",
                    "Cancel",
                    false,
                    false,
                    theme,
                    |app, window, cx| app.close_insert_picker(window, cx),
                    cx,
                )),
        );

    let at = picker.at;
    Some(
        div()
            .id("insert-popover-layer")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_click(cx.listener(|app, _, window, cx| {
                app.close_insert_picker(window, cx);
            }))
            .occlude()
            .child(deferred(
                anchored()
                    .snap_to_window()
                    .position(point(at.x, at.y + px(28.)))
                    .child(panel),
            ))
            .into_any_element(),
    )
}

fn picker_row(
    id: (&'static str, usize),
    icon_name: IconName,
    title: String,
    detail: String,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
    on_click: impl Fn(&mut NuggetApp, &mut Window, &mut Context<NuggetApp>) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(12.))
        .w_full()
        .px(px(12.))
        .py(px(10.))
        .rounded(px(9.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.elevated_bg)
        .cursor_pointer()
        .hover(move |this| this.bg(theme.hover_bg))
        .on_click(cx.listener(move |app, _, window, cx| on_click(app, window, cx)))
        .child(
            div()
                .w(px(28.))
                .h(px(28.))
                .rounded(px(7.))
                .bg(theme.accent_soft)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(icon_name, 14., theme.accent)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text)
                        .truncate()
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.text_muted)
                        .truncate()
                        .child(detail),
                ),
        )
        .into_any_element()
}

fn font_menu_overlay(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let menu = app.font_menu?;
    let theme = app.theme;
    let kind = menu.kind;
    let query = app.font_search_input.read(cx).text().to_string();
    let query = query.trim().to_lowercase();
    let current = kind.get(&app.settings.typography).to_string();

    let more = div()
        .id("font-menu-more")
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(6.))
        .text_size(px(12.5))
        .text_color(theme.text)
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(move |app, _, window, cx| {
            cx.stop_propagation();
            app.open_fonts_modal(kind, window, cx);
        }))
        .child(icon(IconName::Plus, 14., theme.text_muted))
        .child("More fonts…");

    let search = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(8.))
        .py(px(5.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.field_bg)
        .child(icon(IconName::Search, 14., theme.text_muted))
        .child(
            Input::new(&app.font_search_input)
                .appearance(false)
                .bordered(false)
                .w_full()
                .text_size(px(12.5)),
        );

    let mut list = div()
        .id("font-menu-list")
        .max_h(px(300.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(2.));

    let bundled: Vec<&str> = crate::settings::fonts(kind)
        .iter()
        .copied()
        .filter(|font| query.is_empty() || font.to_lowercase().contains(&query))
        .collect();
    for (ix, font) in bundled.iter().enumerate() {
        let label = font.to_string();
        let selected = current == label;
        let click_label = label.clone();
        let mut row = div()
            .id(("font-bundled", ix))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(6.))
            .text_size(px(12.5))
            .text_color(theme.text)
            .cursor_pointer()
            .hover(|this| this.bg(theme.hover_bg))
            .on_click(cx.listener(move |app, _, _, cx| {
                app.font_menu = None;
                app.set_font(kind, &click_label, cx);
                cx.notify();
            }))
            .child(div().flex_1().min_w_0().truncate().child(label));
        if selected {
            row = row
                .bg(theme.selected_bg)
                .child(icon(IconName::Check, 14., theme.accent));
        }
        list = list.child(row);
    }

    let added: Vec<crate::font_library::LibraryFont> = crate::font_library::for_role(kind.role())
        .into_iter()
        .filter(|font| query.is_empty() || font.meta.family.to_lowercase().contains(&query))
        .collect();
    if !added.is_empty() {
        list = list.child(
            div()
                .px(px(10.))
                .pt(px(5.))
                .pb(px(2.))
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_faint)
                .child("Added"),
        );
        for (ix, font) in added.iter().enumerate() {
            let family = font.meta.family.clone();
            let label = kind.downloaded_label(&family);
            let selected = current == label;
            let click_family = family.clone();
            let mut row = div()
                .id(("font-added", ix))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(6.))
                .text_size(px(12.5))
                .text_color(theme.text)
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover_bg))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.font_menu = None;
                    let label = kind.downloaded_label(&click_family);
                    app.set_font(kind, &label, cx);
                    cx.notify();
                }))
                .child(div().flex_1().min_w_0().truncate().child(label));
            if selected {
                row = row
                    .bg(theme.selected_bg)
                    .child(icon(IconName::Check, 14., theme.accent));
            }
            list = list.child(row);
        }
    }

    if bundled.is_empty() && added.is_empty() {
        list = list.child(
            div()
                .px(px(10.))
                .py(px(8.))
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child("No fonts found"),
        );
    }

    let panel = div()
        .id("font-menu-panel")
        .w(px(260.))
        .p(px(6.))
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.card_bg)
        .flex()
        .flex_col()
        .gap(px(4.))
        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
        .child(search)
        .child(more)
        .child(list);

    Some(
        div()
            .id("font-menu-layer")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_click(cx.listener(|app, _, _, cx| {
                app.font_menu = None;
                cx.notify();
            }))
            .child(deferred(
                anchored()
                    .snap_to_window()
                    .anchor(Anchor::TopLeft)
                    .attach(menu.anchor, Anchor::BottomLeft)
                    .offset(point(px(0.), px(4.)))
                    .child(panel),
            ))
            .into_any_element(),
    )
}

fn fonts_modal(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let (kind, downloading, errors) = {
        let modal = app.fonts_modal.as_ref()?;
        (modal.kind, modal.downloading.clone(), modal.errors.clone())
    };
    let theme = app.theme;
    let role = kind.role();
    let query = app.fonts_modal_search.read(cx).text().to_string();
    let query = query.trim().to_lowercase();
    let installed = crate::font_library::installed();
    let installed_families: HashSet<String> = installed
        .iter()
        .map(|font| font.meta.family.to_lowercase())
        .collect();

    let mut rows: Vec<nugget_core::CatalogueFont> = Vec::new();
    let mut listed: HashSet<String> = HashSet::new();
    if let Some(catalogue) = app.fonts_catalogue.as_ref() {
        for font in catalogue {
            if !font.available_for(role) {
                continue;
            }
            if !query.is_empty() && !font.family.to_lowercase().contains(&query) {
                continue;
            }
            if listed.insert(font.family.to_lowercase()) {
                rows.push(font.clone());
            }
        }
    }
    for font in &installed {
        if !font.meta.available_for(role) {
            continue;
        }
        if !query.is_empty() && !font.meta.family.to_lowercase().contains(&query) {
            continue;
        }
        if listed.insert(font.meta.family.to_lowercase()) {
            rows.push(font.meta.clone());
        }
    }
    rows.sort_by(|a, b| a.family.to_lowercase().cmp(&b.family.to_lowercase()));

    let mut list = div()
        .id("fonts-modal-list")
        .max_h(px(420.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(2.));

    if downloading.is_none() && app.fonts_catalogue_loading {
        list = list.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(8.))
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(
                    Spinner::new()
                        .with_size(Size::Small)
                        .color(theme.text_muted),
                )
                .child("Loading fonts…"),
        );
    }

    for (ix, font) in rows.iter().enumerate() {
        let family = font.family.clone();
        let is_installed = installed_families.contains(&family.to_lowercase());
        let is_downloading = downloading
            .as_deref()
            .is_some_and(|name| name.eq_ignore_ascii_case(&family));
        let error = errors.get(&family).cloned();
        let preview_url = font.preview_url();
        let download_family = family.clone();
        let check_family = family.clone();

        let preview = div()
            .id(("fonts-preview", ix))
            .w(px(28.))
            .h(px(28.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|this| this.bg(theme.hover_bg))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new("Preview on Google Fonts")
                    .build(window, cx)
            })
            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&preview_url)))
            .child(icon(IconName::ExternalLink, 15., theme.text_muted));

        let action: AnyElement = if is_downloading {
            div()
                .w(px(28.))
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Spinner::new()
                        .with_size(Size::Small)
                        .color(theme.text_muted),
                )
                .into_any_element()
        } else if is_installed {
            let tooltip = format!("Use for {}", kind.label());
            div()
                .id(("fonts-use", ix))
                .w(px(28.))
                .h(px(28.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover_bg))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
                })
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.use_downloaded_font(kind, &check_family, cx);
                }))
                .child(icon(IconName::Check, 15., theme.accent))
                .into_any_element()
        } else {
            let tooltip = format!("Download and use for {}", kind.label());
            div()
                .id(("fonts-download", ix))
                .w(px(28.))
                .h(px(28.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover_bg))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
                })
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.download_font(&download_family, kind, cx);
                }))
                .child(icon(IconName::Download, 15., theme.text_muted))
                .into_any_element()
        };

        let mut text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(1.))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(theme.text)
                    .truncate()
                    .child(family),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(theme.text_faint)
                    .child(font.category.label()),
            );
        if let Some(error) = error {
            text = text.child(
                div()
                    .text_size(px(11.))
                    .text_color(theme.danger)
                    .child(error),
            );
        }

        list = list.child(
            div()
                .id(("fonts-row", ix))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(8.))
                .hover(|this| this.bg(theme.hover_bg))
                .child(text)
                .child(preview)
                .child(action),
        );
    }

    let mut panel = div()
        .w(px(520.))
        .max_h(px(640.))
        .p(px(18.))
        .rounded(px(12.))
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .font_family(theme.display_font())
                        .text_size(px(20.))
                        .font_weight(FontWeight::BOLD)
                        .child(format!("More fonts for {}", kind.label())),
                )
                .child(close_icon_button(
                    "fonts-modal-close",
                    theme,
                    |app, cx| app.close_fonts_modal(cx),
                    cx,
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(8.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.field_bg)
                .child(icon(IconName::Search, 15., theme.text_muted))
                .child(
                    Input::new(&app.fonts_modal_search)
                        .appearance(false)
                        .bordered(false)
                        .w_full()
                        .text_size(px(13.)),
                ),
        );

    if app.fonts_catalogue_unavailable && !app.fonts_catalogue_loading {
        panel = panel.child(
            div()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(crate::font_library::OFFLINE_MESSAGE),
        );
    }

    panel = panel.child(list);
    Some(backdrop(panel.into_any_element(), cx))
}

fn progress_dialog(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    if !app.progress_open {
        return None;
    }
    let theme = app.theme;
    let today = chrono::Local::now().date_naive();
    let book_words = app.live_book_words(cx);
    let goal = app.settings.daily_goal.max(1);
    let days = app
        .word_log
        .daily_words(today, book_words)
        .into_iter()
        .take(60)
        .collect::<Vec<_>>();
    let today_words = days.first().map_or(0, |(_, words)| *words);
    let title = app
        .project
        .as_ref()
        .map(|project| project.book.title.clone())
        .unwrap_or_default();
    let fraction = today_words as f32 / goal as f32;

    let mut rows = div().flex().flex_col().gap(px(2.));
    for (date, words) in days.iter() {
        let label = if *date == today {
            "Today".to_string()
        } else if Some(*date) == today.pred_opt() {
            "Yesterday".to_string()
        } else {
            date.format("%-d %b %Y").to_string()
        };
        let day_fraction = *words as f32 / goal as f32;
        rows = rows.child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(2.))
                .py(px(5.))
                .child(
                    div()
                        .w(px(110.))
                        .text_size(px(12.))
                        .text_color(if *date == today {
                            theme.text
                        } else {
                            theme.text_muted
                        })
                        .child(label),
                )
                .child(
                    div()
                        .flex_1()
                        .child(progress_bar(day_fraction, theme.border, theme.accent)),
                )
                .child(
                    div()
                        .w(px(64.))
                        .flex()
                        .justify_end()
                        .text_size(px(11.5))
                        .text_color(theme.text_muted)
                        .child(util::format_count(*words)),
                ),
        );
    }

    let mut panel = div()
        .w(px(480.))
        .max_h(px(620.))
        .p(px(18.))
        .rounded(px(12.))
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .font_family(theme.display_font())
                                .text_size(px(20.))
                                .font_weight(FontWeight::BOLD)
                                .child("Writing progress"),
                        )
                        .child(div().text_size(px(12.)).text_color(theme.text_muted).child(
                            format!("{title} · {} words total", util::format_count(book_words)),
                        )),
                )
                .child(close_icon_button(
                    "progress-close",
                    theme,
                    move |app, cx| app.close_progress(cx),
                    cx,
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .font_family(theme.display_font())
                        .text_size(px(32.))
                        .child(util::format_count(today_words)),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .child(format!("of {} words today", util::format_count(goal))),
                )
                .child(progress_bar(fraction, theme.border, theme.accent)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_faint)
                        .child("RECENT DAYS"),
                )
                .child(
                    div()
                        .id("progress-days")
                        .max_h(px(340.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .child(rows),
                ),
        );

    if days.len() <= 1 {
        panel = panel.child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_faint)
                .child("Daily history builds up as you write and save."),
        );
    }

    Some(backdrop(panel.into_any_element(), cx))
}

fn export_dialog(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    if !app.export_open {
        return None;
    }
    let theme = app.theme;
    let Some(project) = app.project.as_ref() else {
        return None;
    };
    let title = project.book.title.clone();
    let template = project.template.name.clone();
    let unit_kind = project.template.unit_kind();
    let chapters = project
        .outline()
        .iter()
        .filter(|(_, node)| node.kind == unit_kind)
        .count();
    let unit_label = project.template.label_for(unit_kind);
    let unit_word = if chapters == 1 {
        unit_label
    } else {
        format!("{unit_label}s")
    };
    let book_words = app.live_book_words(cx);
    let selected = app.export_format;
    let tag_export = project.book.tag_export;
    let busy = app.export_busy;
    let stem = util::sanitize_filename(&title);
    let destination = format!("exports/{stem}.{}", selected.extension());
    let note = app.export_note.clone();

    let mut formats = div().grid().grid_cols(2).gap(px(10.));
    let offered = ExportFormat::for_template(&project.template.id);
    for (index, format) in offered.iter().copied().enumerate() {
        let active = format == selected;
        formats = formats.child(
            div()
                .id(("export-format", index))
                .flex()
                .items_start()
                .gap(px(8.))
                .p(px(12.))
                .rounded(px(9.))
                .border_1()
                .border_color(if active { theme.accent } else { theme.border })
                .bg(if active {
                    theme.accent_soft
                } else {
                    theme.elevated_bg
                })
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| app.set_export_format(format, cx)))
                .child(icon(
                    if active {
                        IconName::SquareCheck
                    } else {
                        IconName::Square
                    },
                    15.,
                    if active {
                        theme.accent
                    } else {
                        theme.text_faint
                    },
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(format.label()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .line_height(px(15.))
                                .text_color(theme.text_muted)
                                .child(format.detail()),
                        ),
                ),
        );
    }

    let mut panel = div()
        .w(px(560.))
        .max_h(px(640.))
        .p(px(18.))
        .rounded(px(12.))
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .font_family(theme.display_font())
                                .text_size(px(20.))
                                .font_weight(FontWeight::BOLD)
                                .child("Export manuscript"),
                        )
                        .child(div().text_size(px(12.)).text_color(theme.text_muted).child(
                            format!(
                                "{title} · {template} · {chapters} {unit_word} · {} words",
                                util::format_count(book_words)
                            ),
                        )),
                )
                .child(close_icon_button(
                    "export-close",
                    theme,
                    move |app, cx| app.close_export_dialog(cx),
                    cx,
                )),
        )
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_faint)
                .child("FORMAT · ONE AT A TIME"),
        )
        .child(formats)
        .child(div().h(px(1.)).bg(theme.border))
        .child(crate::book_details::generated_pages_row(app, cx))
        .child(div().h(px(1.)).bg(theme.border))
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_faint)
                .child("EXPRESSION TAGS"),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child({
                    let mut modes = div().flex().flex_wrap().items_center().gap(px(8.));
                    for (index, mode) in TagExportMode::ALL.into_iter().enumerate() {
                        let active = mode == tag_export;
                        modes = modes.child(
                            div()
                                .id(("export-tag-mode", index))
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .px(px(10.))
                                .py(px(6.))
                                .rounded(px(7.))
                                .border_1()
                                .border_color(if active { theme.accent } else { theme.border })
                                .bg(if active {
                                    theme.accent_soft
                                } else {
                                    theme.elevated_bg
                                })
                                .text_size(px(12.))
                                .text_color(if active { theme.text } else { theme.text_muted })
                                .cursor_pointer()
                                .on_click(
                                    cx.listener(move |app, _, _, cx| app.set_tag_export(mode, cx)),
                                )
                                .child(icon(
                                    if active {
                                        IconName::SquareCheck
                                    } else {
                                        IconName::Square
                                    },
                                    13.,
                                    if active {
                                        theme.accent
                                    } else {
                                        theme.text_faint
                                    },
                                ))
                                .child(mode.label()),
                        );
                    }
                    modes
                })
                .child(
                    div()
                        .text_size(px(11.))
                        .line_height(px(15.))
                        .text_color(theme.text_faint)
                        .child(tag_export.detail()),
                ),
        )
        .child(div().h(px(1.)).bg(theme.border))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .child(format!("Saves to {destination}")),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(theme.text_faint)
                        .child("A snapshot is saved with every export."),
                ),
        );

    if let Some(note) = note {
        panel = panel.child(
            div()
                .text_size(px(11.5))
                .text_color(if busy { theme.text_muted } else { theme.danger })
                .child(note),
        );
    }

    let mut footer = div().flex().items_center().justify_between().gap(px(8.));
    if busy {
        footer = footer.child(div());
    } else {
        footer = footer.child(
            div()
                .id("export-package")
                .text_size(px(11.5))
                .text_color(theme.accent)
                .underline()
                .cursor_pointer()
                .on_click(
                    cx.listener(|app, _, window, cx| app.export_package_from_dialog(window, cx)),
                )
                .child("Share .nugget package…"),
        );
    }
    footer = footer.child(
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(dialog_button(
                "export-cancel",
                "Cancel",
                false,
                false,
                theme,
                move |app, cx| app.close_export_dialog(cx),
                cx,
            ))
            .child(
                div()
                    .id("export-run")
                    .px(px(16.))
                    .py(px(8.))
                    .rounded(px(7.))
                    .bg(if busy { theme.border } else { theme.primary_bg })
                    .text_color(if busy {
                        theme.text_muted
                    } else {
                        theme.primary_text
                    })
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, window, cx| app.export_selected(window, cx)))
                    .child(if busy {
                        "Exporting…".to_string()
                    } else {
                        format!("Export {}", selected.label())
                    }),
            ),
    );
    panel = panel.child(footer);

    Some(backdrop(panel.into_any_element(), cx))
}

fn research_fields(app: &NuggetApp, theme: AppTheme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(text_field("Title", &app.note_title_input, theme))
        .child(text_field("Author", &app.note_author_input, theme))
        .child(text_field("URL", &app.note_url_input, theme))
        .into_any_element()
}

fn idea_fields(app: &NuggetApp, theme: AppTheme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .rounded(px(8.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.field_bg)
                .child(app.note_idea_toolbar.clone())
                .child(div().h(px(300.)).child(app.note_idea_editor.clone())),
        )
        .into_any_element()
}

fn codex_fields(app: &NuggetApp, theme: AppTheme, cx: &mut Context<NuggetApp>) -> AnyElement {
    let thumb = app.note_image.as_ref().map(|path| {
        let image_path = app
            .project
            .as_ref()
            .map(|project| project.root().join(path))
            .unwrap_or_else(|| PathBuf::from(path));
        div()
            .w(px(56.))
            .h(px(56.))
            .rounded(px(8.))
            .overflow_hidden()
            .border_1()
            .border_color(theme.border)
            .bg(theme.field_bg)
            .child(
                img(image_path)
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Cover),
            )
    });

    let mut buttons = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(dialog_button_with_window(
            if app.note_image.is_some() {
                "codex-image-replace"
            } else {
                "codex-image-choose"
            },
            if app.note_image.is_some() {
                "Replace"
            } else {
                "Choose image"
            },
            false,
            false,
            theme,
            |app, window, cx| app.pick_codex_image(window, cx),
            cx,
        ));
    if app.note_image.is_some() {
        buttons = buttons.child(dialog_button(
            "codex-image-remove",
            "Remove",
            false,
            false,
            theme,
            |app, cx| app.clear_codex_image(cx),
            cx,
        ));
    }

    let mut image_row = div().flex().items_center().gap(px(10.));
    if let Some(thumb) = thumb {
        image_row = image_row.child(thumb);
    }
    image_row = image_row.child(buttons);

    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(text_field("Name", &app.note_name_input, theme))
        .child(text_field("Aliases", &app.note_aliases_input, theme))
        .child(textarea_field(
            "Description",
            &app.note_description_input,
            theme,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(field_label("Image (optional)", theme))
                .child(image_row),
        )
        .into_any_element()
}

fn text_field(label: &'static str, input: &Entity<InputState>, theme: AppTheme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(field_label(label, theme))
        .child(
            div()
                .px(px(10.))
                .py(px(6.))
                .rounded(px(8.))
                .bg(theme.field_bg)
                .border_1()
                .border_color(theme.border)
                .child(
                    Input::new(input)
                        .appearance(false)
                        .bordered(false)
                        .w_full()
                        .text_size(px(13.)),
                ),
        )
        .into_any_element()
}

fn textarea_field(
    label: &'static str,
    input: &Entity<TextareaState>,
    theme: AppTheme,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(field_label(label, theme))
        .child(
            div()
                .px(px(10.))
                .py(px(6.))
                .rounded(px(8.))
                .bg(theme.field_bg)
                .border_1()
                .border_color(theme.border)
                .child(
                    Textarea::new(input)
                        .appearance(false)
                        .bordered(false)
                        .w_full()
                        .text_size(px(13.)),
                ),
        )
        .into_any_element()
}

fn field_label(label: &'static str, theme: AppTheme) -> AnyElement {
    div()
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_faint)
        .child(label)
        .into_any_element()
}

/// Plain-text lines of an idea, with Markdown syntax and diagram paths removed.
fn idea_plain_lines(text: &str) -> Vec<String> {
    let plain = match convert::from_markdown(text) {
        Ok(doc) => convert::to_plain_text(&doc),
        Err(_) => text.to_string(),
    };
    plain
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("[diagram: "))
        .map(str::to_string)
        .collect()
}

fn idea_snippet(text: &str) -> String {
    let lines = idea_plain_lines(text);
    let first = lines.first().map(String::as_str).unwrap_or("");
    let mut snippet: String = first.chars().take(48).collect();
    if first.chars().count() > 48 {
        snippet.push('…');
    }
    snippet
}
