//! Read aloud UI: the Listen bar, the cost confirmation, the narration
//! (record / upload / sync) dialog, the Read aloud view and the Read aloud
//! settings page.

use gpui::{
    AnyElement, Context, FontStyle, FontWeight, HighlightStyle, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, StyledText, Window, div, px, rgba,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::select::Select;
use nugget_ai::speech::{VoiceGender, format_clock};
use nugget_core::{MarkState, NarrationSource, NarratorVoice};
use nugget_doc::BlockKind;

use crate::app::NuggetApp;
use crate::components::{icon, pill, progress_bar};
use crate::local_tts::LocalTts;
use crate::narration::{PanelMode, ReadKind, ReadState, SPEEDS, Voice, format_bytes};
use crate::routes::{CenterTab, Route};
use crate::settings::{SpeechEngine, font_family};
use crate::theme::AppTheme;

// ------------------------------------------------------------------ pieces

fn icon_button(
    id: impl Into<gpui::ElementId>,
    name: IconName,
    theme: AppTheme,
    enabled: bool,
    on_click: impl Fn(&mut NuggetApp, &mut Context<NuggetApp>) + 'static,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let mut button = div()
        .id(id.into())
        .w(px(28.))
        .h(px(28.))
        .rounded(px(7.))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(
            name,
            14.,
            if enabled {
                theme.text
            } else {
                theme.text_faint
            },
        ));
    if enabled {
        button = button
            .cursor_pointer()
            .hover(|this| this.bg(theme.hover_bg))
            .on_click(cx.listener(move |app, _, _, cx| on_click(app, cx)));
    }
    button.into_any_element()
}

fn text_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    primary: bool,
    theme: AppTheme,
    on_click: impl Fn(&mut NuggetApp, &mut Window, &mut Context<NuggetApp>) + 'static,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let label: gpui::SharedString = label.into();
    let button = div()
        .id(id.into())
        .px(px(12.))
        .py(px(6.))
        .rounded(px(7.))
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, window, cx| on_click(app, window, cx)))
        .child(label);
    if primary {
        button
            .bg(theme.primary_bg)
            .text_color(theme.primary_text)
            .into_any_element()
    } else {
        button
            .border_1()
            .border_color(theme.border)
            .bg(theme.elevated_bg)
            .text_color(theme.text)
            .hover(|this| this.bg(theme.hover_bg))
            .into_any_element()
    }
}

fn checkbox(
    id: &'static str,
    checked: bool,
    label: &'static str,
    theme: AppTheme,
    on_click: impl Fn(&mut NuggetApp, &mut Context<NuggetApp>) + 'static,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let mut boxed = div()
        .w(px(15.))
        .h(px(15.))
        .rounded(px(4.))
        .border_1()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(10.))
        .text_color(theme.on_accent);
    boxed = if checked {
        boxed.bg(theme.accent).border_color(theme.accent).child("✓")
    } else {
        boxed.border_color(theme.border_strong).bg(theme.field_bg)
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.5))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| on_click(app, cx)))
        .child(boxed)
        .child(label)
        .into_any_element()
}

fn chip(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    active: bool,
    theme: AppTheme,
    on_click: impl Fn(&mut NuggetApp, &mut Context<NuggetApp>) + 'static,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let label: gpui::SharedString = label.into();
    let chip = div()
        .id(id.into())
        .px(px(8.))
        .py(px(3.))
        .rounded(px(6.))
        .text_size(px(11.5))
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| on_click(app, cx)))
        .child(label);
    if active {
        chip.bg(theme.selected_bg)
            .text_color(theme.text)
            .font_weight(FontWeight::MEDIUM)
            .into_any_element()
    } else {
        chip.text_color(theme.text_muted)
            .hover(|this| this.bg(theme.hover_bg))
            .into_any_element()
    }
}

fn speed_label(speed: f32) -> String {
    let text = format!("{speed:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text}×")
}

fn backdrop(
    panel: AnyElement,
    on_close: fn(&mut NuggetApp, &mut Context<NuggetApp>),
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    div()
        .id("narration-backdrop")
        .occlude()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .bg(rgba(0x00000055))
        .flex()
        .items_center()
        .justify_center()
        .on_click(cx.listener(move |app, _, _, cx| on_close(app, cx)))
        .child(
            div()
                .id("narration-panel")
                .occlude()
                .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                .child(panel),
        )
        .into_any_element()
}

fn panel_shell(theme: AppTheme, width: f32) -> gpui::Div {
    div()
        .w(px(width))
        .max_h(px(640.))
        .p(px(20.))
        .rounded(px(12.))
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(12.))
}

fn title(text: impl Into<gpui::SharedString>, theme: AppTheme) -> AnyElement {
    let text: gpui::SharedString = text.into();
    div()
        .font_family(theme.display_font())
        .text_size(px(20.))
        .font_weight(FontWeight::BOLD)
        .child(text)
        .into_any_element()
}

fn row(label: &'static str, value: impl Into<gpui::SharedString>, theme: AppTheme) -> AnyElement {
    let value: gpui::SharedString = value.into();
    div()
        .flex()
        .justify_between()
        .gap(px(16.))
        .text_size(px(12.5))
        .child(div().text_color(theme.text_muted).child(label))
        .child(div().text_color(theme.text).child(value))
        .into_any_element()
}

// --------------------------------------------------------------- the player

