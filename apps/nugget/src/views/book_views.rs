//! Book-level pages: corkboard, outline, research, ideas, timeline, codex,
//! sequence and read aloud. They all read the same project tree.

use gpui::{
    AnyElement, AppContext, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, Render, StatefulInteractiveElement, Styled, StyledImage, Window, div,
    img, px,
};
use gpui_kit::assets::IconName;
use nugget_core::{CodexKind, Node, NodeKind, Project, Status, Ulid};
use nugget_doc::{BlockKind, convert};

use crate::app::{ContextMenu, NoteTarget, NuggetApp};
use crate::components::{icon, pill, status_dot};
use crate::routes::CenterTab;
use crate::theme::AppTheme;
use crate::util;

/// The small card shown under the cursor while a corkboard card is dragged.
struct DragPreview {
    title: String,
    theme: AppTheme,
}

impl Render for DragPreview {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(12.))
            .py(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(self.theme.accent)
            .bg(self.theme.elevated_bg)
            .text_size(px(13.))
            .text_color(self.theme.text)
            .child(self.title.clone())
    }
}

fn status_label(status: Status) -> &'static str {
    match status {
        Status::Idea => "Idea",
        Status::Drafting => "Drafting",
        Status::Revising => "Revising",
        Status::Done => "Done",
    }
}

fn status_color(status: Status, theme: AppTheme) -> gpui::Hsla {
    match status {
        Status::Done => theme.success,
        Status::Drafting | Status::Revising => theme.accent,
        Status::Idea => theme.text_faint,
    }
}

fn page(
    id: &'static str,
    title: &'static str,
    subtitle: String,
    toolbar: Option<AnyElement>,
    theme: AppTheme,
    content: AnyElement,
) -> AnyElement {
    let mut header = div()
        .flex()
        .items_end()
        .justify_between()
        .gap(px(16.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .font_family(theme.display_font())
                        .text_size(px(34.))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.text_muted)
                        .child(subtitle),
                ),
        );
    if let Some(toolbar) = toolbar {
        header = header.child(toolbar);
    }

    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_y_scroll()
        .bg(theme.page_bg)
        .text_color(theme.text)
        .px(px(32.))
        .py(px(28.))
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(20.))
                .child(header)
                .child(content),
        )
        .into_any_element()
}

fn empty_state(title: &'static str, body: &'static str, theme: AppTheme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .px(px(18.))
        .py(px(16.))
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.elevated_bg)
        .child(div().text_size(px(13.)).text_color(theme.text).child(title))
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(body),
        )
        .into_any_element()
}

fn collect_kind<'a>(node: &'a Node, kind: NodeKind, out: &mut Vec<&'a Node>) {
    if node.kind == kind {
        out.push(node);
    }
    for child in &node.children {
        collect_kind(child, kind, out);
    }
}

fn word_label(words: u32) -> String {
    if words == 0 {
        "No words yet".into()
    } else {
        format!("{} words", util::format_count(words))
    }
}

/// A short taste of a page's text, for a front or back matter card.
/// Empty when the page has no text yet.
fn body_excerpt(project: &Project, id: Ulid) -> String {
    const LIMIT: usize = 140;
    let Ok(doc) = project.load_doc(id) else {
        return String::new();
    };
    let flat = doc.text().split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = flat.chars();
    let mut short: String = chars.by_ref().take(LIMIT).collect();
    if chars.next().is_some() {
        short.push('…');
    }
    short
}

fn note_add_button(
    id: &'static str,
    label: String,
    icon_name: IconName,
    theme: AppTheme,
    on_click: impl Fn(&mut NuggetApp, &mut Window, &mut Context<NuggetApp>) + 'static,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(11.))
        .py(px(6.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.card_bg)
        .text_size(px(12.5))
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(move |app, _, window, cx| on_click(app, window, cx)))
        .child(icon(icon_name, 13., theme.text))
        .child(label)
        .into_any_element()
}

fn note_icon_button(
    id: impl Into<gpui::ElementId>,
    icon_name: IconName,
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
        .child(icon(icon_name, 13., theme.text_muted))
        .into_any_element()
}

