//! Key bindings: the code editor's own keys (context `CodeEditor`) and the
//! Editor panel's (context `EditorPanel`: tabs, saving, find, run), VS
//! Code's defaults.

use gpui::{App, KeyBinding, actions};

/// Key context of the code view itself.
pub const EDITOR_CONTEXT: &str = "CodeEditor";
/// Key context of the whole Editor panel (tree, tabs, find bar, code).
pub const PANEL_CONTEXT: &str = "EditorPanel";
/// Key context of a box floating over the code (a comment, Go to line):
/// its keys go to its text field, not to the code under it.
pub const POPUP_CONTEXT: &str = "CodeEditorPopup";
/// Where the code's own keys apply: the code view, not a box over it.
const CODE: &str = "CodeEditor && !CodeEditorPopup";

actions!(
    code_editor,
    [
        MoveLeft,
        MoveRight,
        MoveUp,
        MoveDown,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        Home,
        End,
        SelectHome,
        SelectEnd,
        PageUp,
        PageDown,
        SelectPageUp,
        SelectPageDown,
        DocStart,
        DocEnd,
        SelectDocStart,
        SelectDocEnd,
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteWordRight,
        Newline,
        NewlineBelow,
        NewlineAbove,
        Indent,
        Outdent,
        ToggleComment,
        MoveLineUp,
        MoveLineDown,
        CopyLineUp,
        CopyLineDown,
        DeleteLine,
        SelectLine,
        SelectNextOccurrence,
        AddCaretAbove,
        AddCaretBelow,
        SelectAll,
        Copy,
        Cut,
        Paste,
        Undo,
        Redo,
        Escape,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        ShowCharacterPalette,
        ToggleWrap,
    ]
);

actions!(
    editor_panel,
    [
        Save,
        SaveAs,
        NewFile,
        CloseTab,
        NextTab,
        PrevTab,
        Find,
        Replace,
        FindNext,
        FindPrev,
        CloseOverlay,
        GoToLine,
        QuickOpen,
        FindInFiles,
        Build,
        Run,
        ToggleTree,
        ToggleProblems,
        TogglePreview,
        RenameFile,
    ]
);

/// Binds the editor's keys. `shortcuts::apply` in the app clears every
/// binding and binds them all again, so it must call this too (it once did
/// not, and Backspace, Delete, the arrows, Tab and Ctrl+Z did nothing in
/// the editor while typed text still arrived through the IME path).
pub fn init(cx: &mut App) {
    cx.bind_keys(bindings());
}

