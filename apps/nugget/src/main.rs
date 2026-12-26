//! Nugget: a writing tool for authors.
//!
//! The app is a shell with routes. `main` only boots the window and wires the
//! global key bindings; screens live in `views/`.

// GPUI's derive macros expand to `gpui::...` paths.
extern crate gpui_kit as gpui;

mod app;
mod assistant;
mod book_details;
mod components;
mod cover;
mod font_library;
mod fonts;
mod keys;
mod kitten;
mod kokoro;
mod local_tts;

mod menus;
mod narration;
mod paths;
mod pocket;
mod proofread;
mod recent;
mod routes;
mod settings;
mod theme;
mod util;
mod views;

use std::path::PathBuf;

use gpui::{
    App, AppContext, Bounds, KeyBinding, TitlebarOptions, WindowBounds, WindowOptions, point, px,
    size,
};
use nugget_core::Project;

use crate::app::NuggetApp;

gpui_kit::actions!(
    nugget,
    [
        Quit,
        Save,
        NewSection,
        NewBook,
        OpenProject,
        ToggleAssistant,
        NewConversation,
        AiActions,
        OpenKeys,
        TakeSnapshot,
        ExportAll,
        ToggleDark,
        FindInChapter,
        Dismiss
    ]
);

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let project = initial_project();

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            fonts::install(cx);
            font_library::load_into_gpui(cx);
            nugget_export::register_fonts(fonts::export_bytes());
            nugget_editor::init(cx);
            bind_app_keys(cx);
            menus::bind_keys(cx);
            menus::register_global(cx);
            cx.set_menus(menus::build(None));

            let bounds = Bounds::centered(None, size(px(1280.), px(860.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Nugget".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(16.), px(19.))),
                }),
                ..Default::default()
            };

            let result = gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| NuggetApp::new(project, window, cx))
            });
            let (_, app_entity) = match result {
                Ok(value) => value,
                Err(err) => {
                    eprintln!("Nugget couldn't open its window: {err:#}");
                    cx.quit();
                    return;
                }
            };

            let entity = app_entity.clone();
            cx.on_action(move |_: &Quit, cx| {
                let _ = entity.update(cx, |app, cx| app.save_now(cx));
                cx.quit();
            });

            let entity = app_entity.clone();
            cx.on_app_quit(move |cx| {
                let entity = entity.clone();
                let _ = entity.update(cx, |app, cx| app.save_now(cx));
                async {}
            })
            .detach();

            cx.activate(true);
        });
}

fn initial_project() -> Option<Project> {
    std::env::args()
        .nth(1)
        .and_then(|argument| Project::open(PathBuf::from(argument)).ok())
}

fn bind_app_keys(cx: &mut App) {
    #[cfg(target_os = "macos")]
    let m = "cmd";
    #[cfg(not(target_os = "macos"))]
    let m = "ctrl";

    let key = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };

    cx.bind_keys([
        KeyBinding::new(key(format!("{m}-q")), Quit, None),
        KeyBinding::new(key(format!("{m}-s")), Save, None),
        KeyBinding::new(key(format!("{m}-l")), ToggleAssistant, None),
        KeyBinding::new(key(format!("{m}-,")), OpenKeys, None),
        KeyBinding::new(key(format!("{m}-shift-l")), NewConversation, None),
        KeyBinding::new(key(format!("{m}-shift-d")), ToggleDark, None),
        KeyBinding::new(key(format!("{m}-j")), AiActions, None),
        KeyBinding::new(key(format!("{m}-n")), NewBook, Some("Welcome")),
        KeyBinding::new(key(format!("{m}-o")), OpenProject, Some("Welcome")),
        KeyBinding::new(key(format!("{m}-n")), NewSection, Some("ProjectView")),
        KeyBinding::new(
            key(format!("{m}-shift-s")),
            TakeSnapshot,
            Some("ProjectView"),
        ),
        KeyBinding::new(key(format!("{m}-shift-e")), ExportAll, Some("ProjectView")),
        KeyBinding::new(key("escape".to_string()), Dismiss, None),
    ]);
}