fn card(
    number: usize,
    node: &Node,
    active: bool,
    fiction: bool,
    matter_excerpt: Option<String>,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let id = node.id;
    let status = node.status;
    let color = status_color(status, theme);
    let pov = node.fields.get("pov").cloned();
    let title = node.title.clone();
    let kind_label = format!("{} {:02}", node.kind.as_str().to_uppercase(), number);

    // Front and back matter have no synopsis: show a taste of the page itself.
    let body: AnyElement = if let Some(excerpt) = matter_excerpt {
        let empty = excerpt.trim().is_empty();
        div()
            .text_size(px(12.))
            .line_height(px(17.))
            .text_color(if empty {
                theme.text_faint
            } else {
                theme.text_muted
            })
            .child(if empty { "....".to_string() } else { excerpt })
            .into_any_element()
    } else if node.kind.has_synopsis() {
        div()
            .id(("cork-synopsis", number))
            .rounded(px(4.))
            .cursor_pointer()
            .hover(|this| this.bg(theme.hover_bg))
            .on_click(cx.listener(move |app, _, window, cx| {
                cx.stop_propagation();
                app.begin_synopsis(id, window, cx);
            }))
            .text_size(px(12.))
            .line_height(px(17.))
            .text_color(if node.synopsis.is_empty() {
                theme.text_faint
            } else {
                theme.text_muted
            })
            .child(if node.synopsis.is_empty() {
                "Add a synopsis…".to_string()
            } else {
                node.synopsis.clone()
            })
            .into_any_element()
    } else {
        div().into_any_element()
    };

    let mut footer_left = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(status_dot(color))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(color)
                .child(status_label(status)),
        );
    if fiction {
        if let Some(pov) = pov {
            footer_left = footer_left.child(pill(pov, theme.accent_soft, theme.accent));
        }
    }

    let mut card = div()
        .id(("cork-card", number))
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(10.))
        .bg(theme.elevated_bg)
        .cursor_pointer()
        .hover(|this| this.bg(theme.card_bg))
        .on_click(cx.listener(move |app, _, window, cx| {
            app.center_tab = CenterTab::Write;
            app.open_node(id, window, cx);
        }));

    card = if active {
        card.border_2().border_color(theme.accent)
    } else {
        card.border_1().border_color(theme.border)
    };

    let drag_title = title.clone();
    card = card
        .on_drag(id, move |_, _, _, cx| {
            let title = drag_title.clone();
            cx.new(|_| DragPreview { title, theme })
        })
        .on_drop(
            cx.listener(move |app, dragged: &nugget_core::Ulid, _window, cx| {
                app.move_node_onto(*dragged, id, cx);
            }),
        );

    card.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .text_size(px(10.5))
            .text_color(theme.text_faint)
            .child(kind_label)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div()
                            .id(("cork-menu", number))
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
                                    allow_add: false,
                                });
                                cx.notify();
                            }))
                            .child(icon(IconName::Ellipsis, 12., theme.text_faint)),
                    )
                    .child(icon(IconName::GripVertical, 12., theme.text_faint)),
            ),
    )
    .child(
        div()
            .font_family(theme.display_font())
            .text_size(px(18.))
            .font_weight(FontWeight::BOLD)
            .line_height(px(22.))
            .child(title),
    )
    .child(body)
    .child(div().flex_1())
    .child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(footer_left)
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.text_muted)
                    .child(word_label(node.total_words())),
            ),
    )
    .into_any_element()
}

