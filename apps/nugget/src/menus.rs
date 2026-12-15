//! The native menu bar: every workspace action, with its shortcut.
//!
//! Menus are the single list of commands. The shortcuts shown next to each
//! item come from the key bindings, and macOS greys out an item whenever no
//! view handles its action (formatting with no chapter open, for example).
//! The menus are rebuilt when a book opens or closes, so the View and Book
//! menus use that book's words (New poem, Timeline, Read aloud…).

use gpui::{App, KeyBinding, Menu, MenuItem, OsAction};
use nugget_doc::BlockKind;
use nugget_editor::ScriptElement;
use nugget_editor::actions as ed;

use crate::app::{GoToPage as GoToPageState, InsertPicker, NoteDialog, NuggetApp};
use crate::routes::{CenterTab, Route, SettingsSection};
use crate::{
    AiActions, ExportAll, FindInChapter, NewBook, NewSection, OpenKeys, OpenProject, Quit, Save,
    TakeSnapshot, ToggleAssistant, ToggleDark,
};

gpui_kit::actions!(
    nugget,
    [
        HideNugget,
        HideOthers,
        ShowAll,
        Minimize,
        Zoom,
        CloseBook,
        BookDetails,
        GoToPage,
        ToggleFocus,
        ShowStatistics,
        OpenCover,
        AddChapter,
        AddPart,
        Proofread,
        ReadAloud,
        StopReading,
        OpenNarration,
        TogglePageMarkers,
        ReadAloudSettings,
        AddMatter,
        ImportFile,
        InsertCodexEntry,
        ViewTab1,
        ViewTab2,
        ViewTab3,
        ViewTab4,
        ViewTab5,
        ViewTab6,
    ]
);

/// The `n`th view tab action (0-based), for the View menu.
fn view_tab(index: usize) -> Option<Box<dyn gpui::Action>> {
    let action: Box<dyn gpui::Action> = match index {
        0 => Box::new(ViewTab1),
        1 => Box::new(ViewTab2),
        2 => Box::new(ViewTab3),
        3 => Box::new(ViewTab4),
        4 => Box::new(ViewTab5),
        5 => Box::new(ViewTab6),
        _ => return None,
    };
    Some(action)
}

/// Which tab a `ViewTab` action opens for the given template.
pub(crate) fn tab_for(template: &str, index: usize) -> Option<CenterTab> {
    CenterTab::for_template(template).get(index).copied()
}

const SCREENPLAY_ELEMENTS: [ScriptElement; 7] = [
    ScriptElement {
        kind: BlockKind::SceneHeading,
        label: "Scene heading",
        shortcut: "⌘1",
    },
    ScriptElement {
        kind: BlockKind::Action,
        label: "Action",
        shortcut: "⌘2",
    },
    ScriptElement {
        kind: BlockKind::Character,
        label: "Character",
        shortcut: "⌘3",
    },
    ScriptElement {
        kind: BlockKind::Parenthetical,
        label: "Parenthetical",
        shortcut: "⌘4",
    },
    ScriptElement {
        kind: BlockKind::Dialogue,
        label: "Dialogue",
        shortcut: "⌘5",
    },
    ScriptElement {
        kind: BlockKind::Transition,
        label: "Transition",
        shortcut: "⌘6",
    },
    ScriptElement {
        kind: BlockKind::Shot,
        label: "Shot",
        shortcut: "⌘7",
    },
];

const AUDIO_VIDEO_ELEMENTS: [ScriptElement; 6] = [
    ScriptElement {
        kind: BlockKind::Character,
        label: "Speaker",
        shortcut: "⌘3",
    },
    ScriptElement {
        kind: BlockKind::Dialogue,
        label: "Line",
        shortcut: "⌘5",
    },
    ScriptElement {
        kind: BlockKind::Parenthetical,
        label: "Delivery",
        shortcut: "⌘4",
    },
    ScriptElement {
        kind: BlockKind::Action,
        label: "Cue",
        shortcut: "⌘2",
    },
    ScriptElement {
        kind: BlockKind::SceneHeading,
        label: "Scene heading",
        shortcut: "⌘1",
    },
    ScriptElement {
        kind: BlockKind::Transition,
        label: "Transition",
        shortcut: "⌘6",
    },
];

