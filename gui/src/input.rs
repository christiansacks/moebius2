//! egui input → editor calls: pointer strokes and key presses.

use eframe::egui::{self, Event, Key, PointerButton};
use moebius2_editor::{Editor, KeyEvent, Pointer, PointerOutcome};

/// Remembers the stroke in progress between frames.
#[derive(Default)]
pub struct PointerState {
    stroking: bool,
    last: Option<egui::Pos2>,
}

fn pointer(pos: egui::Pos2, button: u8, m: &egui::Modifiers) -> Pointer {
    Pointer {
        x: f64::from(pos.x),
        y: f64::from(pos.y),
        button,
        shift: m.shift,
        ctrl: m.ctrl,
        alt: m.alt,
    }
}

impl PointerState {
    /// Deliver this frame's pointer movement, presses and releases. `over` says the pointer is
    /// above the canvas; a stroke that has started carries on outside it.
    pub fn pointer(
        &mut self,
        ctx: &egui::Context,
        ed: &mut Editor,
        over: bool,
    ) -> Option<PointerOutcome> {
        let (pos, m, presses, releases) = ctx.input(|i| {
            let buttons = [
                (PointerButton::Primary, 0u8),
                (PointerButton::Middle, 1),
                (PointerButton::Secondary, 2),
            ];
            (
                i.pointer.latest_pos(),
                i.modifiers,
                buttons
                    .iter()
                    .filter(|(b, _)| i.pointer.button_pressed(*b))
                    .map(|(_, n)| *n)
                    .collect::<Vec<_>>(),
                buttons
                    .iter()
                    .filter(|(b, _)| i.pointer.button_released(*b))
                    .map(|(_, n)| *n)
                    .collect::<Vec<_>>(),
            )
        });
        let pos = pos?;
        let mut outcome = None;
        if over || self.stroking {
            if self.last != Some(pos) {
                ed.pointer_move(pointer(pos, 0, &m));
            }
            if over {
                for b in presses {
                    if !self.stroking {
                        outcome = Some(ed.pointer_down(pointer(pos, b, &m)));
                        self.stroking = true;
                    }
                }
            }
            if self.stroking && !releases.is_empty() {
                ed.pointer_up(pointer(pos, releases[0], &m));
                self.stroking = false;
            }
        }
        self.last = Some(pos);
        outcome
    }
}

/// The web-style `code` of a key, as the editor's keyboard handling expects.
fn code(key: Key) -> String {
    match key {
        Key::ArrowLeft => "ArrowLeft".into(),
        Key::ArrowRight => "ArrowRight".into(),
        Key::ArrowUp => "ArrowUp".into(),
        Key::ArrowDown => "ArrowDown".into(),
        Key::Home => "Home".into(),
        Key::End => "End".into(),
        Key::PageUp => "PageUp".into(),
        Key::PageDown => "PageDown".into(),
        Key::Enter => "Enter".into(),
        Key::Tab => "Tab".into(),
        Key::Backspace => "Backspace".into(),
        Key::Delete => "Delete".into(),
        Key::Escape => "Escape".into(),
        Key::Insert => "Insert".into(),
        Key::Space => "Space".into(),
        Key::Num0 => "Digit0".into(),
        Key::Num1 => "Digit1".into(),
        Key::Num2 => "Digit2".into(),
        Key::Num3 => "Digit3".into(),
        Key::Num4 => "Digit4".into(),
        Key::Num5 => "Digit5".into(),
        Key::Num6 => "Digit6".into(),
        Key::Num7 => "Digit7".into(),
        Key::Num8 => "Digit8".into(),
        Key::Num9 => "Digit9".into(),
        Key::F1 => "F1".into(),
        Key::F2 => "F2".into(),
        Key::F3 => "F3".into(),
        Key::F4 => "F4".into(),
        Key::F5 => "F5".into(),
        Key::F6 => "F6".into(),
        Key::F7 => "F7".into(),
        Key::F8 => "F8".into(),
        Key::F9 => "F9".into(),
        Key::F10 => "F10".into(),
        Key::F11 => "F11".into(),
        Key::F12 => "F12".into(),
        other => format!("Key{}", other.name()),
    }
}

/// Keys that produce no text: always sent as key presses.
fn is_special(key: Key) -> bool {
    !matches!(code(key).as_str(), c if c.starts_with("Key") || c.starts_with("Digit") || c == "Space")
}

fn shared_clip_path() -> Option<std::path::PathBuf> {
    crate::prefs::data_file("clipboard.json")
}