/// Play/pause, previous, next and stop for the current reading.
fn transport(app: &NuggetApp, theme: AppTheme, cx: &mut Context<NuggetApp>) -> AnyElement {
    let Some(session) = app.reading.as_ref() else {
        return div().into_any_element();
    };
    let (play_icon, preparing) = match session.state {
        ReadState::Playing | ReadState::Gap(_) => (IconName::Pause, false),
        ReadState::Preparing => (IconName::Pause, true),
        _ => (IconName::Play, false),
    };
    let mut bar = div()
        .flex()
        .items_center()
        .gap(px(2.))
        .child(icon_button(
            "reading-prev",
            IconName::SkipBack,
            theme,
            true,
            |app, cx| app.reading_previous(cx),
            cx,
        ))
        .child(
            div()
                .id("reading-play")
                .w(px(32.))
                .h(px(32.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.primary_bg)
                .cursor_pointer()
                .on_click(cx.listener(|app, _, _, cx| app.toggle_reading(cx)))
                .child(icon(play_icon, 14., theme.primary_text)),
        )
        .child(icon_button(
            "reading-next",
            IconName::SkipForward,
            theme,
            true,
            |app, cx| app.reading_next(cx),
            cx,
        ))
        .child(icon_button(
            "reading-stop",
            IconName::Square,
            theme,
            true,
            |app, cx| app.stop_reading(cx),
            cx,
        ));
    if preparing {
        bar = bar.child(
            div()
                .pl(px(6.))
                .text_size(px(11.5))
                .text_color(theme.text_muted)
                .child("Preparing…"),
        );
    }
    bar.into_any_element()
}

fn speed_chips(app: &NuggetApp, theme: AppTheme, cx: &mut Context<NuggetApp>) -> AnyElement {
    let current = app.narration_speed();
    let mut chips = div().flex().items_center().gap(px(1.));
    for (index, speed) in SPEEDS.iter().enumerate() {
        let speed = *speed;
        chips = chips.child(chip(
            ("reading-speed", index),
            speed_label(speed),
            (current - speed).abs() < 0.01,
            theme,
            move |app, cx| app.set_narration_speed(speed, cx),
            cx,
        ));
    }
    chips.into_any_element()
}

/// The status line of a reading: voice, note or error with Retry.
fn reading_note(app: &NuggetApp, theme: AppTheme, cx: &mut Context<NuggetApp>) -> AnyElement {
    let Some(session) = app.reading.as_ref() else {
        return div().into_any_element();
    };
    let mut line = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .min_w_0()
        .text_size(px(11.5));
    if let ReadState::Failed(message) = &session.state {
        let short: String = message.chars().take(120).collect();
        return line
            .child(div().text_color(theme.danger).child(short))
            .child(text_button(
                "reading-retry",
                "Retry",
                false,
                theme,
                |app, _, cx| app.retry_reading(cx),
                cx,
            ))
            .into_any_element();
    }
    if let Some(voice) = &session.voice {
        line = line.child(div().text_color(theme.text_faint).child(voice.label()));
    }
    if let Some(note) = &session.note {
        let node = session.node;
        let sync_link = session.kind == ReadKind::Narration;
        let mut note_el = div()
            .id("reading-note")
            .text_color(theme.accent)
            .child(note.clone());
        if sync_link {
            note_el = note_el.cursor_pointer().underline().on_click(
                cx.listener(move |app, _, window, cx| app.open_narration_panel(node, window, cx)),
            );
        }
        line = line.child(note_el);
    }
    line.into_any_element()
}

/// The Listen bar above the status bar while something is being read.
pub fn listen_bar(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let session = app.reading.as_ref()?;
    // The Read aloud view has its own controls.
    if app.route == Route::Project
        && app.center_tab == CenterTab::ReadAloud
        && app.read_aloud_node() == Some(session.node)
    {
        return None;
    }
    let theme = app.theme;
    let kind_label = match session.kind {
        ReadKind::Speak => "Reading",
        ReadKind::ReadAloud => "Reading",
        ReadKind::Narration => "Your narration",
    };
    let heading = format!("{kind_label} · {}", session.title);
    let progress = session.progress_label();
    let narration = session.kind == ReadKind::Narration;
    let mut bar = div()
        .id("listen-bar")
        .occlude()
        .h(px(46.))
        .flex()
        .items_center()
        .gap(px(14.))
        .px(px(14.))
        .border_t_1()
        .border_color(theme.border)
        .bg(theme.elevated_bg)
        .child(icon(IconName::Headphones, 15., theme.accent))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w(px(160.))
                .max_w(px(280.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .child(heading),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(theme.text_muted)
                        .child(progress),
                ),
        )
        .child(transport(app, theme, cx));
    if !narration {
        bar = bar.child(speed_chips(app, theme, cx));
    }
    bar = bar.child(div().flex_1().min_w_0().child(reading_note(app, theme, cx)));
    Some(bar.into_any_element())
}

// ---------------------------------------------------------- cost confirmation

pub fn cost_dialog(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let confirm = app.voice_confirm.as_ref()?;
    let theme = app.theme;
    let session = &confirm.session;
    let Some(Voice::Ai {
        provider_name,
        model,
        voice,
        ..
    }) = &session.voice
    else {
        return None;
    };
    let gender = voice
        .gender
        .map(|gender| gender.label().to_string())
        .unwrap_or_else(|| "Voice".into());
    let estimate = &confirm.estimate;
    let minutes = (confirm.seconds / 60.0).ceil().max(1.0) as u64;
    let length = if minutes == 1 {
        "about 1 minute".to_string()
    } else {
        format!("about {minutes} minutes")
    };
    let chars = if estimate.cached_chars > 0 {
        format!(
            "{} to generate · {} already saved",
            crate::util::format_count(estimate.new_chars as u32),
            crate::util::format_count(estimate.cached_chars as u32)
        )
    } else {
        format!(
            "{} to generate",
            crate::util::format_count(estimate.new_chars as u32)
        )
    };
    // Cost in words an author understands: length, characters, and whose
    // credits it uses. Nugget can't know plan prices, so it names no figure.
    let credits = format!("This uses credits on your {provider_name} account.");
    let _ = model;
    let mut panel = panel_shell(theme, 440.)
        .child(title("Generate audio?", theme))
        .child(
            div()
                .text_size(px(13.))
                .text_color(theme.text_muted)
                .child(format!("{} · {length}", session.title)),
        )
        .child(row(
            "Voice",
            format!("{} · {provider_name} · {gender}", voice.name),
            theme,
        ))
        .child(row("Speed", speed_label(session.speed), theme))
        .child(row("Characters", chars, theme));
    if estimate.cached_chars > 0 {
        panel = panel.child(
            div()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child("Saved audio replays for free."),
        );
    }
    panel = panel.child(
        div()
            .text_size(px(12.5))
            .text_color(theme.text)
            .child(credits),
    );
    if estimate.expressions > 0 {
        let names = confirm.expression_names.join(", ");
        let names = match names.rfind(", ") {
            Some(at) if confirm.expression_names.len() > 1 => {
                format!("{} and {}", &names[..at], &names[at + 2..])
            }
            _ => names,
        };
        panel = panel.child(
            div()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child(format!(
                    "Includes {} expression{} such as {names}.",
                    estimate.expressions,
                    if estimate.expressions == 1 { "" } else { "s" }
                )),
        );
    }
    let dont_ask = confirm.dont_ask;
    panel = panel
        .child(checkbox(
            "voice-dont-ask",
            dont_ask,
            "Don't ask for readings under 2 minutes",
            theme,
            |app, cx| {
                if let Some(confirm) = app.voice_confirm.as_mut() {
                    confirm.dont_ask = !confirm.dont_ask;
                }
                cx.notify();
            },
            cx,
        ))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(text_button(
                    "voice-cancel",
                    "Cancel",
                    false,
                    theme,
                    |app, _, cx| app.cancel_voice(cx),
                    cx,
                ))
                .child(text_button(
                    "voice-generate",
                    "Generate",
                    true,
                    theme,
                    |app, _, cx| app.confirm_voice(cx),
                    cx,
                )),
        );
    Some(backdrop(
        panel.into_any_element(),
        |app, cx| app.cancel_voice(cx),
        cx,
    ))
}

