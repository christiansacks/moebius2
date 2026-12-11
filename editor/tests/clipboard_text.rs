//! Copying to and pasting from the system clipboard's plain text.

use libtextmode::document::Document;
use moebius2_editor::{Clip, Colors, Editor, Tool};

#[test]
fn text_round_trip_and_foreign_paste() {
    let colors = Colors {
        fg: 4,
        bg: 1,
        ..Colors::default()
    };
    let clip = Clip::from_text("ab\r\nc\n", &colors).unwrap();
    assert_eq!((clip.columns, clip.rows), (2, 2));
    assert_eq!(clip.to_text(), "ab\nc ");
    assert!(Clip::from_text("", &colors).is_none());
    assert!(Clip::from_text("\r\n", &colors).is_none());

    // text from elsewhere is placed in the current colours at the cursor
    let mut ed = Editor::new(Document::new(10, 5));
    ed.start_tool(Tool::Select);
    ed.colors = colors;
    ed.paste_text("hi\nyo", None);
    let b = ed.doc.data[0];
    assert_eq!((b.code, b.fg, b.bg), (b'h', 4, 1));
    assert_eq!(ed.doc.data[10].code, b'y');
}

#[test]
fn own_copy_keeps_its_colours() {
    let mut ed = Editor::new(Document::new(10, 5));
    ed.start_tool(Tool::Select);
    ed.colors = Colors {
        fg: 2,
        bg: 5,
        ..Colors::default()
    };
    let clip = Clip::from_text("xy", &ed.colors).unwrap();
    ed.clipboard = Some(clip.clone());
    let text = ed.remember_clipboard_text(&clip);
    // the colours changed since; pasting our own text must not use them
    ed.colors = Colors::default();
    ed.paste_text(&text, None);
    let b = ed.doc.data[0];
    assert_eq!((b.code, b.fg, b.bg), (b'x', 2, 5));
}

#[test]
fn another_window_restores_colours_from_the_shared_copy() {
    let mut a = Editor::new(Document::new(10, 5));
    a.start_tool(Tool::Select);
    a.colors = Colors {
        fg: 14,
        bg: 3,
        ..Colors::default()
    };
    let clip = Clip::from_text("xy", &a.colors).unwrap();
    a.clipboard = Some(clip.clone());
    let text = a.remember_clipboard_text(&clip);
    let shared = a.clipboard_share().unwrap();

    let mut b = Editor::new(Document::new(10, 5));
    b.start_tool(Tool::Select);
    b.paste_text(&text, Some(&shared));
    let c = b.doc.data[1];
    assert_eq!((c.code, c.fg, c.bg), (b'y', 14, 3));

    // text copied elsewhere afterwards must not pick up the stale shared colours
    let mut c2 = Editor::new(Document::new(10, 5));
    c2.start_tool(Tool::Select);
    c2.paste_text("other", Some(&shared));
    assert_eq!((c2.doc.data[0].code, c2.doc.data[0].fg), (b'o', 7));
}

#[test]
fn paste_as_selection_uses_the_pasted_text() {
    let mut ed = Editor::new(Document::new(10, 5));
    ed.start_tool(Tool::Select);
    ed.paste_as_selection_next = true;
    ed.paste_text("abc", None);
    assert!(!ed.paste_as_selection_next);
    // a floating selection is not part of the document until it is placed
    assert_eq!(ed.doc.data[0].code, 32);
    assert_eq!(ed.cursor.mode, moebius2_editor::CursorMode::Operation);
}