/// Put a copied or cut block on the system clipboard as text.
pub fn copy_to_system(ctx: &egui::Context, ed: &mut Editor, clip: Option<moebius2_editor::Clip>) {
    if let Some(clip) = clip {
        let text = ed.remember_clipboard_text(&clip);
        ctx.copy_text(text);
        // the system clipboard only carries text; this lets another Moebius window get the colours
        if let (Some(path), Some(json)) = (shared_clip_path(), ed.clipboard_share()) {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path, json);
        }
    }
}

/// Forward this frame's key presses and typed text to the editor.
pub fn keyboard(ctx: &egui::Context, ed: &mut Editor) {
    let events = ctx.input(|i| i.events.clone());
    for ev in events {
        match ev {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                let combo = modifiers.ctrl || modifiers.alt || modifiers.mac_cmd;
                if !(is_special(key) || combo) {
                    continue; // typed text arrives as Event::Text
                }
                let letter = key.name();
                let text = if letter.len() == 1 {
                    if modifiers.shift {
                        letter.to_string()
                    } else {
                        letter.to_lowercase()
                    }
                } else {
                    String::new()
                };
                if modifiers.ctrl && matches!(text.as_str(), "c" | "C" | "x" | "X" | "v" | "V") {
                    continue; // arrives as Copy / Cut / Paste
                }
                ed.keydown(&KeyEvent {
                    code: code(key),
                    key: text,
                    shift: modifiers.shift,
                    ctrl: modifiers.ctrl,
                    alt: modifiers.alt,
                    meta: modifiers.mac_cmd,
                });
            }
            Event::Text(s) => {
                for c in s.chars() {
                    ed.keydown(&KeyEvent {
                        code: String::new(),
                        key: c.to_string(),
                        ..Default::default()
                    });
                }
            }
            Event::Copy => {
                let clip = ed.copy();
                copy_to_system(ctx, ed, clip);
            }
            Event::Cut => {
                let clip = ed.cut();
                copy_to_system(ctx, ed, clip);
            }
            Event::Paste(text) => {
                let shared = shared_clip_path().and_then(|p| std::fs::read_to_string(p).ok());
                ed.paste_text(&text, shared.as_deref());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Modifiers, RawInput};
    use libtextmode::document::Document;
    use moebius2_editor::Tool;

    fn editor() -> Editor {
        let mut ed = Editor::new(Document::new(20, 10));
        ed.start_tool(Tool::Select);
        ed
    }

    fn frame(ctx: &egui::Context, events: Vec<Event>, f: impl FnOnce(&egui::Context)) {
        let raw = RawInput {
            events,
            ..Default::default()
        };
        let mut f = Some(f);
        let mut out = ctx.run_ui(raw, |ui| {
            if let Some(f) = f.take() {
                f(ui.ctx());
            }
        });
        out.textures_delta.clear();
    }

    fn press(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn typed_text_and_arrows_reach_the_editor() {
        let ctx = egui::Context::default();
        let mut ed = editor();
        frame(
            &ctx,
            vec![Event::Text("A".into()), press(Key::ArrowDown)],
            |c| keyboard(c, &mut ed),
        );
        assert_eq!(ed.doc.data[0].code, 65);
        assert_eq!((ed.cursor.x, ed.cursor.y), (1, 1));
    }

    #[test]
    fn letters_are_not_sent_twice() {
        let ctx = egui::Context::default();
        let mut ed = editor();
        frame(&ctx, vec![press(Key::B), Event::Text("b".into())], |c| {
            keyboard(c, &mut ed)
        });
        assert_eq!(ed.doc.data[0].code, b'b');
        assert_eq!(ed.cursor.x, 1);
    }

    #[test]
    fn a_pointer_drag_draws_with_the_brush() {
        let ctx = egui::Context::default();
        let mut ed = editor();
        ed.start_tool(Tool::Brush);
        ed.mode = moebius2_editor::Mode::CustomBlock;
        let mut st = PointerState::default();
        let at = |x: f32, y: f32| egui::pos2(x, y);
        let btn = |pressed| Event::PointerButton {
            pos: at(12.0, 20.0),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(&ctx, vec![Event::PointerMoved(at(12.0, 20.0))], |c| {
            st.pointer(c, &mut ed, true);
        });
        frame(&ctx, vec![btn(true)], |c| {
            st.pointer(c, &mut ed, true);
        });
        frame(&ctx, vec![Event::PointerMoved(at(60.0, 20.0))], |c| {
            st.pointer(c, &mut ed, true);
        });
        frame(&ctx, vec![btn(false)], |c| {
            st.pointer(c, &mut ed, true);
        });
        let painted = ed.doc.data.iter().filter(|b| b.code == 176).count();
        assert!(painted >= 5, "painted {painted}");
    }
}
