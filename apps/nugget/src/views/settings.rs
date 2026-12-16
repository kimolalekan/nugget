//! The Settings screen: a section rail on the left and one panel on the right.

use std::sync::{LazyLock, Mutex};

use gpui::base::ElementExt as _;
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Pixels, StatefulInteractiveElement, Styled, Window, div, point, px, rgb, size,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::select::Select;

use crate::app::NuggetApp;
use crate::components::{TOP_BAR_INSET, brand_image, icon};
use crate::recent;
use crate::routes::{Route, SettingsSection};
use crate::settings::{
    AppearanceMode, FontKind, SyncTarget, font_family, font_is_italic, font_is_medium,
};
use crate::theme::AppTheme;

/// Bounds of the four font triggers, kept for the dropdown's anchor.
static FONT_TRIGGER_BOUNDS: LazyLock<Mutex<[Option<Bounds<Pixels>>; 4]>> =
    LazyLock::new(|| Mutex::new([None, None, None, None]));

pub fn render(
    app: &mut NuggetApp,
    _window: &mut Window,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let theme = app.theme;
    let has_project = app.project.is_some();

    let top = div()
        .h(px(52.))
        .flex()
        .items_center()
        .gap(px(10.))
        .pl(px(TOP_BAR_INSET))
        .pr(px(16.))
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.chrome_bg)
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Settings"),
        )
        .child(div().flex_1())
        .child(
            div()
                .id("settings-back")
                .text_size(px(12.5))
                .text_color(theme.accent)
                .underline()
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.route = if has_project {
                        Route::Project
                    } else {
                        Route::Welcome
                    };
                    cx.notify();
                }))
                .child(if has_project {
                    "Back to writing"
                } else {
                    "Back to welcome"
                }),
        );

    let content: AnyElement = match app.settings_section {
        SettingsSection::Providers => app.keys.clone().into_any_element(),
        section => div()
            .id("settings-content")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .px(px(48.))
            .py(px(36.))
            .child(section_content(app, section, cx))
            .into_any_element(),
    };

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
                .child(sidebar(app, theme, cx))
                .child(content),
        )
        .into_any_element()
}

fn sidebar(app: &NuggetApp, theme: AppTheme, cx: &mut Context<NuggetApp>) -> AnyElement {
    let mut nav = div()
        .w(px(240.))
        .h_full()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(14.))
        .bg(theme.panel_bg)
        .border_r_1()
        .border_color(theme.border);
    nav = nav
        .child(section_button(
            "settings-general",
            IconName::Settings,
            SettingsSection::General,
            app,
            theme,
            cx,
        ))
        .child(section_button(
            "settings-appearance",
            IconName::Palette,
            SettingsSection::Appearance,
            app,
            theme,
            cx,
        ))
        .child(section_button(
            "settings-editor",
            IconName::Type,
            SettingsSection::Editor,
            app,
            theme,
            cx,
        ))
        .child(section_button(
            "settings-providers",
            IconName::KeyRound,
            SettingsSection::Providers,
            app,
            theme,
            cx,
        ))
        .child(section_button(
            "settings-read-aloud",
            IconName::AudioLines,
            SettingsSection::ReadAloud,
            app,
            theme,
            cx,
        ))
        .child(section_button(
            "settings-shortcuts",
            IconName::Keyboard,
            SettingsSection::Shortcuts,
            app,
            theme,
            cx,
        ))
        .child(div().flex_1())
        .child(
            div()
                .px(px(10.))
                .text_size(px(10.5))
                .text_color(theme.text_faint)
                .child(format!("Nugget {}", env!("CARGO_PKG_VERSION"))),
        );
    nav.into_any_element()
}

fn section_button(
    id: &'static str,
    icon_name: IconName,
    section: SettingsSection,
    app: &NuggetApp,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let active = app.settings_section == section;
    let icon_color = if active { theme.text } else { theme.text_muted };
    let mut button = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(9.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(6.))
        .text_size(px(12.5))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, window, cx| {
            app.set_settings_section(section, cx);
            if section == SettingsSection::ReadAloud {
                app.prepare_read_aloud_settings(window, cx);
            }
        }))
        .child(icon(icon_name, 15., icon_color));
    if active {
        button = button
            .bg(theme.selected_bg)
            .text_color(theme.text)
            .font_weight(FontWeight::MEDIUM);
    } else {
        button = button
            .text_color(theme.text)
            .hover(|this| this.bg(theme.hover_bg));
    }
    button.child(section.label()).into_any_element()
}