// ------------------------------------------------------- narration dialog

pub fn narration_dialog(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    let panel_state = app.narration_panel.as_ref()?;
    let theme = app.theme;
    let node = panel_state.node;
    let mut panel = panel_shell(theme, 560.).child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(title(
                format!("Your narration · {}", panel_state.title),
                theme,
            ))
            .child(icon_button(
                "narration-close",
                IconName::X,
                theme,
                true,
                |app, cx| app.close_narration_panel(cx),
                cx,
            )),
    );

    match &panel_state.mode {
        PanelMode::Overview => {
            match &panel_state.narration {
                None => {
                    panel = panel.child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .text_color(theme.text_muted)
                            .child(
                                "Record yourself reading this, or upload a recording you made \
                                 elsewhere (WAV, MP3 or M4A). Tap along once and each line lights \
                                 up as it plays. No AI is involved and it works offline.",
                            ),
                    );
                }
                Some(narration) => {
                    let source = match narration.source {
                        NarrationSource::Recorded => "Recorded",
                        NarrationSource::Uploaded => "Uploaded",
                    };
                    let total = panel_state.units.len();
                    let synced = narration.marks.len().min(total);
                    let stale = narration.out_of_sync(&panel_state.units);
                    let mut summary = div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(12.5))
                        .child(format!(
                            "{source} · {}",
                            format_clock(narration.duration_ms as f64 / 1000.0)
                        ))
                        .child(pill(
                            if synced == 0 {
                                "Not synced yet".to_string()
                            } else {
                                format!("{synced} of {total} synced")
                            },
                            theme.accent_soft,
                            theme.accent,
                        ));
                    if stale > 0 {
                        summary = summary.child(pill(
                            format!("{stale} out of sync"),
                            theme.elevated_bg,
                            theme.danger,
                        ));
                    }
                    panel = panel.child(summary);
                }
            }
            let has = panel_state.narration.is_some();
            let synced = panel_state
                .narration
                .as_ref()
                .is_some_and(|narration| narration.is_synced());
            let mut actions = div().flex().flex_wrap().gap(px(8.));
            if has {
                actions = actions.child(text_button(
                    "narration-play",
                    "Play with read-along",
                    true,
                    theme,
                    move |app, _, cx| {
                        app.narration_panel = None;
                        app.play_narration(node, None, cx);
                    },
                    cx,
                ));
                actions = actions.child(text_button(
                    "narration-sync",
                    if synced { "Sync again" } else { "Sync now" },
                    !synced,
                    theme,
                    |app, _, cx| app.start_sync(0, cx),
                    cx,
                ));
            }
            actions = actions
                .child(text_button(
                    "narration-record",
                    if has { "Record again" } else { "Record" },
                    !has,
                    theme,
                    |app, _, cx| app.start_recording(cx),
                    cx,
                ))
                .child(text_button(
                    "narration-upload",
                    if has { "Upload another" } else { "Upload" },
                    false,
                    theme,
                    |app, window, cx| app.upload_narration(window, cx),
                    cx,
                ));
            if has {
                actions = actions.child(
                    div()
                        .id("narration-remove")
                        .px(px(10.))
                        .py(px(6.))
                        .text_size(px(12.5))
                        .text_color(theme.danger)
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| app.remove_narration(cx)))
                        .child("Remove"),
                );
            }
            panel = panel.child(actions);
            if synced {
                panel = panel.child(sync_list(app, None, theme, cx));
            }
        }
        PanelMode::Recording { recorder, next, .. } => {
            let paused = recorder.is_paused();
            let level = recorder.level();
            let elapsed = format_clock(recorder.elapsed().as_secs_f64());
            let next_line = panel_state
                .units
                .get(*next)
                .map(|unit| unit.preview.clone());
            panel = panel
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .w(px(10.))
                                .h(px(10.))
                                .rounded_full()
                                .bg(if paused { theme.text_faint } else { theme.danger }),
                        )
                        .child(
                            div()
                                .text_size(px(28.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(elapsed),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.text_muted)
                                .child(if paused { "Paused" } else { "Recording" }),
                        ),
                )
                .child(div().w_full().child(progress_bar(
                    level.sqrt(),
                    theme.hover_bg,
                    theme.success,
                )))
                .child(
                    div()
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .text_color(theme.text_muted)
                        .child("Press Space (or Next line) as you begin each line or paragraph. You can also sync later."),
                )
                .child(
                    div()
                        .p(px(10.))
                        .rounded(px(8.))
                        .bg(theme.elevated_bg)
                        .text_size(px(13.))
                        .child(match next_line {
                            Some(line) => format!("Next: {line}"),
                            None => "All lines marked. Stop when you're done.".into(),
                        }),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(text_button(
                            "record-next",
                            "Next line",
                            true,
                            theme,
                            |app, _, cx| app.mark_next_line(cx),
                            cx,
                        ))
                        .child(text_button(
                            "record-undo",
                            "Undo",
                            false,
                            theme,
                            |app, _, cx| app.undo_mark(cx),
                            cx,
                        ))
                        .child(text_button(
                            "record-pause",
                            if paused { "Resume" } else { "Pause" },
                            false,
                            theme,
                            |app, _, cx| app.toggle_recording_pause(cx),
                            cx,
                        ))
                        .child(div().flex_1())
                        .child(text_button(
                            "record-stop",
                            "Stop and save",
                            true,
                            theme,
                            |app, _, cx| app.finish_recording(cx),
                            cx,
                        )),
                );
        }
        PanelMode::Syncing {
            next,
            position,
            playing,
            ..
        } => {
            let next = *next;
            let total = panel_state.units.len();
            panel = panel
                .child(
                    div()
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .text_color(theme.text_muted)
                        .child("Press Space (or Mark line) the moment each line begins. Use − and + to fine-tune, ▶ to replay from a line."),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(20.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(format_clock(position.as_secs_f64())),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.text_muted)
                                .child(format!("{} of {total} marked", next.min(total))),
                        )
                        .child(div().flex_1())
                        .child(text_button(
                            "sync-mark",
                            "Mark line",
                            true,
                            theme,
                            |app, _, cx| app.mark_next_line(cx),
                            cx,
                        ))
                        .child(text_button(
                            "sync-pause",
                            if *playing { "Pause" } else { "Play" },
                            false,
                            theme,
                            |app, _, cx| app.toggle_sync_playback(cx),
                            cx,
                        ))
                        .child(text_button(
                            "sync-undo",
                            "Undo",
                            false,
                            theme,
                            |app, _, cx| app.undo_mark(cx),
                            cx,
                        ))
                        .child(text_button(
                            "sync-done",
                            "Done",
                            false,
                            theme,
                            |app, _, cx| app.finish_sync(cx),
                            cx,
                        )),
                )
                .child(sync_list(app, Some(next), theme, cx));
        }
    }

    if let Some(message) = &panel_state.message {
        panel = panel.child(
            div()
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(theme.accent)
                .child(message.clone()),
        );
    }
    if panel_state.busy {
        panel = panel.child(
            div()
                .text_size(px(12.))
                .text_color(theme.text_muted)
                .child("Working…"),
        );
    }
    Some(backdrop(
        panel.into_any_element(),
        |app, cx| app.close_narration_panel(cx),
        cx,
    ))
}

