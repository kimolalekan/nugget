//! The project screen: top bar, manuscript rail, chapter page and assistant.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use nugget_core::NodeKind;

use crate::OpenKeys;
use crate::app::NuggetApp;
use crate::components::{TOP_BAR_INSET, icon, pill};
use crate::routes::CenterTab;
use crate::util;

use super::{binder, center, inspector};

pub fn render(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;
    let Some(_project) = app.project.as_ref() else {
        return div().into_any_element();
    };
    let chapter_words = app.editor.read(cx).word_count() as u32;

    let top = top_bar(app, cx);
    let listen = super::narration::listen_bar(app, cx);
    let status = status_bar(app, chapter_words);

    let mut main = div().flex_1().min_h_0().flex();
    if !app.focus_mode {
        main = main.child(binder::render(app, cx));
    }
    main = main.child(center::render(app, cx));
    if app.inspector_visible && !app.focus_mode {
        main = main.child(inspector::render(app, cx));
    }

    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(theme.chrome_bg)
        .text_color(theme.text)
        .font_family(theme.ui_font())
        .child(top)
        .child(main)
        .children(listen)
        .child(status)
        .into_any_element()
}

fn top_bar(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;

    let (book_title, template_name, template_id, save_label) = match app.project.as_ref() {
        Some(project) => (
            project.book.title.clone(),
            project.template.name.clone(),
            project.template.id.clone(),
            app.status.clone(),
        ),
        None => (
            String::new(),
            String::new(),
            String::new(),
            app.status.clone(),
        ),
    };

    let left = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(pill(template_name, theme.accent_soft, theme.accent))
        .child(
            div()
                .id("book-switcher")
                .flex()
                .items_center()
                .gap(px(3.))
                .px(px(4.))
                .py(px(2.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover_bg))
                .on_click(cx.listener(|app, _, window, cx| app.open_book_menu(window, cx)))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text)
                        .child(book_title),
                )
                .child(icon(IconName::ChevronDown, 12., theme.text_muted)),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child(save_label),
        );

    let mut tabs = div()
        .flex()
        .items_center()
        .gap(px(2.))
        .px(px(2.))
        .py(px(2.))
        .rounded(px(8.))
        .bg(theme.elevated_bg);
    for (index, tab) in CenterTab::for_template(&template_id).iter().enumerate() {
        let active = app.center_tab == *tab;
        let mut button = div()
            .id(("top-tab", index))
            .px(px(12.))
            .py(px(5.))
            .rounded(px(6.))
            .text_size(px(12.5))
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| {
                app.center_tab = *tab;
                app.selection_menu = None;
                cx.notify();
            }))
            .child(tab.label());
        if active {
            button = button.bg(theme.selected_bg).text_color(theme.text);
        } else {
            button = button.text_color(theme.text_muted);
        }
        tabs = tabs.child(button);
    }

    let progress = div()
        .id("daily-progress")
        .w(px(30.))
        .h(px(30.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(|app, _, _, cx| app.open_progress(cx)))
        .child(icon(IconName::ChartNoAxesColumn, 14., theme.text_muted));

    let focus_active = app.focus_mode;
    let focus_fg = if focus_active {
        theme.text
    } else {
        theme.text_muted
    };
    let mut view = div()
        .id("view-menu-toggle")
        .flex()
        .items_center()
        .gap(px(5.))
        .px(px(10.))
        .py(px(5.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border)
        .text_size(px(12.))
        .text_color(theme.text_muted)
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(|app, event: &ClickEvent, _, cx| {
            app.view_menu = Some(event.position());
            app.format_menu = None;
            app.selection_menu = None;
            app.context_menu = None;
            cx.notify();
        }))
        .child("View")
        .child(icon(IconName::ChevronDown, 11., theme.text_muted));
    if app.view_menu.is_some() {
        view = view.bg(theme.selected_bg).text_color(theme.text);
    }
    let mut format = div()
        .id("format-menu-toggle")
        .flex()
        .items_center()
        .gap(px(5.))
        .px(px(10.))
        .py(px(5.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border)
        .text_size(px(12.))
        .text_color(theme.text_muted)
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(|app, event: &ClickEvent, _, cx| {
            app.format_menu = Some(event.position());
            app.view_menu = None;
            app.selection_menu = None;
            app.context_menu = None;
            cx.notify();
        }))
        .child("Format")
        .child(icon(IconName::ChevronDown, 11., theme.text_muted));
    if app.format_menu.is_some() {
        format = format.bg(theme.selected_bg).text_color(theme.text);
    }
    let mut focus = div()
        .id("focus-toggle")
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(5.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border)
        .text_size(px(12.))
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            app.focus_mode = !app.focus_mode;
            app.sync_page_margins(cx);
            cx.notify();
        }))
        .child(icon(IconName::Frame, 13., focus_fg))
        .child(div().text_color(focus_fg).child("Focus"));
    if focus_active {
        focus = focus.bg(theme.selected_bg);
    }

    let sparkle = div()
        .id("assistant-toggle")
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(5.))
        .rounded(px(7.))
        .bg(theme.accent_soft)
        .text_size(px(12.))
        .text_color(theme.text)
        .cursor_pointer()
        .on_click(cx.listener(|app, _, _, cx| {
            app.inspector_visible = !app.inspector_visible;
            cx.notify();
        }))
        .child(div().text_size(px(13.)).text_color(theme.accent).child("✦"))
        .child("Assist");

    let cover = div()
        .id("open-cover")
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(5.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border)
        .text_size(px(12.))
        .text_color(theme.text_muted)
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(|app, _, window, cx| app.open_cover(window, cx)))
        .child(icon(IconName::Image, 13., theme.text_muted))
        .child("Cover");

    let settings = div()
        .id("settings-link")
        .w(px(30.))
        .h(px(30.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(|app, _, window, cx| {
            app.open_settings(&OpenKeys, window, cx);
        }))
        .child(icon(IconName::Settings, 13., theme.text_muted));

    let export = div()
        .id("open-export")
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(12.))
        .py(px(6.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border)
        .text_color(theme.text_muted)
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(|app, _, _window, cx| app.open_export_dialog(cx)))
        .child(icon(IconName::ArrowUp, 13., theme.text_muted))
        .child("Export");

    // Progress · Focus · Assist · Cover · Export. On macOS, View, Format and
    // Settings live in the menu bar; Read aloud is on right-click and in
    // Tools, and its bar appears while playing.
    let menu_bar = cfg!(target_os = "macos");
    let mut right = div().flex().items_center().gap(px(10.)).child(progress);
    if !menu_bar {
        right = right.child(view).child(format);
    }
    right = right.child(focus).child(sparkle);
    // Scripts have no cover.
    if !nugget_core::is_script(&template_id) {
        right = right.child(cover);
    }
    if !menu_bar {
        right = right.child(settings);
    }
    let right = right.child(export);

    div()
        .h(px(52.))
        .flex()
        .items_center()
        .gap(px(12.))
        .pl(px(TOP_BAR_INSET))
        .pr(px(14.))
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.chrome_bg)
        .child(left)
        .child(div().flex_1().flex().justify_center().child(tabs))
        .child(right)
        .into_any_element()
}