fn section_content(
    app: &mut NuggetApp,
    section: SettingsSection,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    match section {
        SettingsSection::General => general(app, cx),
        SettingsSection::Appearance => appearance(app, cx),
        SettingsSection::Editor => editor_settings(app, cx),
        SettingsSection::Shortcuts => shortcuts(app.theme),
        SettingsSection::Providers => div().into_any_element(),
        SettingsSection::ReadAloud => super::narration::read_aloud_settings(app, cx),
    }
}

fn page_title(title: &'static str, blurb: &'static str, theme: AppTheme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .font_family(theme.display_font())
                .text_size(px(30.))
                .child(title),
        )
        .child(
            div()
                .max_w(px(640.))
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(theme.text_muted)
                .child(blurb),
        )
        .into_any_element()
}

fn card(theme: AppTheme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(16.))
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.elevated_bg)
}

fn info_row(label: &str, value: String, theme: AppTheme) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .py(px(5.))
        .text_size(px(12.5))
        .child(div().text_color(theme.text_muted).child(label.to_string()))
        .child(div().text_color(theme.text).child(value))
        .into_any_element()
}

fn general(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;
    let about = card(theme)
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("About"),
        )
        .child(info_row(
            "Version",
            env!("CARGO_PKG_VERSION").to_string(),
            theme,
        ))
        .child(info_row("Platform", "macOS".to_string(), theme));

    let language = card(theme)
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Language"),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child("Choose the language for Nugget's interface. Translations are coming soon."),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .child("Interface language"),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .child(format!("Currently {}.", app.settings.language.label())),
                        ),
                )
                .child(
                    div().w(px(200.)).h(px(32.)).child(
                        Select::new(&app.language_select)
                            .w(px(200.))
                            .search_placeholder("Search languages"),
                    ),
                ),
        );

    let destinations = div().flex().gap(px(8.)).children(
        SyncTarget::ALL
            .into_iter()
            .enumerate()
            .map(|(index, target)| sync_destination(index, target, app.settings.sync, theme, cx)),
    );

    let sync = card(theme)
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Sync"),
        )
        .child(div().text_size(px(12.)).text_color(theme.text_muted).child(
            "Mirror a copy of Nugget's settings to a cloud folder. Book files are not moved.",
        ))
        .child(destinations)
        .child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_faint)
                .child(app.settings.sync_status()),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(page_title(
            "General",
            "App information and where Nugget keeps a synced copy of these settings.",
            theme,
        ))
        .child(about)
        .child(language)
        .child(paste_preferences(app, theme, cx))
        .child(sync)
        .into_any_element()
}

fn paste_preferences(
    app: &mut NuggetApp,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let on = app.settings.remove_paste_markers;
    card(theme)
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Pasting"),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child("Choose how pasted text is cleaned up before it enters the chapter."),
        )
        .child(
            div()
                .id("setting-remove-markers")
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .py(px(4.))
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| {
                    app.settings.remove_paste_markers = !app.settings.remove_paste_markers;
                    app.settings.save();
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .child("Remove reference markers when pasting"),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .child("Strips markers like [4] from pasted text. Off by default."),
                        ),
                )
                .child(
                    div()
                        .px(px(9.))
                        .py(px(3.))
                        .rounded(px(999.))
                        .text_size(px(11.5))
                        .bg(if on { theme.accent } else { theme.elevated_bg })
                        .text_color(if on {
                            theme.primary_text
                        } else {
                            theme.text_muted
                        })
                        .child(if on { "On" } else { "Off" }),
                ),
        )
        .into_any_element()
}

fn sync_destination(
    index: usize,
    target: SyncTarget,
    current: SyncTarget,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let active = target == current;
    let mark = match target {
        SyncTarget::Off => icon(
            IconName::HardDrive,
            16.,
            if active {
                theme.accent
            } else {
                theme.text_muted
            },
        )
        .into_any_element(),
        SyncTarget::ICloud => brand_image("apple", 16.),
        SyncTarget::GoogleDrive => brand_image("google-drive", 16.),
    };
    let status = match target {
        SyncTarget::Off => "This Mac",
        _ if target.available() => "Available",
        _ => "Not installed",
    };
    let status_color = if target != SyncTarget::Off && !target.available() {
        theme.text_faint
    } else {
        theme.text_muted
    };

    let mut chip = div()
        .id(("sync-destination", index))
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(9.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(9.))
        .border_1()
        .border_color(if active { theme.accent } else { theme.border })
        .cursor_pointer()
        .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| app.set_sync(target, cx)))
        .hover(move |this| {
            this.bg(if active {
                theme.selected_bg
            } else {
                theme.hover_bg
            })
        })
        .bg(if active {
            theme.selected_bg
        } else {
            theme.field_bg
        })
        .child(
            div()
                .w(px(30.))
                .h(px(30.))
                .rounded(px(8.))
                .bg(rgb(0xF3EFE6))
                .flex()
                .items_center()
                .justify_center()
                .child(mark),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .flex_col()
                .gap(px(1.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(target.label()),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(status_color)
                        .child(status),
                ),
        );

    if active {
        chip = chip.child(icon(IconName::Check, 14., theme.accent));
    }

    chip.into_any_element()
}

