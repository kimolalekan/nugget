//! The welcome window: new/open, recent projects, and settings.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window, div, px, rgb,
};
use gpui_kit::assets::IconName;

use crate::app::NuggetApp;
use crate::components::{animated_logo_mark, icon};
use crate::routes::{Route, SettingsSection};
use crate::theme::AppTheme;
use crate::util;

fn action_row(
    id: &'static str,
    icon_name: IconName,
    title: &'static str,
    subtitle: Option<&'static str>,
    shortcut: Option<&'static str>,
    primary: bool,
    theme: AppTheme,
    on_click: impl Fn(&mut NuggetApp, &mut Window, &mut Context<NuggetApp>) + 'static,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let (background, border, title_color, muted_color) = if primary {
        (
            theme.primary_bg,
            theme.primary_bg,
            theme.primary_text,
            theme.on_primary_muted,
        )
    } else {
        (theme.card_bg, theme.border, theme.text, theme.text_muted)
    };

    let mut text = div().flex_1().flex().flex_col().gap(px(1.)).child(
        div()
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(title_color)
            .child(title),
    );
    if let Some(subtitle) = subtitle {
        text = text.child(
            div()
                .text_size(px(11.5))
                .text_color(muted_color)
                .child(subtitle),
        );
    }

    let mut row = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(12.))
        .w_full()
        .px(px(18.))
        .py(px(11.))
        .rounded(px(12.))
        .bg(background)
        .border_1()
        .border_color(border)
        .cursor_pointer()
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| on_click(this, window, cx)))
        .child(icon(icon_name, 16., title_color))
        .child(text);
    if let Some(shortcut) = shortcut {
        row = row.child(
            div()
                .text_size(px(12.))
                .text_color(muted_color)
                .child(shortcut),
        );
    }
    if !primary {
        row = row.hover(|this| this.bg(theme.hover_bg));
    }
    row.into_any_element()
}

fn tile_colors(template: &str) -> (Hsla, Hsla) {
    match template {
        "Fiction" => (rgb(0x2E4A3A).into(), rgb(0xEDE6D6).into()),
        "Poem" => (rgb(0xD9C7A8).into(), rgb(0x5A4A2E).into()),
        _ => (rgb(0x1F2A44).into(), rgb(0xE9E2D2).into()),
    }
}

/// A compact secondary button for the empty recent pane.
fn quiet_button(
    id: &'static str,
    icon_name: IconName,
    label: &'static str,
    theme: AppTheme,
    on_click: impl Fn(&mut NuggetApp, &mut Window, &mut Context<NuggetApp>) + 'static,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(13.))
        .py(px(8.))
        .rounded(px(9.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.card_bg)
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| on_click(app, window, cx)))
        .child(icon(icon_name, 14., theme.text_muted))
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .child(label),
        )
        .into_any_element()
}