/// Every line with its start time, out-of-sync flag and fine-tune buttons.
fn sync_list(
    app: &NuggetApp,
    next: Option<usize>,
    theme: AppTheme,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let Some(panel) = app.narration_panel.as_ref() else {
        return div().into_any_element();
    };
    let narration = panel.narration.as_ref();
    let mut list = div()
        .id("sync-list")
        .max_h(px(300.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(1.));
    for (index, unit) in panel.units.iter().enumerate() {
        let mark = narration.and_then(|n| n.marks.iter().find(|m| m.block == unit.block));
        let stale = match (narration, mark) {
            (Some(n), Some(mark)) => n.state(mark, &panel.units) == MarkState::OutOfSync,
            _ => false,
        };
        let is_next = next == Some(index);
        let mut line = div()
            .id(("sync-row", index))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .text_size(px(12.))
            .child(
                div().w(px(44.)).text_color(theme.text_muted).child(
                    mark.map(|m| format_clock(m.start_ms as f64 / 1000.0))
                        .unwrap_or_else(|| "—".into()),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(unit.preview.clone()),
            );
        if is_next {
            line = line.bg(theme.accent_soft);
        }
        if stale {
            line = line.child(pill("Out of sync", theme.elevated_bg, theme.danger));
        }
        if mark.is_some() {
            line = line
                .child(icon_button(
                    ("nudge-back", index),
                    IconName::Minus,
                    theme,
                    true,
                    move |app, cx| app.nudge_mark(index, -100, cx),
                    cx,
                ))
                .child(icon_button(
                    ("nudge-on", index),
                    IconName::Plus,
                    theme,
                    true,
                    move |app, cx| app.nudge_mark(index, 100, cx),
                    cx,
                ));
        }
        line = line.child(icon_button(
            ("sync-from", index),
            IconName::Play,
            theme,
            true,
            move |app, cx| app.start_sync(index, cx),
            cx,
        ));
        list = list.child(line);
    }
    list.into_any_element()
}

// --------------------------------------------------------- read aloud

/// The Read aloud view: the poem in large type, or a script scene or segment
/// laid out simply. The line being read is highlighted; click a line to start
/// there.
pub fn read_aloud_view(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;
    let template = app
        .project
        .as_ref()
        .map(|project| project.template.id.as_str())
        .unwrap_or_default();
    let script = nugget_core::is_script(template);
    let unit = match template {
        "screenplay" => "scene",
        nugget_core::AUDIO_VIDEO => "segment",
        _ => "poem",
    };
    let Some(node) = app.read_aloud_node() else {
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme.text_muted)
            .child(format!("Choose a {unit} to read aloud."))
            .into_any_element();
    };
    let blocks = app.node_blocks(node, cx);
    let title = app
        .project
        .as_ref()
        .and_then(|project| project.node(node))
        .map(|node| node.title.clone())
        .unwrap_or_default();
    let has_narration = !script
        && app
            .project
            .as_ref()
            .is_some_and(|project| nugget_core::Narration::load(project.root(), node).is_some());
    let session = app.reading.as_ref().filter(|session| session.node == node);
    let active = session.and_then(|session| session.active.as_ref().map(|(block, _)| *block));
    let narrating = session.is_some_and(|session| session.kind == ReadKind::Narration);
    let body_font = font_family(&app.settings.typography.body);

    let mut controls = div().flex().items_center().gap(px(12.)).flex_wrap();
    if session.is_some() {
        controls = controls.child(transport(app, theme, cx));
        if !narrating {
            controls = controls.child(speed_chips(app, theme, cx));
        }
    } else {
        controls = controls.child(text_button(
            "poem-read",
            "Read aloud",
            true,
            theme,
            move |app, _, cx| app.read_aloud_from(node, 0, cx),
            cx,
        ));
        if has_narration {
            controls = controls.child(text_button(
                "poem-play-narration",
                "Play my reading",
                false,
                theme,
                move |app, _, cx| app.play_narration(node, None, cx),
                cx,
            ));
        }
    }
    if !script {
        controls = controls.child(text_button(
            "poem-narration",
            if has_narration {
                "Your narration…"
            } else {
                "Record or upload…"
            },
            false,
            theme,
            move |app, window, cx| app.open_narration_panel(node, window, cx),
            cx,
        ));
    }
    let gender = app.narrator_gender();
    controls = controls
        .child(div().flex_1())
        .child(chip(
            "poem-voice-female",
            "Female",
            gender == VoiceGender::Female,
            theme,
            |app, cx| app.set_narrator_voice(NarratorVoice::Female, cx),
            cx,
        ))
        .child(chip(
            "poem-voice-male",
            "Male",
            gender == VoiceGender::Male,
            theme,
            |app, cx| app.set_narrator_voice(NarratorVoice::Male, cx),
            cx,
        ));

    // Every line is a direct child of the scroll container, so the line
    // being read can be scrolled into view by index.
    let mut header = div()
        .w_full()
        .max_w(px(720.))
        .mx_auto()
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(
            div()
                .font_family(theme.display_font())
                .text_size(px(30.))
                .child(title),
        )
        .child(controls);
    if session.is_some() {
        header = header.child(reading_note(app, theme, cx));
    }

    let mut children: Vec<AnyElement> = vec![header.into_any_element()];
    let mut active_child = None;
    let mut any = false;
    if script {
        for (index, block) in blocks.iter().enumerate() {
            let empty = block.text.replace('\u{FFFC}', "").trim().is_empty();
            if empty {
                children.push(div().h(px(10.)).into_any_element());
                continue;
            }
            any = true;
            let is_active = active == Some(index);
            if is_active {
                active_child = Some(children.len());
            }
            let leading = block.text.len() - block.text.trim_start().len();
            let mut display = format!(
                "{}{}",
                "\u{00A0}".repeat(leading),
                block.text[leading..]
                    .replace('\u{FFFC}', "")
                    .replace(nugget_doc::LINE_BREAK, "\n")
            );
            if block.kind.is_upper() {
                // ASCII only, so tag ranges keep their byte offsets.
                display.make_ascii_uppercase();
            }
            // Tags read as stage directions: (sigh), dimmed and italic.
            let (display, tag_ranges) = nugget_doc::tags::parenthesized(&display);
            let tag_style = HighlightStyle {
                color: Some(theme.text_faint),
                font_style: Some(FontStyle::Italic),
                ..Default::default()
            };
            let text = StyledText::new(display)
                .with_highlights(tag_ranges.into_iter().map(|range| (range, tag_style)));
            let mut line = div()
                .id(("read-aloud-line", index))
                .w_full()
                .max_w(px(720.))
                .mx_auto()
                .px(px(10.))
                .py(px(2.))
                .rounded(px(6.))
                .font_family(body_font)
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover_bg))
                .on_click(cx.listener(move |app, _, _, cx| app.read_aloud_from(node, index, cx)))
                .child(text);
            match block.kind {
                BlockKind::SceneHeading => {
                    line = line
                        .mt(px(10.))
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text);
                }
                BlockKind::Character => {
                    line = line
                        .mt(px(9.))
                        .text_size(px(11.5))
                        .line_height(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_muted);
                }
                BlockKind::Parenthetical => {
                    line = line
                        .text_size(px(14.))
                        .line_height(px(21.))
                        .italic()
                        .text_color(theme.text_faint);
                }
                BlockKind::Action => {
                    line = line
                        .text_size(px(15.))
                        .line_height(px(23.))
                        .text_color(theme.text_muted);
                }
                BlockKind::Transition | BlockKind::Shot => {
                    line = line
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(theme.text_faint);
                }
                _ => {
                    line = line.text_size(px(16.5)).line_height(px(24.));
                }
            }
            if is_active {
                line = line.bg(theme.accent_soft).font_weight(FontWeight::MEDIUM);
            }
            children.push(line.into_any_element());
        }
    } else {
        for (index, block) in blocks.iter().enumerate() {
            let empty = block.text.replace('\u{FFFC}', "").trim().is_empty();
            if empty {
                children.push(div().h(px(18.)).into_any_element());
                continue;
            }
            any = true;
            let is_active = active == Some(index);
            if is_active {
                active_child = Some(children.len());
            }
            let heading = block.kind.is_heading();
            let leading = block.text.len() - block.text.trim_start().len();
            let display = format!(
                "{}{}",
                "\u{00A0}".repeat(leading),
                block.text[leading..]
                    .replace('\u{FFFC}', "")
                    .replace(nugget_doc::LINE_BREAK, "\n")
            );
            // Tags read as stage directions: (sigh), dimmed and italic.
            let (display, tag_ranges) = nugget_doc::tags::parenthesized(&display);
            let tag_style = HighlightStyle {
                color: Some(theme.text_faint),
                font_style: Some(FontStyle::Italic),
                ..Default::default()
            };
            let text = StyledText::new(display)
                .with_highlights(tag_ranges.into_iter().map(|range| (range, tag_style)));
            let mut line = div()
                .id(("poem-line", index))
                .w_full()
                .max_w(px(720.))
                .mx_auto()
                .px(px(10.))
                .py(px(2.))
                .rounded(px(6.))
                .font_family(body_font)
                .text_size(px(if heading { 24. } else { 20. }))
                .line_height(px(if heading { 34. } else { 32. }))
                .cursor_pointer()
                .hover(|this| this.bg(theme.hover_bg))
                .on_click(cx.listener(move |app, _, _, cx| {
                    let narrating = app
                        .reading
                        .as_ref()
                        .is_some_and(|s| s.node == node && s.kind == ReadKind::Narration);
                    if narrating {
                        app.play_narration(node, Some(index), cx);
                    } else {
                        app.read_aloud_from(node, index, cx);
                    }
                }))
                .child(text);
            if is_active {
                line = line.bg(theme.accent_soft).font_weight(FontWeight::MEDIUM);
            } else if active.is_some() {
                line = line.text_color(theme.text_muted);
            }
            if block.kind == BlockKind::Epigraph {
                line = line.italic().text_size(px(16.));
            }
            children.push(line.into_any_element());
        }
    }
    if !any {
        children.push(
            div()
                .w_full()
                .max_w(px(720.))
                .mx_auto()
                .text_size(px(13.))
                .text_color(theme.text_faint)
                .child(format!("This {unit} is empty."))
                .into_any_element(),
        );
    }
    children.push(
        div()
            .w_full()
            .max_w(px(720.))
            .mx_auto()
            .pt(px(16.))
            .text_size(px(11.5))
            .text_color(theme.text_faint)
            .child("Click a line to start there. Space plays and pauses; Escape stops.")
            .into_any_element(),
    );

    // Follow the reading: scroll once each time the line changes, so the
    // author can still scroll freely while a line is being read.
    if active_child != app.read_aloud_followed {
        app.read_aloud_followed = active_child;
        if let Some(child) = active_child {
            app.read_aloud_scroll.scroll_to_item(child);
        }
    }

    div()
        .id("read-aloud")
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_y_scroll()
        .track_scroll(&app.read_aloud_scroll)
        .bg(theme.page_bg)
        .px(px(32.))
        .py(px(28.))
        .children(children)
        .into_any_element()
}