pub fn corkboard(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;
    let current = app.current;
    let Some(project) = app.project.as_ref() else {
        return div().into_any_element();
    };

    let fiction = project.template.id == "fiction";
    let noun = if fiction { "scenes" } else { "chapters" };

    // Front matter leads, the manuscript sits in the middle, back matter ends.
    let mut front: Vec<&Node> = Vec::new();
    let mut manuscript: Vec<(String, Vec<&Node>)> = Vec::new();
    let mut back: Vec<&Node> = Vec::new();
    if fiction {
        for top in &project.book.nodes {
            match top.kind {
                NodeKind::Front => front.push(top),
                NodeKind::Back => back.push(top),
                _ => {
                    let mut scenes = Vec::new();
                    collect_kind(top, NodeKind::Scene, &mut scenes);
                    if !scenes.is_empty() {
                        manuscript.push((top.title.clone(), scenes));
                    }
                }
            }
        }
    } else {
        let part_kind = project.template.part_kind();
        let mut loose = Vec::new();
        for top in &project.book.nodes {
            match top.kind {
                NodeKind::Front => front.push(top),
                NodeKind::Back => back.push(top),
                _ if Some(top.kind) == part_kind => {
                    manuscript.push((top.title.clone(), top.children.iter().collect()));
                }
                _ => loose.push(top),
            }
        }
        if !loose.is_empty() {
            manuscript.push(("Chapters".into(), loose));
        }
    }

    let mut groups: Vec<(String, Vec<&Node>)> = Vec::new();
    if !front.is_empty() {
        groups.push(("Front matter".into(), front));
    }
    groups.extend(manuscript);
    if !back.is_empty() {
        groups.push(("Back matter".into(), back));
    }

    let all_cards = groups.iter().map(|(_, nodes)| nodes.len()).sum::<usize>();
    let all_words = groups
        .iter()
        .flat_map(|(_, nodes)| nodes.iter())
        .map(|node| node.total_words())
        .sum::<u32>();

    let mut body = div().flex().flex_col().gap(px(22.));
    let mut number = 0;
    let mut shown = 0;
    for (title, nodes) in groups {
        let mut cards = Vec::new();
        let mut words = 0;
        for node in nodes {
            number += 1;
            words += node.total_words();
            let excerpt = matches!(node.kind, NodeKind::Front | NodeKind::Back)
                .then(|| body_excerpt(project, node.id));
            cards.push(card(
                number,
                node,
                current == Some(node.id),
                fiction,
                excerpt,
                theme,
                cx,
            ));
        }
        if cards.is_empty() {
            continue;
        }
        shown += cards.len();
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap(px(9.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .child(format!(
                                    "{} {} · {} words",
                                    cards.len(),
                                    noun,
                                    util::format_count(words)
                                )),
                        ),
                )
                .child(div().grid().grid_cols(2).gap(px(12.)).children(cards)),
        );
    }

    if shown == 0 {
        body = body.child(empty_state(
            "No cards yet",
            "Add to the manuscript in the binder to see cards here.",
            theme,
        ));
    }

    page(
        "corkboard",
        "Corkboard",
        format!(
            "{} {} · {} words · drag cards to reorder",
            all_cards,
            noun,
            util::format_count(all_words)
        ),
        None,
        theme,
        body.into_any_element(),
    )
}