fn status_bar(app: &NuggetApp, chapter_words: u32) -> AnyElement {
    let theme = app.theme;
    let Some(project) = app.project.as_ref() else {
        return div().into_any_element();
    };
    let node_label = app
        .current
        .and_then(|id| project.node(id))
        .map(|node| node.title.clone())
        .unwrap_or_else(|| "No section".into());
    let cloud = if util::is_in_cloud(project.root()) {
        "iCloud Drive · synced"
    } else {
        "On this Mac · saved"
    };
    let requests = if app.ai_today == 1 {
        "AI today · 1 request".to_string()
    } else {
        format!("AI today · {} requests", app.ai_today)
    };
    let poem = project.template.id == "poem";
    let poems = if poem {
        project
            .outline()
            .iter()
            .filter(|(_, node)| node.kind == NodeKind::Poem)
            .count()
    } else {
        0
    };
    let (pages, pages_tooltip) = app.book_page_info();
    let mut pages_el = div().id("status-pages").child(pages.clone());
    if let Some(tooltip) = pages_tooltip {
        pages_el =
            pages_el.tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx));
    }
    let mut chapter = div().flex().items_center().gap(px(16.)).child(format!(
        "{} · {} words",
        node_label,
        util::format_count(chapter_words)
    ));
    if !pages.is_empty() {
        chapter = chapter.child(pages_el);
    }

    let mut bar = div()
        .h(px(26.))
        .flex()
        .items_center()
        .gap(px(20.))
        .px(px(16.))
        .border_t_1()
        .border_color(theme.border)
        .bg(theme.chrome_bg)
        .text_size(px(11.))
        .text_color(theme.text_muted)
        .child(chapter);
    if let Some(note) = app.tags_note.clone() {
        bar = bar.child(div().text_color(theme.accent).child(note));
    }
    if poem {
        bar = bar.child(format!("Collection · {poems} poems"));
    }
    bar.child(format!("Snapshot {}", app.snapshot_label))
        .child(cloud)
        .child(div().flex_1())
        .child(requests)
        .into_any_element()
}
