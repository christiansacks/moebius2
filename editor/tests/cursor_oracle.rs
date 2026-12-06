//! Replays cursor, selection, typing and clipboard sessions recorded from the legacy
//! `cursor.js` / `select.js` (`tools/gen_cursor_oracle.js`) and checks everything after each step.

use libtextmode::document::{Block, Document};
use libtextmode::json::{self, Value};
use libtextmode::palette::Rgb;
use moebius2_editor::{Clip, CursorMode, Editor, LineCommand, MoveKey, Pointer, ScrollDir, Tool};

fn num(v: &Value) -> i64 {
    v.as_f64().expect("number") as i64
}

fn cell_str(b: &Block) -> String {
    let rgb = |c: Option<Rgb>| c.map_or("-".to_string(), |c| format!("{}.{}.{}", c.r, c.g, c.b));
    let idx = |c: Option<u32>| c.map_or("-".to_string(), |c| c.to_string());
    format!(
        "{}/{}/{}/{}/{}/{}/{}",
        b.code,
        b.fg,
        b.bg,
        rgb(b.fg_rgb),
        rgb(b.bg_rgb),
        idx(b.fg_idx),
        idx(b.bg_idx)
    )
}

fn parse_cell(s: &str) -> Option<Block> {
    if s == "null" {
        return None;
    }
    let p: Vec<&str> = s.split('/').collect();
    let rgb = |t: &str| {
        if t == "-" {
            None
        } else {
            let n: Vec<u8> = t.split('.').map(|x| x.parse().unwrap()).collect();
            Some(Rgb {
                r: n[0],
                g: n[1],
                b: n[2],
            })
        }
    };
    let idx = |t: &str| {
        if t == "-" {
            None
        } else {
            Some(t.parse().unwrap())
        }
    };
    Some(Block {
        code: p[0].parse().unwrap(),
        fg: p[1].parse().unwrap(),
        bg: p[2].parse().unwrap(),
        fg_rgb: rgb(p[3]),
        bg_rgb: rgb(p[4]),
        fg_idx: idx(p[5]),
        bg_idx: idx(p[6]),
    })
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

fn clip_str(c: &Clip) -> String {
    format!(
        "{}x{} t{} u{} m{} {:?}",
        c.columns,
        c.rows,
        c.transparent,
        c.underneath,
        c.is_move,
        c.data
            .iter()
            .map(|b| b.as_ref().map_or("null".to_string(), cell_str))
            .collect::<Vec<_>>()
    )
}

fn clip_json_str(v: &Value) -> String {
    let b = |k: &str| v.get(k).unwrap().as_bool().unwrap();
    format!(
        "{}x{} t{} u{} m{} {:?}",
        num(v.get("columns").unwrap()),
        num(v.get("rows").unwrap()),
        b("transparent"),
        b("underneath"),
        b("is_move"),
        strings(v.get("data").unwrap())
    )
}

fn colors_str(ed: &Editor) -> String {
    let c = ed.colors;
    let rgb = |c: Option<Rgb>| c.map_or("-".to_string(), |c| format!("{}.{}.{}", c.r, c.g, c.b));
    let idx = |c: Option<u32>| c.map_or("-".to_string(), |c| c.to_string());
    format!(
        "{}/{}/{}/{}/{}/{}",
        c.fg,
        c.bg,
        rgb(c.fg_rgb),
        rgb(c.bg_rgb),
        idx(c.fg_idx),
        idx(c.bg_idx)
    )
}

fn tool_id(t: Option<Tool>) -> Option<i64> {
    t.map(|t| match t {
        Tool::Select => 0,
        Tool::Brush => 1,
        Tool::Shifter => 2,
        Tool::Line => 3,
        Tool::RectangleOutline => 4,
        Tool::RectangleFilled => 5,
        Tool::EllipseOutline => 6,
        Tool::EllipseFilled => 7,
        Tool::Fill => 8,
        Tool::Sample => 9,
        Tool::Font => 11,
    })
}

fn check(ed: &Editor, want: &Value, ctx: &str, prev_grid: &mut Option<Vec<String>>) {
    let cols = ed.doc.columns as i64;
    let grid: Vec<String> = (0..ed.doc.columns * ed.doc.rows)
        .map(|i| cell_str(&ed.at(i as i64 % cols, i as i64 / cols).unwrap()))
        .collect();
    let Some(want_grid) = want
        .get("grid")
        .and_then(|g| g.as_array().map(|_| strings(g)))
        .or_else(|| prev_grid.clone())
    else {
        panic!("no grid {ctx}")
    };
    *prev_grid = Some(want_grid.clone());
    let diffs: Vec<String> = grid
        .iter()
        .zip(&want_grid)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, (a, b))| format!("cell {i}: got {a} want {b}"))
        .collect();
    assert!(diffs.is_empty(), "grid {ctx}: {diffs:?}");
    let wc = want.get("cursor").unwrap();
    let mode = match ed.cursor.mode {
        CursorMode::Editing => 0,
        CursorMode::Selection => 1,
        CursorMode::Operation => 2,
    };
    assert_eq!(mode, num(wc.get("mode").unwrap()), "cursor mode {ctx}");
    assert_eq!(
        (ed.cursor.x, ed.cursor.y),
        (num(wc.get("x").unwrap()), num(wc.get("y").unwrap())),
        "cursor pos {ctx}"
    );
    assert_eq!(
        ed.cursor.hidden,
        wc.get("hidden").unwrap().as_bool().unwrap(),
        "hidden {ctx}"
    );
    let sel = wc.get("sel").unwrap().as_array().unwrap();
    assert_eq!(
        (ed.cursor.selection.sx, ed.cursor.selection.sy),
        (num(&sel[0]), num(&sel[1])),
        "selection start {ctx}"
    );
    // The legacy selection end is undefined until the cursor first moves; skip then.
    if !matches!(sel[2], Value::Null) {
        assert_eq!(
            (ed.cursor.selection.dx, ed.cursor.selection.dy),
            (num(&sel[2]), num(&sel[3])),
            "selection end {ctx}"
        );
    }
    if mode == 2 {
        assert_eq!(
            clip_str(ed.cursor.operation.as_ref().unwrap()),
            clip_json_str(want.get("op").unwrap()),
            "operation {ctx}"
        );
    }
    let copied = want.get("copied").unwrap();
    match (&ed.clipboard, copied) {
        (None, Value::Null) => {}
        (Some(c), v) if !matches!(v, Value::Null) => {
            assert_eq!(clip_str(c), clip_json_str(v), "copied {ctx}")
        }
        (a, b) => panic!("clipboard mismatch {ctx}: {a:?} vs {b:?}"),
    }
    assert_eq!(
        colors_str(ed),
        want.get("colors").unwrap().as_str().unwrap(),
        "colors {ctx}"
    );
    assert_eq!(
        ed.doc.extended_colors.unwrap_or(false),
        want.get("extended").unwrap().as_bool().unwrap(),
        "extended {ctx}"
    );
    let tool = match want.get("tool").unwrap() {
        Value::Null => None,
        v => Some(num(v)),
    };
    assert_eq!(tool_id(ed.tool), tool, "tool {ctx}");
}