pub fn outline(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;
    let Some(project) = app.project.as_ref() else {
        return div().into_any_element();
    };
    let nodes = project.outline();
    let words = project.total_words();

    let header = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(14.))
        .py(px(8.))
        .border_b_1()
        .border_color(theme.border)
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_muted)
        .child(div().flex_1().child("TITLE"))
        .child(div().w(px(100.)).child("STATUS"))
        .child(div().w(px(80.)).flex().justify_end().child("WORDS"));

    let mut rows = div().flex().flex_col().child(header);
    for (index, (depth, node)) in nodes.iter().enumerate() {
        let id = node.id;
        let container = node.kind.is_container() || !node.children.is_empty();
        let color = status_color(node.status, theme);
        rows = rows.child(
            div()
                .id(("outline-row", index))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(14.))
                .py(px(9.))
                .border_b_1()
                .border_color(theme.border)
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover_bg))
                .on_click(cx.listener(move |app, _, window, cx| {
                    app.center_tab = CenterTab::Write;
                    app.open_node(id, window, cx);
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .pl(px(*depth as f32 * 16.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(if container {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .child(node.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .child(if node.kind.has_synopsis() && !node.synopsis.is_empty() {
                                    node.synopsis.clone()
                                } else {
                                    node.kind.as_str().to_string()
                                }),
                        ),
                )
                .child(div().w(px(100.)).child(pill(
                    status_label(node.status),
                    theme.panel_bg,
                    color,
                )))
                .child(
                    div()
                        .w(px(80.))
                        .flex()
                        .justify_end()
                        .text_size(px(11.5))
                        .text_color(theme.text_muted)
                        .child(if node.total_words() > 0 {
                            util::format_count(node.total_words())
                        } else {
                            "—".to_string()
                        }),
                ),
        );
    }

    page(
        "outline",
        "Outline",
        format!(
            "{} nodes · {} words",
            nodes.len(),
            util::format_count(words)
        ),
        None,
        theme,
        if nodes.is_empty() {
            empty_state("Nothing to outline yet", "Add a chapter to begin.", theme)
        } else {
            div()
                .flex()
                .flex_col()
                .w_full()
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.elevated_bg)
                .overflow_hidden()
                .child(rows)
                .into_any_element()
        },
    )
}

pub fn research(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;

    let toolbar = note_add_button(
        "research-add",
        "Add source".to_string(),
        IconName::Plus,
        theme,
        |app, window, cx| app.open_research_dialog(None, window, cx),
        cx,
    );

    let sources = &app.research.sources;
    let body = if sources.is_empty() {
        empty_state(
            "No sources yet",
            "Add a book, article or link to keep your research in one place.",
            theme,
        )
    } else {
        let mut list = div().flex().flex_col().gap(px(8.));
        for (index, source) in sources.iter().enumerate() {
            let id = source.id;
            let title = source.title.clone();
            let author = source.authors.first().map(|author| {
                if author.given.is_empty() {
                    author.family.clone()
                } else {
                    format!("{} {}", author.given, author.family)
                }
            });
            let url = source.url.clone();
            let linked = source.linked_nodes.len();

            let mut meta = div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap(px(10.))
                .text_size(px(11.5))
                .text_color(theme.text_muted);
            if let Some(author) = author {
                meta = meta.child(div().child(author));
            }
            if !url.is_empty() {
                let link = url.clone();
                meta = meta.child(
                    div()
                        .id(("research-link", index))
                        .text_color(theme.accent)
                        .cursor_pointer()
                        .hover(|this| this.underline())
                        .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&link)))
                        .child(url.clone()),
                );
            }
            if linked > 0 {
                meta = meta.child(
                    div()
                        .text_color(theme.text_faint)
                        .child(format!("{linked} linked")),
                );
            }

            let actions = div()
                .flex()
                .items_center()
                .gap(px(2.))
                .child(note_icon_button(
                    ("research-edit", index),
                    IconName::Pencil,
                    theme,
                    move |app, window, cx| app.open_research_dialog(Some(id), window, cx),
                    cx,
                ))
                .child(note_icon_button(
                    ("research-delete", index),
                    IconName::Trash,
                    theme,
                    move |app, _, cx| app.request_note_delete(NoteTarget::Research(id), cx),
                    cx,
                ));

            list = list.child(
                div()
                    .id(("research-row", index))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(14.))
                    .py(px(11.))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.elevated_bg)
                    .child(
                        div()
                            .w(px(30.))
                            .h(px(30.))
                            .rounded(px(8.))
                            .bg(theme.accent_soft)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(IconName::BookOpen, 15., theme.accent)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(title),
                            )
                            .child(meta),
                    )
                    .child(actions),
            );
        }
        list.into_any_element()
    };

    page(
        "research",
        "Research",
        "Sources, notes and citations.".into(),
        Some(toolbar),
        theme,
        body,
    )
}