pub fn render(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;

    let mut upper = div()
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px(px(40.))
        .py(px(32.))
        .child(animated_logo_mark(
            104.,
            app.dark,
            app.welcome_mark_start,
            cx.reduce_motion(),
        ))
        .child(
            div()
                .pt(px(14.))
                .font_family(theme.display_font())
                .text_size(px(52.))
                .font_weight(FontWeight::NORMAL)
                .child("Nugget"),
        )
        .child(
            div()
                .pt(px(6.))
                .text_size(px(15.5))
                .italic()
                .font_family(theme.body_font())
                .text_color(theme.text_muted)
                .child("A quiet place to write your book."),
        )
        .child(
            div()
                .mt(px(26.))
                .w_full()
                .max_w(px(400.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(action_row(
                    "welcome-new",
                    IconName::Plus,
                    "New project",
                    Some("Book, poem or script"),
                    Some("⌘N"),
                    true,
                    theme,
                    |app, _, cx| {
                        app.route = Route::NewProject;
                        app.notice = None;
                        cx.notify();
                    },
                    cx,
                ))
                .child(action_row(
                    "welcome-open",
                    IconName::Folder,
                    "Open project...",
                    None,
                    Some("⌘O"),
                    false,
                    theme,
                    |app, window, cx| app.open_project_dialog(window, cx),
                    cx,
                )),
        );

    if let Some(notice) = app.notice.clone() {
        upper = upper.child(
            div()
                .mt(px(12.))
                .text_size(px(12.5))
                .text_color(theme.accent)
                .child(notice),
        );
    }

    upper = upper.child(
        div()
            .mt(px(18.))
            .text_size(px(11.5))
            .text_color(theme.text_faint)
            .child(format!("Version {}", env!("CARGO_PKG_VERSION"))),
    );

    let mut list = div()
        .id("recent-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(2.))
        .pt(px(8.));

    if app.recents.is_empty() {
        list = list.child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .pb(px(26.))
                .child(
                    div()
                        .w(px(48.))
                        .h(px(48.))
                        .rounded(px(14.))
                        .bg(theme.selected_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(IconName::BookOpenText, 22., theme.accent)),
                )
                .child(
                    div()
                        .pt(px(4.))
                        .font_family(theme.display_font())
                        .text_size(px(26.))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(theme.text)
                        .child("Start writing your masterpiece"),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.text_muted)
                        .child("New and opened books appear here. Set things up first, or start a project."),
                )
                .child(
                    div()
                        .pt(px(8.))
                        .flex()
                        .gap(px(8.))
                        .child(quiet_button(
                            "welcome-empty-book-settings",
                            IconName::Settings,
                            "Book settings",
                            theme,
                            |app, _, cx| {
                                app.route = Route::Settings;
                                app.settings_section = SettingsSection::Editor;
                                cx.notify();
                            },
                            cx,
                        ))
                        .child(quiet_button(
                            "welcome-empty-ai",
                            IconName::Sparkles,
                            "AI assistance",
                            theme,
                            |app, _, cx| {
                                app.route = Route::Settings;
                                app.settings_section = SettingsSection::Providers;
                                cx.notify();
                            },
                            cx,
                        )),
                ),
        );
    }

    for (index, recent) in app.recents.iter().enumerate() {
        let active = index == 0;
        let path = recent.path.clone();
        let title = recent.title.clone();
        let subtitle = recent.subtitle();
        let when = recent.when();
        let (tile_bg, tile_fg) = tile_colors(&recent.template);
        let reveal_path = recent.path.clone();
        let group: gpui::SharedString = format!("recent-{index}").into();

        let tile = div()
            .flex_none()
            .w(px(44.))
            .h(px(44.))
            .rounded(px(10.))
            .bg(tile_bg)
            .flex()
            .items_center()
            .justify_center()
            .font_family(theme.display_font())
            .text_size(px(20.))
            .text_color(tile_fg)
            .child(util::initial(&recent.title));

        // The time, swapped for a "Show in Finder" folder button on hover, in
        // the same slot so nothing moves.
        let trailing = div()
            .flex_none()
            .relative()
            .flex()
            .items_center()
            .justify_end()
            .min_w(px(96.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.text_muted)
                    .group_hover(group.clone(), |this| this.opacity(0.))
                    .child(when),
            )
            .child(
                div()
                    .id(("recent-reveal", index))
                    .absolute()
                    .right_0()
                    .w(px(30.))
                    .h(px(30.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(0.)
                    .group_hover(group.clone(), |this| this.opacity(1.))
                    .hover(|this| this.bg(theme.elevated_bg))
                    .cursor_pointer()
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new("Show in Finder")
                            .build(window, cx)
                    })
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        cx.reveal_path(&reveal_path);
                    }))
                    .child(icon(IconName::Folder, 15., theme.text_muted)),
            );

        let mut row = div()
            .id(("recent-row", index))
            .group(group)
            .flex()
            .items_center()
            .gap(px(14.))
            .px(px(14.))
            .py(px(9.))
            .rounded(px(10.))
            .cursor_pointer()
            .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                app.open_project_path(path.clone(), window, cx);
                app.editor.update(cx, |editor, cx| editor.focus(window, cx));
            }));

        if active {
            row = row.bg(theme.selected_bg);
        } else {
            row = row.hover(|this| this.bg(theme.hover_bg));
        }

        list = list.child(
            row.child(tile)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(14.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text)
                                .truncate()
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(theme.text_muted)
                                .truncate()
                                .child(subtitle),
                        ),
                )
                .child(trailing),
        );
    }

    let recent_section = div()
        .h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .bg(theme.elevated_bg)
        // GPUI clips children to a square box, so the pane rounds its own
        // outer corners to match the card (20 px less the 1 px border).
        .rounded_tr(px(19.))
        .rounded_br(px(19.))
        .border_l_1()
        .border_color(theme.border)
        .px(px(28.))
        .pt(px(26.))
        .pb(px(16.))
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_muted)
                .child("RECENT"),
        )
        .child(list);

    let settings_button = div()
        .id("welcome-settings")
        .absolute()
        .top(px(14.))
        .right(px(14.))
        .w(px(32.))
        .h(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_click(cx.listener(|app, _, _, cx| {
            app.route = Route::Settings;
            app.settings_section = SettingsSection::General;
            cx.notify();
        }))
        .child(icon(IconName::Settings, 16., theme.text_muted));

    div()
        .relative()
        .size_full()
        .flex()
        .justify_center()
        .bg(theme.page_bg)
        .p(px(40.))
        .child(
            div()
                .w_full()
                .max_w(px(1000.))
                .h_full()
                .grid()
                .grid_cols(2)
                .grid_rows(1)
                .rounded(px(20.))
                .bg(theme.card_bg)
                .border_1()
                .border_color(theme.border)
                .overflow_hidden()
                .child(upper)
                .child(recent_section),
        )
        .child(settings_button)
        .into_any_element()
}