/// The elements a script template offers, in picker and menu order.
pub(crate) fn script_elements(template: &str) -> &'static [ScriptElement] {
    if template == nugget_core::AUDIO_VIDEO {
        &AUDIO_VIDEO_ELEMENTS
    } else {
        &SCREENPLAY_ELEMENTS
    }
}

fn element_action(kind: BlockKind) -> Option<Box<dyn gpui::Action>> {
    let action: Box<dyn gpui::Action> = match kind {
        BlockKind::SceneHeading => Box::new(ed::ElementSceneHeading),
        BlockKind::Action => Box::new(ed::ElementAction),
        BlockKind::Character => Box::new(ed::ElementCharacter),
        BlockKind::Parenthetical => Box::new(ed::ElementParenthetical),
        BlockKind::Dialogue => Box::new(ed::ElementDialogue),
        BlockKind::Transition => Box::new(ed::ElementTransition),
        BlockKind::Shot => Box::new(ed::ElementShot),
        _ => return None,
    };
    Some(action)
}

/// Words that change with the template.
struct Words {
    section: &'static str,
    chapter: &'static str,
}

fn words(template: Option<&str>) -> Words {
    match template {
        Some("poem") => Words {
            section: "New poem",
            chapter: "New section",
        },
        Some(nugget_core::AUDIO_VIDEO) => Words {
            section: "New segment",
            chapter: "New chapter",
        },
        Some("fiction") => Words {
            section: "New scene",
            chapter: "New chapter",
        },
        _ => Words {
            section: "New section",
            chapter: "New chapter",
        },
    }
}

