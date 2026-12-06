//! Pointer-driven sessions recorded from the legacy `mouse.js` and the Brush, Shifter, Sample,
//! shape and Fill tools (`tools/gen_stroke_oracle.js`).

use libtextmode::document::{Block, Document};
use libtextmode::json::{self, Value};
use libtextmode::palette::Rgb;
use moebius2_editor::{Button, Editor, Mode, Pointer, Tool};

fn num(v: &Value) -> i64 {
    v.as_f64().expect("number") as i64
}

fn flt(v: &Value) -> f64 {
    v.as_f64().expect("number")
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

fn parse_cell(s: &str) -> Block {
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
    Block {
        code: p[0].parse().unwrap(),
        fg: p[1].parse().unwrap(),
        bg: p[2].parse().unwrap(),
        fg_rgb: rgb(p[3]),
        bg_rgb: rgb(p[4]),
        fg_idx: idx(p[5]),
        bg_idx: idx(p[6]),
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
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

fn tool_of(id: i64) -> Tool {
    match id {
        0 => Tool::Select,
        1 => Tool::Brush,
        2 => Tool::Shifter,
        3 => Tool::Line,
        4 => Tool::RectangleOutline,
        5 => Tool::RectangleFilled,
        6 => Tool::EllipseOutline,
        7 => Tool::EllipseFilled,
        8 => Tool::Fill,
        9 => Tool::Sample,
        _ => Tool::Font,
    }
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

fn mode_of(id: i64) -> Mode {
    [
        Mode::HalfBlock,
        Mode::CustomBlock,
        Mode::ShadingBlock,
        Mode::ReplaceColor,
        Mode::Blink,
        Mode::Colorize,
    ][id as usize]
}

fn mode_id(m: Mode) -> i64 {
    match m {
        Mode::HalfBlock => 0,
        Mode::CustomBlock => 1,
        Mode::ShadingBlock => 2,
        Mode::ReplaceColor => 3,
        Mode::Blink => 4,
        Mode::Colorize => 5,
    }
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
    assert_eq!(
        colors_str(ed),
        want.get("colors").unwrap().as_str().unwrap(),
        "colors {ctx}"
    );
    let tool = match want.get("tool").unwrap() {
        Value::Null => None,
        v => Some(num(v)),
    };
    assert_eq!(tool_id(ed.tool), tool, "tool {ctx}");
    assert_eq!(
        mode_id(ed.mode),
        num(want.get("mode").unwrap()),
        "mode {ctx}"
    );
    assert_eq!(
        ed.custom_block_index as i64,
        num(want.get("custom").unwrap()),
        "custom {ctx}"
    );
    let got = ed.shape_preview().map(|p| {
        let mut rects: Vec<String> = p
            .rects
            .iter()
            .map(|q| format!("{},{},{},{}", q.x, q.y, q.w, q.h))
            .collect();
        rects.sort();
        (p.color as i64, rects)
    });
    let wanted = want.get("overlay").filter(|o| **o != Value::Null).map(|o| {
        (
            num(o.get("color").unwrap()),
            strings(o.get("rects").unwrap()),
        )
    });
    assert_eq!(got, wanted, "preview {ctx}");
    let m = want.get("mouse").unwrap().as_array().unwrap();
    let button = match ed.mouse.button {
        Button::None => 0,
        Button::Left => 1,
        Button::Right => 2,
    };
    assert_eq!(
        (ed.mouse.x, ed.mouse.y, ed.mouse.half_y),
        (num(&m[0]), num(&m[1]), num(&m[2])),
        "mouse pos {ctx}"
    );
    assert_eq!(
        (ed.mouse.started, ed.mouse.drawing, button),
        (m[3].as_bool().unwrap(), m[4].as_bool().unwrap(), num(&m[5])),
        "mouse state {ctx}"
    );
    let c = want.get("cursor").unwrap().as_array().unwrap();
    let cmode = match ed.cursor.mode {
        moebius2_editor::CursorMode::Editing => 0,
        moebius2_editor::CursorMode::Selection => 1,
        moebius2_editor::CursorMode::Operation => 2,
    };
    assert_eq!(
        (cmode, ed.cursor.x, ed.cursor.y, ed.cursor.hidden),
        (num(&c[0]), num(&c[1]), num(&c[2]), c[3].as_bool().unwrap()),
        "cursor {ctx}"
    );
    assert_eq!(
        (ed.undo_depth() as i64, ed.redo_depth() as i64),
        (
            num(want.get("undo").unwrap()),
            num(want.get("redo").unwrap())
        ),
        "undo depth {ctx}"
    );
}

#[test]
fn stroke_sessions_match_legacy_editor() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/oracle/stroke_sessions.json"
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
            .map(|c| parse_cell(c))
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
        let mut prev_grid: Option<Vec<String>> = Some(strings(s.get("initial").unwrap()));
        let ops = s.get("ops").unwrap().as_array().unwrap();
        let steps = s.get("steps").unwrap().as_array().unwrap();
        assert_eq!(ops.len(), steps.len(), "seed {seed}");
        for (i, (op, want)) in ops.iter().zip(steps).enumerate() {
            let op = op.as_array().unwrap();
            let name = op[0].as_str().unwrap();
            let a = &op[1..];
            let n = |i: usize| num(&a[i]);
            match name {
                "tool" => ed.start_tool(tool_of(n(0))),
                "mode" => ed.mode = mode_of(n(0)),
                "brush_size" => ed.brush_size = n(0),
                "custom_index" => ed.custom_block_index = n(0) as u8,
                "colorize" => {
                    ed.colorize_fg = a[0].as_bool().unwrap();
                    ed.colorize_bg = a[1].as_bool().unwrap();
                }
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
                "view" => {
                    ed.view.zoom = flt(&a[0]);
                    ed.view.left = flt(&a[1]);
                    ed.view.top = flt(&a[2]);
                }
                "down" | "move" | "up" => {
                    let (zoom, left, top) = (ed.view.zoom, ed.view.left, ed.view.top);
                    let ev = Pointer {
                        x: left + (flt(&a[0]) * 8.0 + flt(&a[1])) * zoom,
                        y: top + (flt(&a[2]) * 16.0 + flt(&a[3])) * zoom,
                        button: a.get(4).and_then(|v| v.as_f64()).unwrap_or(0.0) as u8,
                        shift: a.get(5).and_then(|v| v.as_bool()).unwrap_or(false),
                        ctrl: a.get(6).and_then(|v| v.as_bool()).unwrap_or(false),
                        alt: a.get(7).and_then(|v| v.as_bool()).unwrap_or(false),
                    };
                    match name {
                        "down" => {
                            ed.pointer_down(ev);
                        }
                        "move" => ed.pointer_move(ev),
                        _ => ed.pointer_up(ev),
                    }
                }
                "escape" => ed.escape_key(),
                "tab" => ed.tab_key(a[0].as_bool().unwrap()),
                "fkey" => ed.f_key_pressed(n(0) as usize),
                "undo" => ed.undo(),
                "redo" => ed.redo(),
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
    assert!(total > 4000, "{total}");
}