/// A compact, read-only rendering of an idea's Markdown. Markdown syntax is
/// styled rather than shown, and diagram blocks render the stored image.
fn idea_preview(text: &str, theme: AppTheme, root: Option<&std::path::Path>) -> AnyElement {
    let doc = match convert::from_markdown(text) {
        Ok(doc) => doc,
        Err(_) => {
            return div()
                .text_size(px(12.5))
                .line_height(px(19.))
                .text_color(theme.text)
                .child(text.trim().to_string())
                .into_any_element();
        }
    };

    let mut preview = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .h(px(180.))
        .overflow_hidden();
    let mut shown = 0usize;
    let mut chars = 0usize;
    for block in doc.blocks() {
        // Tables are an editing aid, not part of the quick idea preview.
        if block.kind == BlockKind::Table {
            continue;
        }
        if shown >= 8 || chars >= 700 {
            preview = preview.child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.text_faint)
                    .child("…"),
            );
            break;
        }

        let text = block.text.trim();
        if text.is_empty() && block.kind != BlockKind::Diagram {
            continue;
        }
        shown += 1;
        chars += text.chars().count();

        let element = match block.kind {
            BlockKind::Diagram => {
                let mut cell = div().flex().flex_col().gap(px(4.));
                if let Some(image) = block
                    .image
                    .as_deref()
                    .filter(|path| !path.trim().is_empty())
                {
                    let path = if std::path::Path::new(image).is_absolute() {
                        std::path::PathBuf::from(image)
                    } else {
                        root.map(|root| root.join(image))
                            .unwrap_or_else(|| std::path::PathBuf::from(image))
                    };
                    if path.exists() {
                        cell = cell.child(
                            div()
                                .w_full()
                                .h(px(150.))
                                .rounded(px(7.))
                                .overflow_hidden()
                                .bg(theme.field_bg)
                                .child(img(path).w_full().h_full().object_fit(ObjectFit::Contain)),
                        );
                    }
                }
                if !text.is_empty() {
                    cell = cell.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(theme.text_muted)
                            .child(text.to_string()),
                    );
                }
                cell.into_any_element()
            }
            BlockKind::Heading1 | BlockKind::Heading2 | BlockKind::Heading3 => div()
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.text)
                .child(text.to_string())
                .into_any_element(),
            kind if kind.is_list() => {
                let marker = match kind {
                    BlockKind::Ordered => "1.",
                    BlockKind::Task => "☐",
                    BlockKind::TaskDone => "☑",
                    _ => "•",
                };
                div()
                    .flex()
                    .gap(px(6.))
                    .text_size(px(12.5))
                    .line_height(px(19.))
                    .text_color(theme.text)
                    .child(marker)
                    .child(text.to_string())
                    .into_any_element()
            }
            BlockKind::Quote | BlockKind::Epigraph => div()
                .border_l_1()
                .border_color(theme.accent)
                .pl(px(8.))
                .text_size(px(12.5))
                .line_height(px(19.))
                .text_color(theme.text_muted)
                .child(text.to_string())
                .into_any_element(),
            BlockKind::SceneBreak | BlockKind::Rule => {
                div().h(px(1.)).w_full().bg(theme.border).into_any_element()
            }
            _ => div()
                .text_size(px(12.5))
                .line_height(px(19.))
                .text_color(theme.text)
                .child(text.to_string())
                .into_any_element(),
        };
        preview = preview.child(element);
    }

    preview.into_any_element()
}

pub fn ideas(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;

    let toolbar = note_add_button(
        "idea-add",
        "Add idea".to_string(),
        IconName::Plus,
        theme,
        |app, window, cx| app.open_idea_dialog(None, window, cx),
        cx,
    );

    let ideas = &app.ideas.ideas;
    let body = if ideas.is_empty() {
        empty_state(
            "No ideas yet",
            "Capture a quote, question or loose thought to revisit later.",
            theme,
        )
    } else {
        let mut grid = div().grid().grid_cols(2).gap(px(12.));
        for (index, idea) in ideas.iter().enumerate() {
            let id = idea.id;
            grid = grid.child(
                div()
                    .id(("idea-card", index))
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(14.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.elevated_bg)
                    .child(idea_preview(
                        &idea.text,
                        theme,
                        app.project.as_ref().map(|project| project.root()),
                    ))
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(2.))
                            .child(note_icon_button(
                                ("idea-edit", index),
                                IconName::Pencil,
                                theme,
                                move |app, window, cx| app.open_idea_dialog(Some(id), window, cx),
                                cx,
                            ))
                            .child(note_icon_button(
                                ("idea-delete", index),
                                IconName::Trash,
                                theme,
                                move |app, _, cx| app.request_note_delete(NoteTarget::Idea(id), cx),
                                cx,
                            )),
                    ),
            );
        }
        grid.into_any_element()
    };

    page(
        "ideas",
        "Ideas",
        "Questions and loose thoughts for later.".into(),
        Some(toolbar),
        theme,
        body,
    )
}