fn appearance(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;

    let mode = card(theme)
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Theme mode"),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child("Follow the system appearance or keep a light or dark look at all times."),
        )
        .child(
            div()
                .flex()
                .gap(px(8.))
                .children(
                    AppearanceMode::ALL
                        .into_iter()
                        .enumerate()
                        .map(|(index, mode)| {
                            appearance_button(index, mode, app.settings.appearance, theme, cx)
                        }),
                ),
        );

    let palette =
        card(theme)
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Palette"),
            )
            .child(div().text_size(px(12.)).text_color(theme.text_muted).child(
                "Nugget uses warm paper tones. One borrows Atom One's cool, neutral contrast.",
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("Theme"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(theme.text_muted)
                                    .child(format!(
                                        "Using {}.",
                                        app.settings.theme.variant_label(app.dark)
                                    )),
                            ),
                    )
                    .child(
                        div().w(px(200.)).h(px(32.)).child(
                            Select::new(&app.theme_select)
                                .w(px(200.))
                                .search_placeholder("Search themes"),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(swatch(theme.accent, theme))
                    .child(swatch(theme.success, theme))
                    .child(swatch(theme.danger, theme))
                    .child(swatch(theme.text, theme))
                    .child(swatch(theme.field_bg, theme)),
            );

    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(page_title(
            "Appearance",
            "Choose how Nugget looks. System is the default and follows your Mac.",
            theme,
        ))
        .child(mode)
        .child(palette)
        .into_any_element()
}

fn appearance_button(
    index: usize,
    mode: AppearanceMode,
    current: AppearanceMode,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let active = mode == current;
    let icon_name = match mode {
        AppearanceMode::System => IconName::Monitor,
        AppearanceMode::Light => IconName::Sun,
        AppearanceMode::Dark => IconName::Moon,
    };
    let fg = if active {
        theme.accent
    } else {
        theme.text_muted
    };

    div()
        .id(("appearance-mode", index))
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(7.))
        .px(px(10.))
        .py(px(10.))
        .rounded(px(8.))
        .border_1()
        .border_color(if active { theme.accent } else { theme.border })
        .bg(if active {
            theme.selected_bg
        } else {
            theme.field_bg
        })
        .cursor_pointer()
        .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| app.set_appearance(mode, cx)))
        .hover(move |this| {
            this.bg(if active {
                theme.selected_bg
            } else {
                theme.hover_bg
            })
        })
        .child(icon(icon_name, 15., fg))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(if active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active { theme.text } else { theme.text_muted })
                .child(mode.label()),
        )
        .into_any_element()
}

fn swatch(color: gpui::Hsla, theme: AppTheme) -> AnyElement {
    div()
        .w(px(22.))
        .h(px(22.))
        .rounded(px(6.))
        .bg(color)
        .border_1()
        .border_color(theme.border)
        .into_any_element()
}

