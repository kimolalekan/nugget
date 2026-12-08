//! Editor actions and their default key bindings.

use gpui::{App, KeyBinding};

gpui_kit::actions!(
    nugget_editor,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteWordRight,
        DeleteToLineStart,
        Newline,
        SoftBreak,
        Tab,
        Indent,
        Outdent,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        LineStart,
        LineEnd,
        SelectLineStart,
        SelectLineEnd,
        DocStart,
        DocEnd,
        SelectDocStart,
        SelectDocEnd,
        SelectAll,
        Copy,
        Cut,
        Paste,
        Undo,
        Redo,
        ToggleBold,
        ToggleItalic,
        ToggleUnderline,
        ToggleStrike,
        ToggleCode,
        SetLink,
        Paragraph,
        Heading1,
        Heading2,
        Heading3,
        ElementSceneHeading,
        ElementAction,
        ElementCharacter,
        ElementParenthetical,
        ElementDialogue,
        ElementTransition,
        ElementShot,
        Quote,
        BulletList,
        OrderedList,
        TaskList,
        ToggleTaskDone,
        PoemLines,
        InsertSceneBreak,
        InsertHorizontalRule,
        InsertTable,
        InsertDiagram,
        ShowContextMenu,
        ShowCharacterPalette,
    ]
);

const CONTEXT: &str = "ChapterEditor";

/// Key strings built at startup live for the whole program.
fn keys(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// Binds the default keys. Call once at startup.
pub fn bind_keys(cx: &mut App) {
    #[cfg(target_os = "macos")]
    let (cmd, word) = ("cmd", "alt");
    #[cfg(not(target_os = "macos"))]
    let (cmd, word, line) = ("ctrl", "ctrl", "home");

    let mut bindings = vec![
        KeyBinding::new("backspace", Backspace, Some(CONTEXT)),
        KeyBinding::new("shift-backspace", Backspace, Some(CONTEXT)),
        KeyBinding::new("delete", Delete, Some(CONTEXT)),
        KeyBinding::new("enter", Newline, Some(CONTEXT)),
        KeyBinding::new("shift-enter", SoftBreak, Some(CONTEXT)),
        KeyBinding::new("tab", Tab, Some(CONTEXT)),
        KeyBinding::new("shift-tab", Outdent, Some(CONTEXT)),
        KeyBinding::new("left", Left, Some(CONTEXT)),
        KeyBinding::new("right", Right, Some(CONTEXT)),
        KeyBinding::new("up", Up, Some(CONTEXT)),
        KeyBinding::new("down", Down, Some(CONTEXT)),
        KeyBinding::new("shift-left", SelectLeft, Some(CONTEXT)),
        KeyBinding::new("shift-right", SelectRight, Some(CONTEXT)),
        KeyBinding::new("shift-up", SelectUp, Some(CONTEXT)),
        KeyBinding::new("shift-down", SelectDown, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{word}-left")), WordLeft, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{word}-right")), WordRight, Some(CONTEXT)),
        KeyBinding::new(
            keys(format!("{word}-shift-left")),
            SelectWordLeft,
            Some(CONTEXT),
        ),
        KeyBinding::new(
            keys(format!("{word}-shift-right")),
            SelectWordRight,
            Some(CONTEXT),
        ),
        KeyBinding::new(
            keys(format!("{word}-backspace")),
            DeleteWordLeft,
            Some(CONTEXT),
        ),
        KeyBinding::new(
            keys(format!("{word}-delete")),
            DeleteWordRight,
            Some(CONTEXT),
        ),
        KeyBinding::new(keys(format!("{cmd}-a")), SelectAll, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-c")), Copy, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-x")), Cut, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-v")), Paste, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-z")), Undo, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-shift-z")), Redo, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-b")), ToggleBold, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-i")), ToggleItalic, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-u")), ToggleUnderline, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-shift-x")), ToggleStrike, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-e")), ToggleCode, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-k")), SetLink, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-j")), ShowContextMenu, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-0")), Paragraph, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-1")), Heading1, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-2")), Heading2, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-3")), Heading3, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-shift-9")), Quote, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-shift-8")), BulletList, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-shift-7")), OrderedList, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-shift-t")), TaskList, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-enter")), ToggleTaskDone, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-shift-p")), PoemLines, Some(CONTEXT)),
        KeyBinding::new(
            keys(format!("{cmd}-shift-enter")),
            InsertSceneBreak,
            Some(CONTEXT),
        ),
        KeyBinding::new(keys(format!("{cmd}-]")), Indent, Some(CONTEXT)),
        KeyBinding::new(keys(format!("{cmd}-[")), Outdent, Some(CONTEXT)),
    ];
    #[cfg(target_os = "macos")]
    bindings.extend([
        KeyBinding::new("cmd-left", LineStart, Some(CONTEXT)),
        KeyBinding::new("cmd-right", LineEnd, Some(CONTEXT)),
        KeyBinding::new("cmd-shift-left", SelectLineStart, Some(CONTEXT)),
        KeyBinding::new("cmd-shift-right", SelectLineEnd, Some(CONTEXT)),
        KeyBinding::new("cmd-up", DocStart, Some(CONTEXT)),
        KeyBinding::new("cmd-down", DocEnd, Some(CONTEXT)),
        KeyBinding::new("cmd-shift-up", SelectDocStart, Some(CONTEXT)),
        KeyBinding::new("cmd-shift-down", SelectDocEnd, Some(CONTEXT)),
        KeyBinding::new("cmd-backspace", DeleteToLineStart, Some(CONTEXT)),
        KeyBinding::new("ctrl-a", LineStart, Some(CONTEXT)),
        KeyBinding::new("ctrl-e", LineEnd, Some(CONTEXT)),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, Some(CONTEXT)),
    ]);
    #[cfg(not(target_os = "macos"))]
    bindings.extend([
        KeyBinding::new(line, LineStart, Some(CONTEXT)),
        KeyBinding::new("end", LineEnd, Some(CONTEXT)),
        KeyBinding::new("shift-home", SelectLineStart, Some(CONTEXT)),
        KeyBinding::new("shift-end", SelectLineEnd, Some(CONTEXT)),
        KeyBinding::new("ctrl-home", DocStart, Some(CONTEXT)),
        KeyBinding::new("ctrl-end", DocEnd, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-home", SelectDocStart, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-end", SelectDocEnd, Some(CONTEXT)),
    ]);
    cx.bind_keys(bindings);
    // Screenplays: ⌘1–⌘7 pick the element. Bound after the heading keys so
    // they win inside a script editor (its key context adds `screenplay`).
    let script = Some("ChapterEditor && screenplay");
    cx.bind_keys([
        KeyBinding::new(keys(format!("{cmd}-1")), ElementSceneHeading, script),
        KeyBinding::new(keys(format!("{cmd}-2")), ElementAction, script),
        KeyBinding::new(keys(format!("{cmd}-3")), ElementCharacter, script),
        KeyBinding::new(keys(format!("{cmd}-4")), ElementParenthetical, script),
        KeyBinding::new(keys(format!("{cmd}-5")), ElementDialogue, script),
        KeyBinding::new(keys(format!("{cmd}-6")), ElementTransition, script),
        KeyBinding::new(keys(format!("{cmd}-7")), ElementShot, script),
    ]);
}
