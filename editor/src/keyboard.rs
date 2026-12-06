//! Keyboard: turns key presses into editor actions, the way the legacy `keyboard.js` does.
//!
//! `Editor::darwin` switches on the macOS-only handling: Cmd+arrows, the Insert key, and Ctrl+Z/Y/A
//! being left to the menu.

use crate::{Editor, MoveKey};
use libtextmode::encodings::unicode_to_cp437;

/// A key press as the browser reports it: `code` is the physical key ("ArrowLeft", "Digit1"),
/// `key` the character it produces ("a", "A", "é").
#[derive(Debug, Clone, Default)]
pub struct KeyEvent {
    pub code: String,
    pub key: String,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

/// What a key press asks the editor to do (the legacy keyboard's events).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    ToggleFg(u8),
    ToggleBg(u8),
    Copy,
    Paste,
    Cut,
    SelectAll,
    Undo,
    Redo,
    ChangeFkeys(usize),
    DeleteColumn,
    DeleteRow,
    InsertColumn,
    InsertRow,
    StartSelection,
    Move(MoveKey),
    NewLine,
    FKey(usize),
    KeyTyped(u8),
    Backspace,
    DeleteKey,
    Escape,
    ToggleInsert,
}

fn digit(code: &str) -> Option<u8> {
    let n = code.strip_prefix("Digit")?.parse::<u8>().ok()?;
    (n <= 7).then_some(n)
}

fn ctrl_key(e: &KeyEvent, darwin: bool) -> (Vec<Action>, bool) {
    if let Some(n) = digit(&e.code) {
        return (vec![Action::ToggleFg(n)], false);
    }
    match e.key.as_str() {
        "c" | "C" => (vec![Action::Copy], false),
        "v" | "V" => (vec![Action::Paste], false),
        "x" | "X" => (vec![Action::Cut], false),
        "z" | "Z" if !darwin => (vec![Action::Undo], true),
        "y" | "Y" if !darwin => (vec![Action::Redo], true),
        "a" | "A" if !darwin => (vec![Action::SelectAll], true),
        _ => (vec![], false),
    }
}

fn alt_key(e: &KeyEvent) -> (Vec<Action>, bool) {
    if let Some(n) = e
        .code
        .strip_prefix('F')
        .and_then(|n| n.parse::<usize>().ok())
    {
        if (1..=10).contains(&n) {
            return (
                vec![Action::ChangeFkeys(n - 1 + if e.shift { 10 } else { 0 })],
                false,
            );
        }
    }
    if let Some(n) = digit(&e.code) {
        return (vec![Action::ToggleBg(n)], false);
    }
    match e.code.as_str() {
        "ArrowLeft" => (vec![Action::DeleteColumn], true),
        "ArrowUp" => (vec![Action::DeleteRow], true),
        "ArrowRight" => (vec![Action::InsertColumn], true),
        "ArrowDown" => (vec![Action::InsertRow], true),
        _ => (vec![], false),
    }
}

fn meta_key(e: &KeyEvent, use_shift: bool) -> (Vec<Action>, bool) {
    let key = match e.code.as_str() {
        "ArrowLeft" => MoveKey::StartOfRow,
        "ArrowUp" => MoveKey::PageUp,
        "ArrowRight" => MoveKey::EndOfRow,
        "ArrowDown" => MoveKey::PageDown,
        _ => return (vec![], false),
    };
    let mut v = Vec::new();
    if e.shift && use_shift {
        v.push(Action::StartSelection);
    }
    v.push(Action::Move(key));
    (v, true)
}