/// Every key of the code view and the Editor panel.
pub fn bindings() -> Vec<KeyBinding> {
    let e = Some(CODE);
    let p = Some(PANEL_CONTEXT);
    vec![
        KeyBinding::new("left", MoveLeft, e),
        KeyBinding::new("right", MoveRight, e),
        KeyBinding::new("up", MoveUp, e),
        KeyBinding::new("down", MoveDown, e),
        KeyBinding::new("shift-left", SelectLeft, e),
        KeyBinding::new("shift-right", SelectRight, e),
        KeyBinding::new("shift-up", SelectUp, e),
        KeyBinding::new("shift-down", SelectDown, e),
        KeyBinding::new("ctrl-left", WordLeft, e),
        KeyBinding::new("ctrl-right", WordRight, e),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, e),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, e),
        KeyBinding::new("home", Home, e),
        KeyBinding::new("end", End, e),
        KeyBinding::new("shift-home", SelectHome, e),
        KeyBinding::new("shift-end", SelectEnd, e),
        KeyBinding::new("pageup", PageUp, e),
        KeyBinding::new("pagedown", PageDown, e),
        KeyBinding::new("shift-pageup", SelectPageUp, e),
        KeyBinding::new("shift-pagedown", SelectPageDown, e),
        KeyBinding::new("ctrl-home", DocStart, e),
        KeyBinding::new("ctrl-end", DocEnd, e),
        KeyBinding::new("ctrl-shift-home", SelectDocStart, e),
        KeyBinding::new("ctrl-shift-end", SelectDocEnd, e),
        KeyBinding::new("backspace", Backspace, e),
        KeyBinding::new("shift-backspace", Backspace, e),
        KeyBinding::new("delete", Delete, e),
        KeyBinding::new("ctrl-backspace", DeleteWordLeft, e),
        KeyBinding::new("ctrl-delete", DeleteWordRight, e),
        KeyBinding::new("enter", Newline, e),
        KeyBinding::new("shift-enter", Newline, e),
        KeyBinding::new("ctrl-enter", NewlineBelow, e),
        KeyBinding::new("ctrl-shift-enter", NewlineAbove, e),
        KeyBinding::new("tab", Indent, e),
        KeyBinding::new("shift-tab", Outdent, e),
        KeyBinding::new("ctrl-]", Indent, e),
        KeyBinding::new("ctrl-[", Outdent, e),
        KeyBinding::new("ctrl-/", ToggleComment, e),
        KeyBinding::new("alt-up", MoveLineUp, e),
        KeyBinding::new("alt-down", MoveLineDown, e),
        KeyBinding::new("shift-alt-up", CopyLineUp, e),
        KeyBinding::new("shift-alt-down", CopyLineDown, e),
        KeyBinding::new("ctrl-shift-k", DeleteLine, e),
        KeyBinding::new("ctrl-l", SelectLine, e),
        KeyBinding::new("ctrl-d", SelectNextOccurrence, e),
        KeyBinding::new("ctrl-alt-up", AddCaretAbove, e),
        KeyBinding::new("ctrl-alt-down", AddCaretBelow, e),
        KeyBinding::new("ctrl-a", SelectAll, e),
        KeyBinding::new("ctrl-c", Copy, e),
        KeyBinding::new("ctrl-insert", Copy, e),
        KeyBinding::new("ctrl-x", Cut, e),
        KeyBinding::new("shift-delete", Cut, e),
        KeyBinding::new("ctrl-v", Paste, e),
        KeyBinding::new("shift-insert", Paste, e),
        KeyBinding::new("ctrl-z", Undo, e),
        KeyBinding::new("ctrl-y", Redo, e),
        KeyBinding::new("ctrl-shift-z", Redo, e),
        // Esc also closes a box over the code.
        KeyBinding::new("escape", Escape, Some(EDITOR_CONTEXT)),
        KeyBinding::new("ctrl-g", GoToLine, e),
        KeyBinding::new("ctrl-=", ZoomIn, e),
        KeyBinding::new("ctrl-+", ZoomIn, e),
        KeyBinding::new("ctrl--", ZoomOut, e),
        KeyBinding::new("ctrl-0", ZoomReset, e),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, e),
        KeyBinding::new("alt-z", ToggleWrap, e),
        // The panel.
        KeyBinding::new("ctrl-s", Save, p),
        KeyBinding::new("ctrl-shift-s", SaveAs, p),
        KeyBinding::new("ctrl-n", NewFile, p),
        KeyBinding::new("ctrl-w", CloseTab, p),
        KeyBinding::new("ctrl-f4", CloseTab, p),
        KeyBinding::new("ctrl-tab", NextTab, p),
        KeyBinding::new("ctrl-shift-tab", PrevTab, p),
        KeyBinding::new("ctrl-pagedown", NextTab, p),
        KeyBinding::new("ctrl-pageup", PrevTab, p),
        KeyBinding::new("ctrl-f", Find, p),
        KeyBinding::new("ctrl-h", Replace, p),
        // A key bound with no context matches as deep as the focus goes, so
        // Ctrl+H (Hide Bhippi) needs the code's own, deepest context to lose
        // to Replace while the code has focus (with the editor bound last).
        KeyBinding::new("ctrl-h", Replace, Some(EDITOR_CONTEXT)),
        KeyBinding::new("f3", FindNext, p),
        KeyBinding::new("shift-f3", FindPrev, p),
        KeyBinding::new("escape", CloseOverlay, p),
        KeyBinding::new("ctrl-g", GoToLine, p),
        KeyBinding::new("ctrl-p", QuickOpen, p),
        KeyBinding::new("ctrl-e", QuickOpen, p),
        KeyBinding::new("ctrl-shift-f", FindInFiles, p),
        KeyBinding::new("ctrl-shift-b", Build, p),
        KeyBinding::new("f5", Run, p),
        KeyBinding::new("ctrl-shift-e", ToggleTree, p),
        // Over the workspace's sidebar toggle while the editor has focus.
        KeyBinding::new("ctrl-b", ToggleTree, p),
        KeyBinding::new("ctrl-shift-m", ToggleProblems, p),
        KeyBinding::new("ctrl-shift-v", TogglePreview, p),
        KeyBinding::new("f2", RenameFile, p),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Action, KeyContext, Keymap, Keystroke};

    actions!(app_keys, [Elsewhere]);

    /// The app's bindings that compete for the same keys, bound before the
    /// editor's as `shortcuts::apply` does: Tab moves focus everywhere but
    /// the terminal, Esc stops a chat, workspace keys, the composer's input.
    fn app_keymap() -> Keymap {
        let mut bindings = vec![
            KeyBinding::new("tab", Elsewhere, Some("!BhippiTerminal")),
            KeyBinding::new("shift-tab", Elsewhere, Some("!BhippiTerminal")),
            KeyBinding::new("escape", Elsewhere, Some("ChatView")),
            KeyBinding::new("ctrl-b", Elsewhere, Some("Workspace")),
            KeyBinding::new("ctrl-w", Elsewhere, Some("Workspace")),
            KeyBinding::new("ctrl-h", Elsewhere, None),
        ];
        for keys in ["backspace", "delete", "ctrl-backspace", "home", "ctrl-a", "ctrl-x"] {
            bindings.push(KeyBinding::new(keys, Elsewhere, Some("BhippiTextInput")));
        }
        bindings.extend(super::bindings());
        Keymap::new(bindings)
    }

    fn stack(contexts: &[&str]) -> Vec<KeyContext> {
        contexts.iter().map(|c| KeyContext::parse(c).unwrap()).collect()
    }

    /// The action the first matching binding runs for `keys` in `contexts`.
    fn action_for(keymap: &Keymap, keys: &str, contexts: &[KeyContext]) -> Option<Box<dyn Action>> {
        let keystroke = Keystroke::parse(keys).unwrap();
        let (bindings, _) = keymap.bindings_for_input(&[keystroke], contexts);
        bindings.first().map(|b| b.action().boxed_clone())
    }

    fn runs(keymap: &Keymap, keys: &str, contexts: &[KeyContext], action: &dyn Action) -> bool {
        action_for(keymap, keys, contexts).is_some_and(|got| got.partial_eq(action))
    }

    #[test]
    fn editing_keys_reach_the_code_in_both_hosts() {
        let keymap = app_keymap();
        let hosts = [
            // The Files pane's editor, and the chat's file side view.
            stack(&["Workspace", "EditorPanel", "CodeEditor"]),
            stack(&["Workspace", "FileView", "CodeEditor"]),
        ];
        let expected: Vec<(&str, Box<dyn Action>)> = vec![
            ("backspace", Box::new(Backspace)),
            ("shift-backspace", Box::new(Backspace)),
            ("delete", Box::new(Delete)),
            ("ctrl-backspace", Box::new(DeleteWordLeft)),
            ("ctrl-delete", Box::new(DeleteWordRight)),
            ("shift-delete", Box::new(Cut)),
            ("ctrl-x", Box::new(Cut)),
            ("ctrl-c", Box::new(Copy)),
            ("ctrl-v", Box::new(Paste)),
            ("ctrl-a", Box::new(SelectAll)),
            ("ctrl-z", Box::new(Undo)),
            ("ctrl-y", Box::new(Redo)),
            ("tab", Box::new(Indent)),
            ("shift-tab", Box::new(Outdent)),
            ("home", Box::new(Home)),
            ("end", Box::new(End)),
            ("shift-left", Box::new(SelectLeft)),
            ("shift-down", Box::new(SelectDown)),
            ("ctrl-g", Box::new(GoToLine)),
            ("escape", Box::new(Escape)),
        ];
        for contexts in &hosts {
            for (keys, action) in &expected {
                assert!(
                    runs(&keymap, keys, contexts, action.as_ref()),
                    "{keys} in {contexts:?} ran {:?}, expected {}",
                    action_for(&keymap, keys, contexts).map(|a| a.name()),
                    action.name()
                );
            }
        }
        // The panel's keys win over the workspace's while the editor has focus.
        let files = &hosts[0];
        assert!(runs(&keymap, "ctrl-b", files, &ToggleTree));
        assert!(runs(&keymap, "ctrl-w", files, &CloseTab));
        assert!(runs(&keymap, "ctrl-h", files, &Replace));
    }

    #[test]
    fn a_box_over_the_code_keeps_its_keys() {
        let keymap = app_keymap();
        let popup =
            stack(&["Workspace", "EditorPanel", "CodeEditor", POPUP_CONTEXT, "BhippiTextInput"]);
        // Its text field edits; the code's Undo or Indent never run under it.
        for keys in ["backspace", "ctrl-a", "home", "tab"] {
            assert!(runs(&keymap, keys, &popup, &Elsewhere), "{keys}");
        }
        for keys in ["ctrl-z", "ctrl-d", "alt-up"] {
            assert!(action_for(&keymap, keys, &popup).is_none(), "{keys}");
        }
        // Esc closes it.
        assert!(runs(&keymap, "escape", &popup, &Escape));
    }
}