fn editor_settings(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;
    let books = recent::library_count();
    let chapters = app
        .project
        .as_ref()
        .map(|project| {
            project
                .outline()
                .into_iter()
                .filter(|(_, node)| !node.kind.is_container())
                .count()
        })
        .unwrap_or(0);

    let stats = div()
        .flex()
        .gap(px(28.))
        .child(stat("Books in your library", books.to_string(), theme))
        .child(stat("Chapters in this book", chapters.to_string(), theme));

    let mut fonts = div().flex().flex_col().gap(px(8.));
    for (index, kind) in FontKind::ALL.iter().enumerate() {
        fonts = fonts.child(font_row(index, *kind, app, theme, cx));
    }

    let fonts_card = card(theme)
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Fonts"),
        )
        .child(fonts);

    let subtitle_italic = font_is_italic(&app.settings.typography.subtitle);
    let subtitle_medium = font_is_medium(&app.settings.typography.subtitle);
    let mut subtitle = div()
        .font_family(font_family(&app.settings.typography.subtitle))
        .text_size(px(14.))
        .text_color(theme.text_muted);
    if subtitle_italic {
        subtitle = subtitle.italic();
    }
    if subtitle_medium {
        subtitle = subtitle.font_weight(FontWeight::MEDIUM);
    }

    let preview = card(theme)
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Preview"),
        )
        .child(
            div()
                .font_family(font_family(&app.settings.typography.title))
                .text_size(px(28.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("The Itch of Not Knowing"),
        )
        .child(
            subtitle
                .child("The science of curiosity: why partial knowledge pulls harder than none."),
        )
        .child(
            div()
                .font_family(font_family(&app.settings.typography.body))
                .text_size(px(13.))
                .line_height(px(20.))
                .child(
                    "Curiosity rarely begins with ignorance. It begins with a little knowledge, \
                     just enough to notice that something is missing.",
                ),
        )
        .child(
            div()
                .font_family(font_family(&app.settings.typography.note))
                .text_size(px(11.))
                .text_color(theme.text_muted)
                .child("1  Footnotes and endnotes use the notes font."),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(page_title(
            "Editor and typography",
            "Choose the fonts used in the manuscript. The editor and preview update immediately.",
            theme,
        ))
        .child(stats)
        .child(fonts_card)
        .child(preview)
        .into_any_element()
}

fn stat(label: &'static str, value: String, theme: AppTheme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child(label),
        )
        .child(
            div()
                .font_family(theme.body_font())
                .text_size(px(24.))
                .child(value),
        )
        .into_any_element()
}

fn font_row(
    index: usize,
    kind: FontKind,
    app: &NuggetApp,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let current = kind.get(&app.settings.typography).to_string();
    let trigger = div()
        .id(("font-trigger", index))
        .w(px(200.))
        .h(px(32.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .px(px(10.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.field_bg)
        .cursor_pointer()
        .hover(|this| this.bg(theme.hover_bg))
        .on_prepaint(move |bounds, _, _| {
            if let Ok(mut guard) = FONT_TRIGGER_BOUNDS.lock() {
                guard[index] = Some(bounds);
            }
        })
        .on_click(cx.listener(move |app, _, window, cx| {
            let anchor = FONT_TRIGGER_BOUNDS
                .lock()
                .ok()
                .and_then(|guard| guard[index])
                .unwrap_or_else(|| Bounds {
                    origin: point(px(0.), px(0.)),
                    size: size(px(200.), px(32.)),
                });
            app.open_font_menu(kind, anchor, window, cx);
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.5))
                .text_color(theme.text)
                .child(current),
        )
        .child(icon(IconName::ChevronDown, 14., theme.text_muted));

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .py(px(6.))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .child(kind.label()),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.text_muted)
                        .child(kind.description()),
                ),
        )
        .child(trigger)
        .into_any_element()
}

fn shortcuts(theme: AppTheme) -> AnyElement {
    let groups: [(&str, &[(&str, &str)]); 4] = [
        (
            "Writing",
            &[
                ("Bold", "⌘B"),
                ("Italic", "⌘I"),
                ("Underline", "⌘U"),
                ("Strikethrough", "⌘⇧X"),
                ("Code", "⌘E"),
            ],
        ),
        (
            "Blocks and lists",
            &[
                ("Heading 1 / 2 / 3", "⌘1 ⌘2 ⌘3"),
                ("Paragraph", "⌘0"),
                ("Bullet / numbered / task", "⌘⇧8 ⌘⇧7 ⌘⇧T"),
                ("Quote / poem / scene break", "⌘⇧9 ⌘⇧P ⌘⇧↩"),
                ("Indent / outdent", "⌘] ⌘["),
            ],
        ),
        (
            "App",
            &[
                ("Save", "⌘S"),
                ("New section", "⌘N"),
                ("Assistant", "⌘⇧A"),
                ("Settings", "⌘,"),
                ("Snapshot", "⌘⇧S"),
                ("Export .nugget", "⌘⇧E"),
                ("Light / dark", "⌘⇧L"),
            ],
        ),
        (
            "Navigation",
            &[
                ("Move by word", "⌥← ⌥→"),
                ("Line start / end", "⌘← ⌘→"),
                ("Document start / end", "⌘↑ ⌘↓"),
                ("Undo / redo", "⌘Z ⌘⇧Z"),
                ("Select all / copy / cut / paste", "⌘A ⌘C ⌘X ⌘V"),
            ],
        ),
    ];

    let mut list = div().flex().flex_col().gap(px(12.));
    for (title, rows) in groups {
        let mut group = card(theme).child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        );
        for (action, keys) in rows {
            group = group.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .py(px(4.))
                    .text_size(px(12.))
                    .child(div().text_color(theme.text).child(*action))
                    .child(
                        div()
                            .px(px(7.))
                            .py(px(2.))
                            .rounded(px(5.))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.field_bg)
                            .font_family(theme.mono_font())
                            .text_size(px(11.))
                            .text_color(theme.text_muted)
                            .child(*keys),
                    ),
            );
        }
        list = list.child(group);
    }

    div()
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(page_title(
            "Keyboard shortcuts",
            "Everything in the writing view is reachable from the keyboard.",
            theme,
        ))
        .child(list)
        .into_any_element()
}
