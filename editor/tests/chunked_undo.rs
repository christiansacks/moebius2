//! `chunked_undo` (legacy `brush.js`): with it a freehand stroke undoes in one step, without it
//! every mouse-move segment is its own undo step.

use libtextmode::document::Document;
use moebius2_editor::{Editor, Pointer, Tool};

fn p(x: f64, button: u8) -> Pointer {
    Pointer {
        x,
        y: 8.0,
        button,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn drawn(ed: &Editor) -> usize {
    ed.doc
        .data
        .iter()
        .filter(|b| b.code != 32 || b.bg != 0)
        .count()
}

fn stroke(chunked: bool) -> (Editor, usize) {
    let mut ed = Editor::new(Document::new(40, 5));
    ed.chunked_undo = chunked;
    ed.start_tool(Tool::Brush);
    ed.pointer_down(p(4.0, 0));
    ed.pointer_move(p(60.0, 0));
    ed.pointer_move(p(140.0, 0));
    ed.pointer_up(p(140.0, 0));
    let n = drawn(&ed);
    (ed, n)
}

#[test]
fn chunked_stroke_is_one_undo_step() {
    let (mut ed, n) = stroke(true);
    assert!(n > 4);
    ed.undo();
    assert_eq!(drawn(&ed), 0);
}

#[test]
fn unchunked_stroke_undoes_segment_by_segment() {
    let (mut ed, n) = stroke(false);
    ed.undo();
    let left = drawn(&ed);
    assert!(left > 0 && left < n, "left {left} of {n}");
}