pub fn timeline(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;
    let Some(project) = app.project.as_ref() else {
        return div().into_any_element();
    };

    let mut scenes: Vec<(String, usize, &Node)> = project
        .outline()
        .into_iter()
        .enumerate()
        .filter(|(_, (_, node))| node.kind == NodeKind::Scene)
        .map(|(index, (_, node))| {
            (
                node.fields
                    .get("time")
                    .cloned()
                    .unwrap_or_default()
                    .to_lowercase(),
                index,
                node,
            )
        })
        .collect();
    scenes.sort_by(|a, b| {
        a.0.is_empty()
            .cmp(&b.0.is_empty())
            .then(a.0.cmp(&b.0))
            .then(a.1.cmp(&b.1))
    });

    let mut rows = div().flex().flex_col().gap(px(6.));
    for (row_index, (_, _, node)) in scenes.iter().enumerate() {
        let id = node.id;
        let time = node
            .fields
            .get("time")
            .cloned()
            .unwrap_or_else(|| "No time set".into());
        let pov = node.fields.get("pov").cloned();
        let color = status_color(node.status, theme);

        let mut meta = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(status_dot(color))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(color)
                    .child(status_label(node.status)),
            );
        if let Some(pov) = pov {
            meta = meta.child(pill(pov, theme.accent_soft, theme.accent));
        }
        meta = meta.child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child(word_label(node.total_words())),
        );

        rows = rows.child(
            div()
                .id(("timeline-row", row_index))
                .flex()
                .items_center()
                .gap(px(14.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(9.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.elevated_bg)
                .cursor_pointer()
                .hover(|this| this.bg(theme.card_bg))
                .on_click(cx.listener(move |app, _, window, cx| {
                    app.center_tab = CenterTab::Write;
                    app.open_node(id, window, cx);
                }))
                .child(
                    div()
                        .w(px(110.))
                        .text_size(px(11.5))
                        .text_color(if time == "No time set" {
                            theme.text_faint
                        } else {
                            theme.accent
                        })
                        .child(time),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .font_family(theme.display_font())
                                .text_size(px(17.))
                                .font_weight(FontWeight::BOLD)
                                .child(node.title.clone()),
                        )
                        .child(meta),
                ),
        );
    }

    page(
        "timeline",
        "Timeline",
        "Scenes laid out by story time instead of chapter order.".into(),
        None,
        theme,
        if scenes.is_empty() {
            empty_state(
                "No scenes yet",
                "Scenes with a time value will line up here.",
                theme,
            )
        } else {
            rows.into_any_element()
        },
    )
}

pub fn codex(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;
    let kind = app.codex_kind;

    let mut tabs = div().flex().items_center().gap(px(6.));
    for (index, candidate) in CodexKind::ALL.iter().enumerate() {
        let count = app.codex.count_of(*candidate);
        let active = *candidate == kind;
        let mut tab = div()
            .id(("codex-tab", index))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(11.))
            .py(px(5.))
            .rounded(px(999.))
            .text_size(px(12.))
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| {
                app.codex_kind = *candidate;
                cx.notify();
            }));
        tab = if active {
            tab.bg(theme.primary_bg).text_color(theme.primary_text)
        } else {
            tab.border_1()
                .border_color(theme.border)
                .bg(theme.card_bg)
                .text_color(theme.text_muted)
                .hover(|this| this.bg(theme.hover_bg))
        };
        tabs = tabs.child(
            tab.child(candidate.plural()).child(
                div()
                    .text_size(px(10.5))
                    .text_color(if active {
                        theme.on_primary_muted
                    } else {
                        theme.text_faint
                    })
                    .child(count.to_string()),
            ),
        );
    }

    let add_label = format!("Add {}", kind.label().to_lowercase());
    let toolbar = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(tabs)
        .child(note_add_button(
            "codex-add",
            add_label,
            IconName::Plus,
            theme,
            move |app, window, cx| app.open_codex_dialog(None, kind, window, cx),
            cx,
        ));

    let entries: Vec<&nugget_core::CodexEntry> = app.codex.entries_of(kind).collect();
    let add_label = format!("Add {}", kind.label().to_lowercase());
    let body = if entries.is_empty() {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(empty_state(
                "Nothing here yet",
                "Add a character, place or object to start your story bible.",
                theme,
            ))
            .child(note_add_button(
                "codex-add-empty",
                add_label,
                IconName::Plus,
                theme,
                move |app, window, cx| app.open_codex_dialog(None, kind, window, cx),
                cx,
            ))
            .into_any_element()
    } else {
        let mut grid = div().flex().flex_wrap().gap(px(12.));
        for (index, entry) in entries.iter().enumerate() {
            let id = entry.id;
            let name = entry.name.clone();
            let aliases = entry.aliases.clone();
            let description = entry.description.clone();
            let image = entry.image.clone();
            let initial = util::initial(&name);

            let mut card = div()
                .id(("codex-card", index))
                .w(px(280.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(14.))
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.elevated_bg);

            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .child(
                        div()
                            .w(px(30.))
                            .h(px(30.))
                            .rounded(px(15.))
                            .bg(theme.accent_soft)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(13.))
                            .text_color(theme.accent)
                            .child(initial),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(theme.display_font())
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(name),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .child(note_icon_button(
                                ("codex-edit", index),
                                IconName::Pencil,
                                theme,
                                move |app, window, cx| {
                                    app.open_codex_dialog(Some(id), kind, window, cx)
                                },
                                cx,
                            ))
                            .child(note_icon_button(
                                ("codex-delete", index),
                                IconName::Trash,
                                theme,
                                move |app, _, cx| {
                                    app.request_note_delete(NoteTarget::Codex(id), cx)
                                },
                                cx,
                            )),
                    ),
            );

            if let Some(image) = image.as_ref() {
                let path = app
                    .project
                    .as_ref()
                    .map(|project| project.root().join(image))
                    .unwrap_or_else(|| std::path::PathBuf::from(image));
                card = card.child(
                    div()
                        .w_full()
                        .h(px(120.))
                        .rounded(px(8.))
                        .overflow_hidden()
                        .bg(theme.field_bg)
                        .child(img(path).w_full().h_full().object_fit(ObjectFit::Cover)),
                );
            }

            if !aliases.is_empty() {
                card = card.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.text_muted)
                        .child(aliases.join(", ")),
                );
            }

            card = card.child(
                div()
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(if description.is_empty() {
                        theme.text_faint
                    } else {
                        theme.text_muted
                    })
                    .child(if description.is_empty() {
                        "No description yet.".to_string()
                    } else {
                        description
                    }),
            );

            grid = grid.child(card);
        }
        grid = grid.child(
            div()
                .id("codex-new-card")
                .w(px(280.))
                .min_h(px(140.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.elevated_bg)
                .cursor_pointer()
                .hover(|this| this.bg(theme.card_bg))
                .on_click(cx.listener(move |app, _, window, cx| {
                    app.open_codex_dialog(None, kind, window, cx)
                }))
                .child(icon(IconName::Plus, 20., theme.text_muted))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.text_muted)
                        .child(format!("Add {}", kind.label().to_lowercase())),
                ),
        );
        grid.into_any_element()
    };

    page(
        "codex",
        "Codex",
        "Reference entries for characters, places and objects.".into(),
        Some(toolbar.into_any_element()),
        theme,
        body,
    )
}