/// Builds the menu bar for the open book's template (or none).
pub fn build(template: Option<&str>) -> Vec<Menu> {
    let words = words(template);

    let mut view_items = Vec::new();
    if let Some(template) = template {
        for (index, tab) in CenterTab::for_template(template).iter().enumerate() {
            if let Some(action) = view_tab(index) {
                view_items.push(MenuItem::Action {
                    name: tab.label().into(),
                    action,
                    os_action: None,
                    checked: false,
                    disabled: false,
                });
            }
        }
        view_items.push(MenuItem::separator());
    }
    view_items.extend([
        MenuItem::action("Focus mode", ToggleFocus),
        MenuItem::action("Show assistant", ToggleAssistant),
        MenuItem::action("Show page markers", TogglePageMarkers),
        MenuItem::separator(),
        MenuItem::action("Dark appearance", ToggleDark),
        MenuItem::action("Zoom window", Zoom),
    ]);

    let mut book_items = vec![
        MenuItem::action(words.section, NewSection),
        MenuItem::action(words.chapter, AddChapter),
    ];
    if template != Some("poem") {
        book_items.push(MenuItem::action("New part", AddPart));
    }
    book_items.extend([
        MenuItem::separator(),
        MenuItem::action("Add front or back matter…", AddMatter),
        MenuItem::separator(),
        MenuItem::action("Book details…", BookDetails),
        MenuItem::action("Statistics and goals…", ShowStatistics),
    ]);
    if !template.is_some_and(nugget_core::is_script) {
        book_items.push(MenuItem::action("Cover studio…", OpenCover));
    }

    let element_menu =
        if let Some(template) = template.filter(|template| nugget_core::is_script(template)) {
            let mut items: Vec<MenuItem> = script_elements(template)
                .iter()
                .filter_map(|element| {
                    element_action(element.kind).map(|action| MenuItem::Action {
                        name: element.label.into(),
                        action,
                        os_action: None,
                        checked: false,
                        disabled: false,
                    })
                })
                .collect();
            items.extend([
                MenuItem::separator(),
                MenuItem::action("Bold", ed::ToggleBold),
                MenuItem::action("Italic", ed::ToggleItalic),
                MenuItem::action("Underline", ed::ToggleUnderline),
            ]);
            Menu::new("Element").items(items)
        } else {
            Menu::new("Format").items([
                MenuItem::submenu(Menu::new("Paragraph style").items([
                    MenuItem::action("Body", ed::Paragraph),
                    MenuItem::action("Heading 1", ed::Heading1),
                    MenuItem::action("Heading 2", ed::Heading2),
                    MenuItem::action("Heading 3", ed::Heading3),
                    MenuItem::action("Quote", ed::Quote),
                    MenuItem::action("Poem lines", ed::PoemLines),
                ])),
                MenuItem::separator(),
                MenuItem::action("Bold", ed::ToggleBold),
                MenuItem::action("Italic", ed::ToggleItalic),
                MenuItem::action("Underline", ed::ToggleUnderline),
                MenuItem::action("Strikethrough", ed::ToggleStrike),
                MenuItem::separator(),
                MenuItem::submenu(Menu::new("List").items([
                    MenuItem::action("Bulleted", ed::BulletList),
                    MenuItem::action("Numbered", ed::OrderedList),
                    MenuItem::action("Checklist", ed::TaskList),
                ])),
                MenuItem::action("Link…", ed::SetLink),
            ])
        };

    let insert_menu = match template {
        Some("screenplay") => {
            Some(Menu::new("Insert").items([MenuItem::action("Codex entry…", InsertCodexEntry)]))
        }
        Some(template) if nugget_core::is_script(template) => None,
        _ => Some(Menu::new("Insert").items([
            MenuItem::action("Table", ed::InsertTable),
            MenuItem::action("Diagram or image…", ed::InsertDiagram),
            MenuItem::action("Scene break", ed::InsertSceneBreak),
            MenuItem::action("Divider", ed::InsertHorizontalRule),
        ])),
    };

    let mut menus = vec![
        Menu::new("Nugget").items([
            MenuItem::action("Settings…", OpenKeys),
            MenuItem::separator(),
            MenuItem::action("Hide Nugget", HideNugget),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit Nugget", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New project…", NewBook),
            MenuItem::action("Open book…", OpenProject),
            MenuItem::action("Import a file…", ImportFile),
            MenuItem::action("Close book", CloseBook),
            MenuItem::separator(),
            MenuItem::action("Save", Save),
            MenuItem::action("Save snapshot", TakeSnapshot),
            MenuItem::separator(),
            MenuItem::action("Export…", ExportAll),
            MenuItem::action("Book details…", BookDetails),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", ed::Undo, OsAction::Undo),
            MenuItem::os_action("Redo", ed::Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", ed::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", ed::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", ed::Paste, OsAction::Paste),
            MenuItem::os_action("Select all", ed::SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::action("Find in Chapter…", FindInChapter),
            MenuItem::action("Go to page…", GoToPage),
        ]),
        element_menu,
    ];
    if let Some(insert_menu) = insert_menu {
        menus.push(insert_menu);
    }
    menus.extend([
        Menu::new("View").items(view_items),
        Menu::new("Book").items(book_items),
        Menu::new("Tools").items([
            MenuItem::action("Ask assistant…", AiActions),
            MenuItem::action("Proofread chapter", Proofread),
            MenuItem::separator(),
            MenuItem::action("Read aloud", ReadAloud),
            MenuItem::action("Stop reading", StopReading),
            MenuItem::action("Your narration…", OpenNarration),
            MenuItem::separator(),
            MenuItem::action("Read aloud settings…", ReadAloudSettings),
            MenuItem::action("AI providers…", OpenKeys),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
        ]),
    ]);
    menus
}

/// Shortcuts for the new menu actions. Chosen around the editor's own
/// (⌘0–3 headings, ⌘B/I/U, ⌘K link, ⌘J AI, ⇧⌘P poem lines).
pub fn bind_keys(cx: &mut App) {
    #[cfg(target_os = "macos")]
    let m = "cmd";
    #[cfg(not(target_os = "macos"))]
    let m = "ctrl";
    let key = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    cx.bind_keys([
        KeyBinding::new(key(format!("{m}-h")), HideNugget, None),
        KeyBinding::new(key(format!("alt-{m}-h")), HideOthers, None),
        KeyBinding::new(key(format!("{m}-m")), Minimize, None),
        KeyBinding::new(key(format!("{m}-w")), CloseBook, Some("ProjectView")),
        KeyBinding::new(key(format!("alt-{m}-i")), BookDetails, Some("ProjectView")),
        KeyBinding::new(key(format!("{m}-g")), GoToPage, Some("ProjectView")),
        KeyBinding::new(key(format!("{m}-f")), FindInChapter, Some("ProjectView")),
        KeyBinding::new(
            key(format!("{m}-shift-f")),
            ToggleFocus,
            Some("ProjectView"),
        ),
        KeyBinding::new(key(format!("alt-{m}-r")), ReadAloud, Some("ProjectView")),
        KeyBinding::new(key(format!("{m}-shift-n")), AddChapter, Some("ProjectView")),
        KeyBinding::new(key(format!("alt-{m}-1")), ViewTab1, Some("ProjectView")),
        KeyBinding::new(key(format!("alt-{m}-2")), ViewTab2, Some("ProjectView")),
        KeyBinding::new(key(format!("alt-{m}-3")), ViewTab3, Some("ProjectView")),
        KeyBinding::new(key(format!("alt-{m}-4")), ViewTab4, Some("ProjectView")),
        KeyBinding::new(key(format!("alt-{m}-5")), ViewTab5, Some("ProjectView")),
        KeyBinding::new(key(format!("alt-{m}-6")), ViewTab6, Some("ProjectView")),
    ]);
}

/// Handlers for the menu actions, chained onto the app's root element.
pub fn listeners(root: gpui::Div, cx: &mut gpui::Context<NuggetApp>) -> gpui::Div {
    use gpui::{Focusable, InteractiveElement};
    root.on_action(cx.listener(|_, _: &Minimize, window, _| window.minimize_window()))
        .on_action(cx.listener(|_, _: &Zoom, window, _| window.zoom_window()))
        .on_action(cx.listener(|app, _: &CloseBook, window, cx| {
            if app.route != Route::Welcome && app.project.is_some() {
                app.close_project(window, cx);
            }
        }))
        .on_action(cx.listener(|app, _: &BookDetails, window, cx| {
            if app.project.is_some() {
                app.begin_book_details(window, cx);
            }
        }))
        .on_action(cx.listener(|app, _: &FindInChapter, window, cx| {
            if app.route != Route::Project {
                return;
            }
            // The idea dialog has its own editor and toolbar.
            if matches!(app.note_dialog, Some(NoteDialog::Idea { .. })) {
                app.note_idea_toolbar
                    .update(cx, |toolbar, cx| toolbar.open_search(window, cx));
                return;
            }
            app.center_tab = CenterTab::Write;
            app.editor_toolbar
                .update(cx, |toolbar, cx| toolbar.open_search(window, cx));
            cx.notify();
        }))
        .on_action(cx.listener(|app, _: &GoToPage, window, cx| {
            if app.route != Route::Project {
                return;
            }
            app.center_tab = CenterTab::Write;
            app.go_to_page = Some(GoToPageState {
                at: gpui::point(
                    window.bounds().size.width / 2. - gpui::px(120.),
                    gpui::px(96.),
                ),
            });
            let handle = app.page_input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
            cx.notify();
        }))
        .on_action(cx.listener(|app, _: &ToggleFocus, _, cx| {
            if app.route == Route::Project {
                app.focus_mode = !app.focus_mode;
                app.sync_page_margins(cx);
                cx.notify();
            }
        }))
        .on_action(cx.listener(|app, _: &ShowStatistics, _, cx| {
            if app.route == Route::Project {
                app.open_progress(cx);
            }
        }))
        .on_action(cx.listener(|app, _: &OpenCover, window, cx| {
            if app.project.is_some() {
                app.open_cover(window, cx);
            }
        }))
        .on_action(cx.listener(|app, _: &AddChapter, window, cx| {
            if app.route == Route::Project {
                let near = app.current;
                app.add_chapter(near, window, cx);
            }
        }))
        .on_action(cx.listener(|app, _: &AddPart, window, cx| {
            if app.route == Route::Project {
                app.add_part(window, cx);
            }
        }))
        .on_action(cx.listener(|app, _: &Proofread, window, cx| {
            if app.route == Route::Project {
                app.center_tab = CenterTab::Write;
                app.start_proofread(window, cx);
            }
        }))
        .on_action(cx.listener(|app, _: &ReadAloud, _, cx| {
            if app.route == Route::Project {
                app.read_aloud(cx);
            }
        }))
        .on_action(cx.listener(|app, _: &StopReading, _, cx| app.stop_reading(cx)))
        .on_action(cx.listener(|app, _: &OpenNarration, window, cx| {
            if let Some(node) = app.current.filter(|_| app.route == Route::Project) {
                app.open_narration_panel(node, window, cx);
            }
        }))
        .on_action(cx.listener(|app, _: &TogglePageMarkers, _, cx| {
            if app.route == Route::Project {
                app.toggle_page_markers(cx);
            }
        }))
        .on_action(cx.listener(|app, _: &ReadAloudSettings, window, cx| {
            app.open_settings(&OpenKeys, window, cx);
            app.set_settings_section(SettingsSection::ReadAloud, cx);
            app.prepare_read_aloud_settings(window, cx);
        }))
        .on_action(cx.listener(|app, _: &ImportFile, window, cx| {
            app.import_file_dialog(window, cx);
        }))
        .on_action(cx.listener(|app, _: &InsertCodexEntry, window, cx| {
            if app.route != Route::Project
                || app
                    .project
                    .as_ref()
                    .is_none_or(|project| project.template.id != "screenplay")
            {
                return;
            }
            let range = app.editor.read(cx).selected_range();
            let at = gpui::point(
                window.bounds().size.width / 2. - gpui::px(160.),
                gpui::px(120.),
            );
            app.insert_picker = Some(InsertPicker {
                kind: nugget_editor::InsertKind::Codex,
                at,
                range,
            });
            app.insert_picker_search
                .update(cx, |input, cx| input.set_value("", window, cx));
            let handle = app.insert_picker_search.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
            app.selection_menu = None;
            cx.notify();
        }))
        .on_action(cx.listener(|app, _: &AddMatter, _, cx| {
            if app.route == Route::Project && app.project.is_some() {
                app.matter_picker_open = true;
                cx.notify();
            }
        }))
        .on_action(cx.listener(|app, _: &ViewTab1, _, cx| app.show_tab(0, cx)))
        .on_action(cx.listener(|app, _: &ViewTab2, _, cx| app.show_tab(1, cx)))
        .on_action(cx.listener(|app, _: &ViewTab3, _, cx| app.show_tab(2, cx)))
        .on_action(cx.listener(|app, _: &ViewTab4, _, cx| app.show_tab(3, cx)))
        .on_action(cx.listener(|app, _: &ViewTab5, _, cx| app.show_tab(4, cx)))
        .on_action(cx.listener(|app, _: &ViewTab6, _, cx| app.show_tab(5, cx)))
}

impl NuggetApp {
    fn show_tab(&mut self, index: usize, cx: &mut gpui::Context<Self>) {
        if self.route != Route::Project {
            return;
        }
        let template = self
            .project
            .as_ref()
            .map(|project| project.template.id.clone())
            .unwrap_or_default();
        if let Some(tab) = tab_for(&template, index) {
            self.center_tab = tab;
            self.selection_menu = None;
            cx.notify();
        }
    }

    /// Rebuilds the menu bar for the open book (or none).
    pub(crate) fn refresh_menus(&self, cx: &mut gpui::Context<Self>) {
        let template = self.project.as_ref().map(|p| p.template.id.clone());
        cx.set_menus(build(template.as_deref()));
    }
}

/// Window-level actions that don't need the app view.
pub fn register_global(cx: &mut App) {
    cx.on_action(|_: &HideNugget, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_offer_read_aloud_as_their_last_tab() {
        assert_eq!(tab_for("screenplay", 4), Some(CenterTab::ReadAloud));
        assert_eq!(
            tab_for(nugget_core::AUDIO_VIDEO, 3),
            Some(CenterTab::ReadAloud)
        );
        assert!(tab_for("screenplay", 5).is_none());
        assert!(tab_for(nugget_core::AUDIO_VIDEO, 4).is_none());

        for template in ["screenplay", nugget_core::AUDIO_VIDEO] {
            let menus = build(Some(template));
            let view = menus
                .iter()
                .find(|menu| menu.name == "View")
                .expect("View menu");
            assert!(view.items.iter().any(|item| {
                matches!(item, MenuItem::Action { name, .. } if name == "Read aloud")
            }));
        }
    }

    fn action_names(menu: &Menu) -> Vec<String> {
        menu.items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { name, .. } => Some(name.to_string()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn audio_video_uses_plain_element_names_without_shot_or_insert() {
        let elements = script_elements(nugget_core::AUDIO_VIDEO);
        let labels: Vec<&str> = elements.iter().map(|element| element.label).collect();
        assert_eq!(
            labels,
            vec![
                "Speaker",
                "Line",
                "Delivery",
                "Cue",
                "Scene heading",
                "Transition"
            ]
        );
        let shortcuts: Vec<&str> = elements.iter().map(|element| element.shortcut).collect();
        assert_eq!(shortcuts, vec!["⌘3", "⌘5", "⌘4", "⌘2", "⌘1", "⌘6"]);

        let menus = build(Some(nugget_core::AUDIO_VIDEO));
        assert!(!menus.iter().any(|menu| menu.name == "Insert"));
        let element = menus
            .iter()
            .find(|menu| menu.name == "Element")
            .expect("Element menu");
        assert_eq!(
            action_names(element),
            vec![
                "Speaker",
                "Line",
                "Delivery",
                "Cue",
                "Scene heading",
                "Transition",
                "Bold",
                "Italic",
                "Underline"
            ]
        );
    }

    #[test]
    fn books_keep_their_format_and_insert_menus() {
        let menus = build(Some("nonfiction"));
        assert!(menus.iter().any(|menu| menu.name == "Format"));
        assert!(!menus.iter().any(|menu| menu.name == "Element"));
        let insert = menus
            .iter()
            .find(|menu| menu.name == "Insert")
            .expect("Insert menu");
        assert_eq!(
            action_names(insert),
            vec!["Table", "Diagram or image…", "Scene break", "Divider"]
        );
    }

    #[test]
    fn screenplay_insert_menu_keeps_only_codex_entry() {
        let menus = build(Some("screenplay"));
        let insert = menus
            .iter()
            .find(|menu| menu.name == "Insert")
            .expect("Insert menu");
        assert_eq!(action_names(insert), vec!["Codex entry…"]);

        let elements = script_elements("screenplay");
        let labels: Vec<&str> = elements.iter().map(|element| element.label).collect();
        assert_eq!(
            labels,
            vec![
                "Scene heading",
                "Action",
                "Character",
                "Parenthetical",
                "Dialogue",
                "Transition",
                "Shot"
            ]
        );
        let shortcuts: Vec<&str> = elements.iter().map(|element| element.shortcut).collect();
        assert_eq!(shortcuts, vec!["⌘1", "⌘2", "⌘3", "⌘4", "⌘5", "⌘6", "⌘7"]);
    }

    #[test]
    fn view_menu_follows_the_template() {
        assert_eq!(tab_for("poem", 0), Some(CenterTab::Write));
        assert!(view_tab(6).is_none());
        let menus = build(Some("poem"));
        let book = menus.iter().find(|m| m.name == "Book").expect("Book menu");
        let names: Vec<String> = book
            .items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { name, .. } => Some(name.to_string()),
                _ => None,
            })
            .collect();
        assert!(names.contains(&"New poem".to_string()));
        assert!(!names.contains(&"New part".to_string()));
    }
}
