//! The center column: the chapter page with its title and the live editor.
//! Other top tabs render their own pages here.

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};

use crate::app::NuggetApp;
use crate::routes::CenterTab;
use crate::settings::{font_family, font_is_italic, font_is_medium};

use super::book_views;

pub fn render(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    match app.center_tab {
        CenterTab::Write => render_write(app, cx),
        CenterTab::Corkboard => book_views::corkboard(app, cx),
        CenterTab::Outline => book_views::outline(app, cx),
        CenterTab::Research => book_views::research(app, cx),
        CenterTab::Ideas => book_views::ideas(app, cx),
        CenterTab::Timeline => book_views::timeline(app, cx),
        CenterTab::Codex => book_views::codex(app, cx),
        CenterTab::Sequence => book_views::sequence(app, cx),
        CenterTab::ReadAloud => book_views::read_aloud(app, cx),
    }
}

fn proofread_bar(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let session = app.proofread.clone()?;
    let theme = app.theme;
    let pending = session.pending();
    let stale = session.stale();

    let label: String = if session.running {
        if session.total > 0 {
            format!(
                "Proofreading… {} of {}",
                session.done.min(session.total),
                session.total
            )
        } else {
            "Proofreading…".to_string()
        }
    } else if let Some(error) = &session.error {
        error.to_string()
    } else if let Some(message) = &session.message {
        message.to_string()
    } else if pending == 0 && stale > 0 {
        format!("{stale} out of date")
    } else if pending == 0 {
        "No corrections left".to_string()
    } else {
        let mut text = format!(
            "{pending} correction{}",
            if pending == 1 { "" } else { "s" }
        );
        if stale > 0 {
            text.push_str(&format!(" · {stale} out of date"));
        }
        text
    };

    let is_error = session.error.is_some();
    let mut bar = div()
        .id("proofread-bar")
        .mt(px(10.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(8.))
        .border_1()
        .border_color(if is_error { theme.danger } else { theme.border })
        .bg(theme.elevated_bg)
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(if is_error {
                    theme.danger
                } else if session.running {
                    theme.text_muted
                } else {
                    theme.text
                })
                .child(label),
        )
        .child(div().flex_1());

    let button = |id: &'static str, text: &'static str| {
        div()
            .id(id)
            .px(px(8.))
            .py(px(3.))
            .rounded(px(6.))
            .border_1()
            .border_color(theme.border)
            .text_size(px(11.))
            .text_color(theme.text)
            .cursor_pointer()
            .hover(|this| this.bg(theme.hover_bg))
            .child(text)
    };

    if session.running {
        bar = bar.child(
            button("proofread-cancel", "Cancel")
                .on_click(cx.listener(|app, _, _, cx| app.dismiss_proofread(cx))),
        );
    } else if session.error.is_some() || session.message.is_some() {
        bar = bar.child(
            button("proofread-done", "Done")
                .on_click(cx.listener(|app, _, _, cx| app.dismiss_proofread(cx))),
        );
    } else {
        if pending > 0 {
            bar = bar
                .child(
                    button("proofread-previous", "Previous")
                        .on_click(cx.listener(|app, _, _, cx| app.proofread_step(false, cx))),
                )
                .child(
                    button("proofread-next", "Next")
                        .on_click(cx.listener(|app, _, _, cx| app.proofread_step(true, cx))),
                )
                .child(
                    div()
                        .id("proofread-accept-all")
                        .px(px(9.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .bg(theme.primary_bg)
                        .text_color(theme.primary_text)
                        .text_size(px(11.))
                        .cursor_pointer()
                        .on_click(
                            cx.listener(|app, _, window, cx| app.proofread_accept_all(window, cx)),
                        )
                        .child("Accept all"),
                )
                .child(
                    button("proofread-reject-all", "Reject all")
                        .on_click(cx.listener(|app, _, _, cx| app.proofread_reject_all(cx))),
                );
        }
        bar = bar.child(
            div()
                .id("proofread-close")
                .px(px(7.))
                .py(px(3.))
                .rounded(px(6.))
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover_bg))
                .on_click(cx.listener(|app, _, _, cx| app.dismiss_proofread(cx)))
                .child("×"),
        );
    }

    Some(bar.into_any_element())
}

fn render_write(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;
    let Some(project) = app.project.as_ref() else {
        return div().into_any_element();
    };
    let Some(node) = app.current.and_then(|id| project.node(id)) else {
        return div()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme.text_muted)
            .child("Select a part, chapter or scene to start writing.")
            .into_any_element();
    };

    let template_id = project.template.id.as_str();

    let mut header_chips = div().flex().flex_wrap().gap(px(6.));
    let mut has_header_chips = false;
    if template_id == "fiction" {
        for (key, label) in [
            ("pov", "POV"),
            ("place", "Place"),
            ("time", "Time"),
            ("goal", "Goal"),
        ] {
            if let Some(value) = node.fields.get(key) {
                has_header_chips = true;
                header_chips = header_chips.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(9.))
                        .py(px(4.))
                        .rounded(px(7.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.elevated_bg)
                        .child(
                            div()
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_faint)
                                .child(label),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.text)
                                .child(value.clone()),
                        ),
                );
            }
        }
    } else if template_id == "poem" {
        let doc = app.editor.read(cx).doc();
        let text = doc.text().replace(nugget_doc::LINE_BREAK, "\n");
        let lines = text.lines().filter(|line| !line.trim().is_empty()).count();
        let stanzas = text
            .split("\n\n")
            .filter(|stanza| !stanza.trim().is_empty())
            .count();
        has_header_chips = true;
        for label in [
            format!("{lines} line{}", if lines == 1 { "" } else { "s" }),
            format!("{stanzas} stanza{}", if stanzas == 1 { "" } else { "s" }),
            "Whitespace preserved".to_string(),
        ] {
            header_chips = header_chips.child(
                div()
                    .px(px(9.))
                    .py(px(4.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.elevated_bg)
                    .text_size(px(11.5))
                    .text_color(theme.text_muted)
                    .child(label),
            );
        }
    }
    let mut header = div().flex().flex_col().pt(px(16.));
    if has_header_chips {
        header = header.child(header_chips);
    }
    header = header.child(
        div()
            .pt(px(10.))
            .font_family(font_family(&app.settings.typography.title))
            .text_size(px(40.))
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(px(46.))
            .text_color(theme.text)
            .child(node.title.clone()),
    );
    if node.kind.has_synopsis() && !node.synopsis.is_empty() {
        let italic = font_is_italic(&app.settings.typography.subtitle);
        let medium = font_is_medium(&app.settings.typography.subtitle);
        let mut subtitle = div()
            .pt(px(6.))
            .font_family(font_family(&app.settings.typography.subtitle))
            .text_size(px(16.5))
            .text_color(theme.text_muted);
        if italic {
            subtitle = subtitle.italic();
        }
        if medium {
            subtitle = subtitle.font_weight(FontWeight::MEDIUM);
        }
        header = header.child(subtitle.child(node.synopsis.clone()));
    }

    let column = div()
        .w_full()
        .max_w(px(680.))
        .h_full()
        .flex()
        .flex_col()
        .child(header)
        .children(proofread_bar(app, cx))
        .child(div().pt(px(14.)).child(app.editor_toolbar.clone()))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .pt(px(8.))
                .child(app.editor.clone()),
        );

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .bg(theme.editor_bg)
        .text_color(theme.text)
        .px(px(40.))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .justify_center()
                .child(column),
        )
        .into_any_element()
}