fn move_key(name: &str) -> MoveKey {
    match name {
        "left" => MoveKey::Left,
        "right" => MoveKey::Right,
        "up" => MoveKey::Up,
        "down" => MoveKey::Down,
        "page_up" => MoveKey::PageUp,
        "page_down" => MoveKey::PageDown,
        "tab" => MoveKey::Tab,
        "reverse_tab" => MoveKey::ReverseTab,
        "start_of_row" => MoveKey::StartOfRow,
        "end_of_row" => MoveKey::EndOfRow,
        other => panic!("move {other}"),
    }
}

#[test]
fn cursor_sessions_match_legacy_editor() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/oracle/cursor_sessions.json"
    ))
    .unwrap();
    let sessions = json::parse(&text).unwrap();
    let mut total = 0;
    for s in sessions.as_array().unwrap() {
        let seed = num(s.get("seed").unwrap());
        let (columns, rows) = (
            num(s.get("columns").unwrap()) as usize,
            num(s.get("rows").unwrap()) as usize,
        );
        let mut doc = Document::new(columns, rows);
        doc.data = strings(s.get("initial").unwrap())
            .iter()
            .map(|c| parse_cell(c).unwrap())
            .collect();
        doc.extended_colors = Some(s.get("extended0").unwrap().as_bool().unwrap());
        let mut ed = Editor::new(doc);
        for (i, k) in s
            .get("fkeys")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            ed.fkeys[i] = num(k) as u8;
        }
        let start = s.get("start").unwrap();
        if !matches!(start.get("tool").unwrap(), Value::Null) {
            ed.start_tool(Tool::Select);
        }
        let mut prev_grid: Option<Vec<String>> = None;
        check(&ed, start, &format!("seed {seed} start"), &mut prev_grid);
        let mut paste: Option<Clip> = None;
        let ops = s.get("ops").unwrap().as_array().unwrap();
        let steps = s.get("steps").unwrap().as_array().unwrap();
        assert_eq!(ops.len(), steps.len(), "seed {seed}");
        for (i, (op, want)) in ops.iter().zip(steps).enumerate() {
            let op = op.as_array().unwrap();
            let name = op[0].as_str().unwrap();
            let a = &op[1..];
            let n = |i: usize| num(&a[i]);
            match name {
                "start_undo" => ed.start_undo(),
                "move" => ed.cursor_key(move_key(a[0].as_str().unwrap()), 6),
                "new_line" => ed.new_line(),
                "key" => ed.key_typed(n(0) as u8),
                "fkey" => ed.f_key_pressed(n(0) as usize),
                "backspace" => ed.backspace(),
                "delete_key" => ed.delete_key(),
                "insert_mode" => ed.insert_mode = a[0].as_bool().unwrap(),
                "overwrite_mode" => ed.overwrite_mode = a[0].as_bool().unwrap(),
                "shift_move" => {
                    ed.start_selection();
                    ed.cursor_key(move_key(a[0].as_str().unwrap()), 6);
                }
                "tool_select" => ed.start_tool(Tool::Select),
                "tool_other" => ed.start_tool(match n(0) {
                    1 => Tool::Brush,
                    2 => Tool::Shifter,
                    _ => Tool::Fill,
                }),
                "select_all" => ed.select_all(),
                "mdown" | "mmove" | "mup" => {
                    let ev = Pointer {
                        x: (n(0) * 8 + 4) as f64,
                        y: (n(1) * 16 + 8) as f64,
                        button: 0,
                        shift: false,
                        ctrl: false,
                        alt: false,
                    };
                    match name {
                        "mdown" => {
                            ed.pointer_down(ev);
                        }
                        "mmove" => ed.pointer_move(ev),
                        _ => ed.pointer_up(ev),
                    }
                }
                "escape" => ed.escape_key(),
                "cursor" => match a[0].as_str().unwrap() {
                    "erase" => ed.erase_selection(),
                    "fill" => ed.fill_selection(),
                    "copy_block" => ed.start_operation_mode(false),
                    "move_block" => ed.start_operation_mode(true),
                    "rotate" => ed.op_rotate(),
                    "flip_x" => ed.op_flip_x(),
                    "flip_y" => ed.op_flip_y(),
                    "center" => ed.op_center(),
                    "deselect" => ed.deselect(),
                    "stamp" => ed.stamp(),
                    "place" => ed.place_operation(),
                    "transparent" => ed.op_transparent(a[1].as_bool().unwrap()),
                    "over" => ed.op_over(a[1].as_bool().unwrap()),
                    "underneath" => ed.op_underneath(a[1].as_bool().unwrap()),
                    other => panic!("cursor {other}"),
                },
                "clipboard" => match a[0].as_str().unwrap() {
                    "copy" => {
                        ed.copy();
                    }
                    "cut" => {
                        ed.cut();
                    }
                    "paste" => {
                        let c = paste.clone().unwrap();
                        ed.paste(&c);
                    }
                    _ => ed.paste_as_selection(paste.clone().unwrap()),
                },
                "set_paste" => paste = Some(ed.get_clip(n(0), n(1), n(2), n(3))),
                "paste_from_copy" => paste = ed.clipboard.clone(),
                "line_cmd" => ed.cursor_line_command(match a[0].as_str().unwrap() {
                    "left_justify_line" => LineCommand::LeftJustify,
                    "right_justify_line" => LineCommand::RightJustify,
                    "center_line" => LineCommand::Center,
                    "erase_line" => LineCommand::EraseLine,
                    "erase_to_start_of_line" => LineCommand::EraseToStartOfLine,
                    "erase_to_end_of_line" => LineCommand::EraseToEndOfLine,
                    "erase_column" => LineCommand::EraseColumn,
                    "erase_to_start_of_column" => LineCommand::EraseToStartOfColumn,
                    _ => LineCommand::EraseToEndOfColumn,
                }),
                "rowcol" => match a[0].as_str().unwrap() {
                    "insert_row" => ed.cursor_insert_row_here(),
                    "delete_row" => ed.cursor_delete_row_here(),
                    "insert_column" => ed.cursor_insert_column_here(),
                    "delete_column" => ed.cursor_delete_column_here(),
                    "scroll_canvas_up" => ed.cursor_scroll_canvas(ScrollDir::Up),
                    "scroll_canvas_down" => ed.cursor_scroll_canvas(ScrollDir::Down),
                    "scroll_canvas_left" => ed.cursor_scroll_canvas(ScrollDir::Left),
                    _ => ed.cursor_scroll_canvas(ScrollDir::Right),
                },
                "palette" => {
                    ed.set_fg(n(0) as u8);
                    ed.set_bg(n(1) as u8);
                    if !matches!(a[2], Value::Null) {
                        ed.set_extended_fg(n(2) as u32);
                    }
                    if !matches!(a[3], Value::Null) {
                        let g = |k: &str| num(a[3].get(k).unwrap()) as u8;
                        ed.set_truecolor_bg(g("r"), g("g"), g("b"));
                    }
                }
                "attr" => ed.attribute_under_cursor(),
                "undo_redo" => {
                    if a[0].as_str().unwrap() == "undo" {
                        ed.undo()
                    } else {
                        ed.redo()
                    }
                }
                other => panic!("unknown op {other}"),
            }
            check(
                &ed,
                want,
                &format!(
                    "seed {seed} op {i} {}",
                    json::write(&Value::Arr(op.to_vec()))
                ),
                &mut prev_grid,
            );
            total += 1;
        }
    }
    assert!(total > 2000, "{total}");
}