// ------------------------------------------------------------- settings

pub fn read_aloud_settings(app: &mut NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    let theme = app.theme;
    let has_key = app.voice_provider_choice().is_some();
    let has_project = app.project.is_some();
    let gender = app.narrator_gender();

    let card = || {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(16.))
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.elevated_bg)
    };
    let label = |text: &'static str| {
        div()
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(text)
    };
    let hint = |text: &'static str| {
        div()
            .text_size(px(11.5))
            .line_height(px(16.))
            .text_color(theme.text_muted)
            .child(text)
    };

    let engine = app.settings.speech_engine;
    let mut engines = div().flex().gap(px(4.));
    for (id, name, choice) in [
        ("engine-cloud", "Cloud", SpeechEngine::Cloud),
        ("engine-system", "System", SpeechEngine::System),
        ("engine-kokoro", "Kokoro (local)", SpeechEngine::Kokoro),
        ("engine-kitten", "Kitten (local)", SpeechEngine::Kitten),
        ("engine-pocket", "Pocket (local)", SpeechEngine::Pocket),
    ] {
        engines = engines.child(chip(
            id,
            name,
            engine == choice,
            theme,
            move |app, cx| {
                app.stop_reading(cx);
                app.voice_preview_task = None;
                app.voice_list.previewing = None;
                app.settings.speech_engine = choice;
                app.settings.save();
                if choice == SpeechEngine::Cloud {
                    app.load_voices(false, cx);
                }
                cx.notify();
            },
            cx,
        ));
    }
    let mut engine_card = card().child(label("Speech engine")).child(engines);
    if let Some(local) = LocalTts::from_settings(engine) {
        let hint_text = |text: String| {
            div()
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(theme.text_muted)
                .child(text)
        };
        let note = if local == LocalTts::Pocket {
            "; speed follows the model's pace"
        } else {
            ""
        };
        engine_card = engine_card.child(hint_text(format!(
            "Runs offline after a one-time model download of about {} MB{note}. No API key needed.",
            (local.total_bytes() as f64 / 1_000_000.).round(),
        )));
        if let Some(progress) = app.local_downloads.get(&engine) {
            let total = local.total_bytes();
            let received = progress
                .load(std::sync::atomic::Ordering::Relaxed)
                .min(total);
            engine_card = engine_card
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.text_muted)
                        .child(format!(
                            "Downloading {}… {}% · {:.1} of {:.1} MB",
                            local.title(),
                            received * 100 / total,
                            received as f64 / 1_000_000.,
                            total as f64 / 1_000_000.,
                        )),
                )
                .child(progress_bar(
                    received as f32 / total as f32,
                    theme.hover_bg,
                    theme.accent,
                ));
        } else if !local.installed() {
            engine_card = engine_card.child(div().flex().child(text_button(
                format!("download-{}", local.id()),
                format!("Download {}", local.title()),
                true,
                theme,
                move |app, _, cx| app.install_local(engine, cx),
                cx,
            )));
        } else {
            if local == LocalTts::Kokoro {
                let mut accents = div().flex().gap(px(4.));
                for (id, name, british) in [
                    ("kokoro-us", "US English", false),
                    ("kokoro-uk", "British English", true),
                ] {
                    accents = accents.child(chip(
                        id,
                        name,
                        app.settings.kokoro_british == british,
                        theme,
                        move |app, cx| {
                            app.settings.kokoro_british = british;
                            app.settings.save();
                            cx.notify();
                        },
                        cx,
                    ));
                }
                engine_card = engine_card.child(accents);
            }
            let mut previews = div().flex().gap(px(4.));
            for (key, gender) in [("female", VoiceGender::Female), ("male", VoiceGender::Male)] {
                let name = local.voice(app.settings.kokoro_british, gender).name;
                previews = previews.child(text_button(
                    format!("preview-{}-{key}", local.id()),
                    format!("Preview {name}"),
                    false,
                    theme,
                    move |app, _, cx| app.preview_local(engine, gender, cx),
                    cx,
                ));
            }
            engine_card = engine_card.child(if app.voice_list.previewing.is_some() {
                hint("Preparing preview…").into_any_element()
            } else {
                previews.into_any_element()
            });
        }
        if let Some(error) = app.local_errors.get(&engine) {
            engine_card = engine_card.child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.danger)
                    .child(error.clone()),
            );
        }
    }

    let provider = card()
        .child(label("Voice provider and model"))
        .child(hint(
            "Gemini or ElevenLabs. Without a key, Nugget reads with the system voice.",
        ))
        .child(
            div().w(px(320.)).h(px(32.)).child(
                Select::new(&app.voice_model_select)
                    .w(px(320.))
                    .placeholder("Choose a voice model")
                    .search_placeholder("Search models"),
            ),
        );

    let mut narrator = card().child(label("Narrator for this book"));
    if has_project {
        narrator = narrator.child(
            div()
                .flex()
                .gap(px(4.))
                .child(chip(
                    "settings-voice-female",
                    "Female",
                    gender == VoiceGender::Female,
                    theme,
                    |app, cx| app.set_narrator_voice(NarratorVoice::Female, cx),
                    cx,
                ))
                .child(chip(
                    "settings-voice-male",
                    "Male",
                    gender == VoiceGender::Male,
                    theme,
                    |app, cx| app.set_narrator_voice(NarratorVoice::Male, cx),
                    cx,
                )),
        );
    } else {
        narrator = narrator.child(hint("Open a book to choose its narrator."));
    }

    // Voice list.
    let mut voices = card().child(
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(label("Voice"))
            .child(div().flex_1())
            .child(chip(
                "voice-filter-any",
                "Any",
                app.voice_list.filter.is_none(),
                theme,
                |app, cx| {
                    app.voice_list.filter = None;
                    cx.notify();
                },
                cx,
            ))
            .child(chip(
                "voice-filter-female",
                "Female",
                app.voice_list.filter == Some(VoiceGender::Female),
                theme,
                |app, cx| {
                    app.voice_list.filter = Some(VoiceGender::Female);
                    cx.notify();
                },
                cx,
            ))
            .child(chip(
                "voice-filter-male",
                "Male",
                app.voice_list.filter == Some(VoiceGender::Male),
                theme,
                |app, cx| {
                    app.voice_list.filter = Some(VoiceGender::Male);
                    cx.notify();
                },
                cx,
            ))
            .child(icon_button(
                "voice-refresh",
                IconName::RefreshCw,
                theme,
                has_key,
                |app, cx| app.load_voices(true, cx),
                cx,
            )),
    );
    if !has_key {
        voices = voices.child(hint(
            "Add a Gemini or ElevenLabs key in AI Providers to choose a voice.",
        ));
    } else if app.voice_list.loading {
        voices = voices.child(hint("Loading voices…"));
    } else {
        if let Some(error) = &app.voice_list.error {
            voices = voices.child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.danger)
                    .child(error.clone()),
            );
        }
        let provider_id = app.voice_list.provider_id.clone();
        let in_use: Vec<String> = [VoiceGender::Female, VoiceGender::Male]
            .iter()
            .filter_map(|g| app.chosen_voice(&provider_id, *g).map(|v| v.id))
            .collect();
        let mut list = div()
            .id("voice-list")
            .max_h(px(320.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(1.));
        let filter = app.voice_list.filter;
        for (index, voice) in app
            .voice_list
            .voices
            .iter()
            .filter(|voice| filter.is_none() || voice.gender == filter)
            .enumerate()
        {
            let picked = in_use.contains(&voice.id);
            let previewing = app.voice_list.previewing.as_deref() == Some(voice.id.as_str());
            let pick = voice.clone();
            let preview = voice.clone();
            let mut details = Vec::new();
            if let Some(gender) = voice.gender {
                details.push(gender.label().to_string());
            }
            if let Some(accent) = &voice.accent {
                details.push(accent.clone());
            }
            let mut line = div()
                .id(("voice-row", index))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .py(px(5.))
                .rounded(px(6.))
                .text_size(px(12.5))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(voice.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(theme.text_muted)
                        .child(details.join(" · ")),
                )
                .child(icon_button(
                    ("voice-preview", index),
                    if previewing {
                        IconName::AudioLines
                    } else {
                        IconName::Play
                    },
                    theme,
                    !previewing,
                    move |app, cx| app.preview_voice(preview.clone(), cx),
                    cx,
                ));
            if picked {
                line = line.bg(theme.selected_bg).child(
                    div()
                        .w(px(52.))
                        .text_size(px(11.5))
                        .text_color(theme.accent)
                        .child("In use"),
                );
            } else {
                line = line.child(
                    div()
                        .id(("voice-use", index))
                        .w(px(52.))
                        .text_size(px(11.5))
                        .text_color(theme.link)
                        .cursor_pointer()
                        .on_click(
                            cx.listener(move |app, _, _, cx| app.pick_voice(pick.clone(), cx)),
                        )
                        .child("Use"),
                );
            }
            list = list.child(line);
        }
        voices = voices.child(list).child(hint(
            "Picking a voice also sets the book's narrator to that voice's gender.",
        ));
    }
    voices = voices.child(checkbox(
        "settings-skip-small",
        app.settings.voice_skip_small,
        "Don't ask for readings under 2 minutes",
        theme,
        |app, cx| {
            app.settings.voice_skip_small = !app.settings.voice_skip_small;
            app.settings.save();
            cx.notify();
        },
        cx,
    ));

    let mut cache = card().child(label("Voice cache"));
    if has_project {
        let size = format_bytes(app.voice_cache_size());
        cache = cache
            .child(hint(
                "Generated audio is kept so replaying costs nothing. It lives in your Caches \
                 folder, not in the book.",
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .child(format!("This book · {size}")),
                    )
                    .child(text_button(
                        "clear-voice-cache",
                        "Clear voice cache",
                        false,
                        theme,
                        |app, _, cx| app.clear_voice_cache(cx),
                        cx,
                    )),
            );
    } else {
        cache = cache.child(hint("Open a book to see its voice cache."));
    }

    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .max_w(px(680.))
        .child(
            div()
                .font_family(theme.display_font())
                .text_size(px(30.))
                .child("Read aloud"),
        )
        .child(engine_card)
        .children((engine == SpeechEngine::Cloud).then_some(provider))
        .child(narrator)
        .children((engine == SpeechEngine::Cloud).then_some(voices))
        .child(cache)
        .into_any_element()
}