pub fn sequence(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;
    let Some(project) = app.project.as_ref() else {
        return div().into_any_element();
    };
    let poems: Vec<&Node> = project
        .outline()
        .into_iter()
        .filter(|(_, node)| node.kind == NodeKind::Poem)
        .map(|(_, node)| node)
        .collect();

    let mut rows = div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.elevated_bg)
        .overflow_hidden();

    for (index, node) in poems.iter().enumerate() {
        let id = node.id;
        rows = rows.child(
            div()
                .id(("sequence-row", index))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(14.))
                .py(px(10.))
                .border_b_1()
                .border_color(theme.border)
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover_bg))
                .on_click(cx.listener(move |app, _, window, cx| {
                    app.center_tab = CenterTab::Write;
                    app.open_node(id, window, cx);
                }))
                .child(
                    div()
                        .w(px(26.))
                        .text_size(px(11.))
                        .text_color(theme.text_faint)
                        .child(format!("{:02}", index + 1)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(theme.display_font())
                        .text_size(px(16.))
                        .child(node.title.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.text_muted)
                        .child(word_label(node.total_words())),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .child(
                            div()
                                .id(("sequence-up", index))
                                .w(px(22.))
                                .h(px(22.))
                                .rounded(px(5.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|this| this.bg(theme.selected_bg))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    cx.stop_propagation();
                                    app.move_node(id, -1, cx);
                                }))
                                .child(icon(IconName::ChevronUp, 13., theme.text_muted)),
                        )
                        .child(
                            div()
                                .id(("sequence-down", index))
                                .w(px(22.))
                                .h(px(22.))
                                .rounded(px(5.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|this| this.bg(theme.selected_bg))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    cx.stop_propagation();
                                    app.move_node(id, 1, cx);
                                }))
                                .child(icon(IconName::ChevronDown, 13., theme.text_muted)),
                        ),
                ),
        );
    }

    page(
        "sequence",
        "Sequence",
        format!(
            "{} poem{} in the collection",
            poems.len(),
            if poems.len() == 1 { "" } else { "s" }
        ),
        None,
        theme,
        if poems.is_empty() {
            empty_state(
                "No poems yet",
                "Poems in this collection will line up here.",
                theme,
            )
        } else {
            rows.into_any_element()
        },
    )
}

pub fn read_aloud(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    super::narration::read_aloud_view(app, cx)
}
