//! The left rail: search, the manuscript tree, research links and the book
//! progress. It is the only place that changes chapters.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, div, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use nugget_core::{NodeKind, Status};

use crate::app::{ContextMenu, NuggetApp};
use crate::components::{icon, pill, progress_bar, section_label, status_dot};
use crate::routes::CenterTab;
use crate::theme::AppTheme;
use crate::util;

fn status_color(status: Status, theme: AppTheme) -> Hsla {
    match status {
        Status::Done => theme.success,
        Status::Drafting | Status::Revising => theme.accent,
        Status::Idea => theme.text_faint,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Front,
    Manuscript,
    Back,
}

/// A small group heading (`FRONT MATTER`, `MANUSCRIPT`, `BACK MATTER`) with a
/// trailing plus that adds to that group.
fn group_header(
    label: &'static str,
    group: Group,
    theme: AppTheme,
    top: bool,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let key: u64 = match group {
        Group::Front => 0,
        Group::Manuscript => 1,
        Group::Back => 2,
    };
    let plus = div()
        .id(("binder-group-add", key))
        .w(px(18.))
        .h(px(18.))
        .rounded(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(move |app, event: &ClickEvent, _, cx| {
            match group {
                Group::Front | Group::Back => app.matter_picker_open = true,
                Group::Manuscript => {
                    app.context_menu = Some(ContextMenu {
                        node: None,
                        position: event.position(),
                        allow_add: true,
                    });
                }
            }
            cx.notify();
        }))
        .child(icon(IconName::Plus, 13., theme.text_faint));
    div()
        .flex()
        .items_center()
        .justify_between()
        .pl(px(10.))
        .pr(px(6.))
        .pt(px(if top { 2. } else { 10. }))
        .pb(px(2.))
        .child(section_label(label, theme.text_faint))
        .child(plus)
        .into_any_element()
}

pub fn render(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;
    let Some(project) = app.project.as_ref() else {
        return div().into_any_element();
    };
    let query = app.search_input.read(cx).text().to_string().to_lowercase();

    let search = div()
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
            Input::new(&app.search_input)
                .appearance(false)
                .bordered(false)
                .w_full()
                .text_size(px(12.5)),
        );

    let is_fiction = project.template.id == "fiction";
    let is_poem = project.template.id == "poem";
    let is_script = nugget_core::is_script(&project.template.id);
    let manuscript_label = if is_poem {
        "COLLECTION"
    } else if is_script {
        "SCRIPT"
    } else {
        "MANUSCRIPT"
    };

    let header = div()
        .px(px(10.))
        .pt(px(2.))
        .pb(px(2.))
        .child(section_label(manuscript_label, theme.text_muted));

    let mut list = div()
        .id("binder-tree")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(1.))
        .pt(px(2.));

    let mut any = false;
    // The three groups get their own headings, each with an add button. They
    // stay visible even when empty so front and back matter are reachable.
    let mut last_group: Option<Group> = None;
    let mut saw_manuscript = false;
    let mut saw_back = false;
    if query.is_empty() {
        list = list.child(group_header("FRONT MATTER", Group::Front, theme, true, cx));
        last_group = Some(Group::Front);
    }
    for (index, (depth, node)) in project.outline().into_iter().enumerate() {
        if !query.is_empty() && !node.title.to_lowercase().contains(&query) {
            continue;
        }
        any = true;
        if depth == 0 && query.is_empty() {
            let group = match node.kind {
                NodeKind::Front => Group::Front,
                NodeKind::Back => Group::Back,
                _ => Group::Manuscript,
            };
            if last_group != Some(group) {
                // The manuscript heading always appears before a later group,
                // even when the manuscript has no entries of its own.
                if group != Group::Front && !saw_manuscript {
                    list = list.child(group_header(
                        manuscript_label,
                        Group::Manuscript,
                        theme,
                        false,
                        cx,
                    ));
                    saw_manuscript = true;
                }
                match group {
                    // A unit stored after the back matter still gets a heading
                    // instead of a second, empty "BACK MATTER".
                    Group::Manuscript if last_group == Some(Group::Back) => {
                        list = list.child(group_header(
                            manuscript_label,
                            Group::Manuscript,
                            theme,
                            false,
                            cx,
                        ));
                    }
                    Group::Back => {
                        list =
                            list.child(group_header("BACK MATTER", Group::Back, theme, false, cx));
                        saw_back = true;
                    }
                    Group::Front => {
                        list = list.child(group_header(
                            "FRONT MATTER",
                            Group::Front,
                            theme,
                            false,
                            cx,
                        ));
                    }
                    Group::Manuscript => {}
                }
                last_group = Some(group);
            }
        }
        let id = node.id;
        let active = app.current == Some(id);
        let container = node.kind.is_container() || node.kind == NodeKind::Section;
        let words = node.total_words();
        let dot = status_color(node.status, theme);

        let mut row = div()
            .id(("binder-row", index))
            .flex()
            .items_center()
            .gap(px(6.))
            .py(px(4.))
            .pr(px(8.))
            .pl(px(8. + depth as f32 * 12.))
            .rounded(px(6.))
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, window, cx| {
                app.center_tab = CenterTab::Write;
                app.open_node(id, window, cx);
                app.editor.update(cx, |editor, cx| editor.focus(window, cx));
                cx.notify();
            }));

        if active {
            row = row.bg(theme.selected_bg);
        } else {
            row = row.hover(|this| this.bg(theme.hover_bg));
        }

        let mut inner = div().flex_1().min_w_0().flex().items_center().gap(px(6.));
        if container {
            inner = inner
                .child(icon(IconName::ChevronDown, 11., theme.text_faint))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .truncate()
                        .child(node.title.clone()),
                );
        } else {
            inner = inner.child(status_dot(dot)).child(
                div()
                    .text_size(px(12.5))
                    .text_color(theme.text)
                    .truncate()
                    .child(node.title.clone()),
            );
        }

        let count = if words > 0 {
            util::format_count(words)
        } else {
            "—".to_string()
        };

        let mut line = row.child(inner);
        if is_fiction {
            if let Some(pov) = node.fields.get("pov") {
                line = line.child(pill(pov.clone(), theme.accent_soft, theme.accent));
            }
        }
        line = line.child(
            div()
                .text_size(px(11.))
                .text_color(theme.text_faint)
                .child(count),
        );
        list = list.child(
            line.child(
                div()
                    .id(("binder-menu", index))
                    .w(px(18.))
                    .h(px(18.))
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.selected_bg))
                    .on_click(cx.listener(move |app, event: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        app.context_menu = Some(ContextMenu {
                            node: Some(id),
                            position: event.position(),
                            allow_add: true,
                        });
                        cx.notify();
                    }))
                    .child(icon(IconName::Ellipsis, 13., theme.text_faint)),
            ),
        );
    }

    if query.is_empty() {
        // Keep the later headings in place even when a group has no entries.
        if !saw_manuscript {
            list = list.child(group_header(
                manuscript_label,
                Group::Manuscript,
                theme,
                false,
                cx,
            ));
        }
        if !saw_back {
            list = list.child(group_header("BACK MATTER", Group::Back, theme, false, cx));
        }
    }

    if !any {
        list = list.child(
            div()
                .px(px(10.))
                .py(px(16.))
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(if query.is_empty() {
                    "Nothing here yet"
                } else {
                    "No matches"
                }),
        );
    }

    let total = project.total_words();
    let target = project.book.target_words;
    let fraction = if target > 0 {
        total as f32 / target as f32
    } else {
        0.0
    };
    let poem_count = if is_poem {
        project
            .outline()
            .iter()
            .filter(|(_, node)| node.kind == NodeKind::Poem)
            .count()
    } else {
        0
    };
    let is_screenplay = project.template.id == "screenplay";
    let is_av = project.template.id == nugget_core::AUDIO_VIDEO;
    let pages = app.pagination.as_ref().map(|p| {
        if is_screenplay {
            p.total.saturating_sub(1).max(1) as u32
        } else {
            p.total as u32
        }
    });
    let minutes = util::runtime_minutes(total);
    let fraction = if is_av {
        minutes as f32 / target.max(1) as f32
    } else if is_screenplay {
        pages
            .map(|p| p as f32 / target.max(1) as f32)
            .unwrap_or(0.0)
    } else {
        fraction
    };
    let progress_label = if is_poem {
        "Poems"
    } else if is_screenplay {
        "Pages"
    } else if is_av {
        "Minutes"
    } else {
        "Book"
    };
    let progress_value = if is_av {
        if target > 0 {
            format!("{minutes} / {target}")
        } else {
            minutes.to_string()
        }
    } else if is_screenplay {
        match pages {
            Some(pages) if target > 0 => format!("{pages} / {target}"),
            Some(pages) => pages.to_string(),
            None => "…".to_string(),
        }
    } else if is_poem {
        poem_count.to_string()
    } else if target > 0 {
        format!(
            "{} / {}",
            util::format_count(total),
            util::format_count(target)
        )
    } else {
        util::format_count(total)
    };

    let mut book = div()
        .flex()
        .flex_col()
        .gap(px(7.))
        .px(px(8.))
        .pt(px(10.))
        .border_t_1()
        .border_color(theme.border)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child(progress_label)
                .child(progress_value),
        );
    if target > 0 {
        book = book.child(progress_bar(fraction, theme.border, theme.accent));
    }

    let panel = div()
        .w(px(280.))
        .h_full()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(12.))
        .bg(theme.panel_bg)
        .border_r_1()
        .border_color(theme.border)
        .child(search)
        .child(header)
        .child(list);
    panel.child(book).into_any_element()
}