fn plain_key(e: &KeyEvent, use_numpad: bool, use_shift: bool, darwin: bool) -> (Vec<Action>, bool) {
    if use_numpad {
        let a = match e.code.as_str() {
            "Numpad1" | "Numpad3" => Some(Action::FKey(1)),
            "Numpad2" => Some(Action::FKey(5)),
            "Numpad4" => Some(Action::FKey(6)),
            "Numpad5" => Some(Action::FKey(3)),
            "Numpad6" => Some(Action::FKey(7)),
            "Numpad7" | "Numpad9" => Some(Action::FKey(2)),
            "Numpad8" => Some(Action::FKey(4)),
            "Numpad0" | "NumpadAdd" => Some(Action::FKey(0)),
            "NumpadDecimal" => Some(Action::KeyTyped(32)),
            "NumpadEnter" => Some(Action::NewLine),
            _ => None,
        };
        if let Some(a) = a {
            return (vec![a], false);
        }
    }
    let select = e.shift && use_shift;
    let moved = |k: MoveKey| {
        let mut v = Vec::new();
        if select {
            v.push(Action::StartSelection);
        }
        v.push(Action::Move(k));
        (v, true)
    };
    match e.code.as_str() {
        "Home" => moved(MoveKey::StartOfRow),
        "End" => moved(MoveKey::EndOfRow),
        "ArrowLeft" => moved(MoveKey::Left),
        "ArrowUp" => moved(MoveKey::Up),
        "ArrowRight" => moved(MoveKey::Right),
        "ArrowDown" => moved(MoveKey::Down),
        "PageUp" => moved(MoveKey::PageUp),
        "PageDown" => moved(MoveKey::PageDown),
        "Tab" => (
            vec![Action::Move(if e.shift {
                MoveKey::ReverseTab
            } else {
                MoveKey::Tab
            })],
            true,
        ),
        "Enter" => (vec![Action::NewLine], false),
        "Backspace" => (vec![Action::Backspace], false),
        "Delete" => (vec![Action::DeleteKey], false),
        "Escape" => (vec![Action::Escape], false),
        "Insert" => (
            if darwin {
                vec![Action::ToggleInsert]
            } else {
                vec![]
            },
            false,
        ),
        code => {
            if let Some(n) = code.strip_prefix('F').and_then(|n| n.parse::<usize>().ok()) {
                if (1..=12).contains(&n) {
                    return (vec![Action::FKey(n - 1)], false);
                }
            }
            let mut chars = e.key.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                if (c as u32) <= 0xFFFF {
                    let cp = unicode_to_cp437(c as u32);
                    let mut prevent = false;
                    if cp == 32 {
                        prevent = true;
                    }
                    if cp != 0 {
                        return (vec![Action::KeyTyped(cp)], prevent);
                    }
                    return (vec![], prevent);
                }
            }
            (vec![], false)
        }
    }
}

impl Editor {
    /// Handle a key press. Returns true when the browser's default action should be prevented.
    pub fn keydown(&mut self, e: &KeyEvent) -> bool {
        let (actions, prevent) = if e.ctrl && !e.alt && !e.meta {
            ctrl_key(e, self.darwin)
        } else if e.alt && !e.ctrl && !e.meta {
            alt_key(e)
        } else if e.meta && !e.ctrl && !e.alt {
            if self.darwin {
                meta_key(e, self.use_shift)
            } else {
                (vec![], false)
            }
        } else if !e.ctrl && !e.alt && !e.meta {
            plain_key(e, self.use_numpad, self.use_shift, self.darwin)
        } else {
            (vec![], false)
        };
        for a in actions {
            self.perform(a);
        }
        prevent
    }

    /// Switch to another F-key set (ignored when there is no such set).
    pub fn change_fkeys(&mut self, index: usize) {
        if let Some(set) = self.fkey_sets.get(index) {
            self.fkey_index = index;
            self.fkeys = *set;
        }
    }

    fn perform(&mut self, a: Action) {
        match a {
            Action::ToggleInsert => {
                self.insert_mode = !self.insert_mode;
                // The status bar's handler for the event also clears overwrite mode.
                self.overwrite_mode = false;
            }
            Action::ToggleFg(n) => self.toggle_fg(n),
            Action::ToggleBg(n) => self.toggle_bg(n),
            Action::Copy => {
                self.copy();
            }
            Action::Cut => {
                self.cut();
            }
            Action::Paste => {
                if let Some(c) = self.clipboard.clone() {
                    self.paste(&c);
                }
            }
            Action::SelectAll => self.select_all(),
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::ChangeFkeys(n) => self.change_fkeys(n),
            Action::DeleteColumn => self.cursor_delete_column_here(),
            Action::DeleteRow => self.cursor_delete_row_here(),
            Action::InsertColumn => self.cursor_insert_column_here(),
            Action::InsertRow => self.cursor_insert_row_here(),
            Action::StartSelection => self.start_selection(),
            Action::Move(k) => {
                let rows = self.view.rows_in_view;
                self.cursor_key(k, rows);
            }
            Action::NewLine => self.new_line_event(),
            Action::FKey(n) => self.f_key_pressed(n),
            Action::KeyTyped(c) => self.key_typed_event(c),
            Action::Backspace => self.backspace_event(),
            Action::DeleteKey => self.delete_key(),
            Action::Escape => self.escape_key(),
        }
    }

    fn toggle_fg(&mut self, n: u8) {
        let fg = self.colors.fg;
        self.set_fg(if fg == n || (fg >= 8 && fg != n + 8) {
            n + 8
        } else {
            n
        });
    }

    fn toggle_bg(&mut self, n: u8) {
        let bg = self.colors.bg;
        if bg == n || (bg >= 8 && bg != n + 8) {
            self.set_bg(n + 8);
        } else {
            self.set_bg(n);
            // Only choosing the plain colour is announced to other users.
            self.collab_set_bg(n);
        }
    }
}
