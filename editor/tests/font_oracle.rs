//! Font (TheDraw) tool sessions recorded from the legacy `font.js` (`tools/gen_font_oracle.js`).

use libtextmode::document::{Block, Document};
use libtextmode::json::{self, Value};
use libtextmode::palette::Rgb;
use libtextmode::tdf::{TdfCell, TdfFont};
use moebius2_editor::{CursorMode, Editor, Pointer, Tool};
use std::collections::BTreeMap;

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

fn parse_cell(s: &str) -> Block {
    let p: Vec<&str> = s.split('/').collect();
    Block {
        code: p[0].parse().unwrap(),
        fg: p[1].parse().unwrap(),
        bg: p[2].parse().unwrap(),
        fg_rgb: None,
        bg_rgb: None,
        fg_idx: None,
        bg_idx: None,
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

fn font_from_json(v: &Value) -> TdfFont {
    let mut chars = BTreeMap::new();
    for entry in v.get("chars").unwrap().as_array().unwrap() {
        let e = entry.as_array().unwrap();
        let rows = e[1]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                row.as_array()
                    .unwrap()
                    .iter()
                    .map(|c| TdfCell {
                        code: num(c.get("code").unwrap()) as u8,
                        fg: num(c.get("fg").unwrap()) as u8,
                        bg: num(c.get("bg").unwrap()) as u8,
                    })
                    .collect()
            })
            .collect();
        chars.insert(num(&e[0]) as u8, rows);
    }
    TdfFont {
        name: v.get("name").unwrap().as_str().unwrap().to_string(),
        kind: num(v.get("type").unwrap()) as u8,
        spacing: num(v.get("spacing").unwrap()) as u8,
        block_size: num(v.get("block_size").unwrap()) as u8,
        chars,
    }
}

fn rgb_of(v: &Value) -> Option<Rgb> {
    match v {
        Value::Null => None,
        o => Some(Rgb {
            r: num(o.get("r").unwrap()) as u8,
            g: num(o.get("g").unwrap()) as u8,
            b: num(o.get("b").unwrap()) as u8,
        }),
    }
}

#[test]
fn font_sessions_match_legacy_editor() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/oracle/font_sessions.json"
    ))
    .unwrap();
    let root = json::parse(&text).unwrap();
    let fonts: Vec<TdfFont> = root
        .get("fonts")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(font_from_json)
        .collect();
    let mut total = 0;
    for s in root.get("sessions").unwrap().as_array().unwrap() {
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
        let mut ed = Editor::new(doc);
        let mut prev_grid = strings(s.get("initial").unwrap());
        let ops = s.get("ops").unwrap().as_array().unwrap();
        let steps = s.get("steps").unwrap().as_array().unwrap();
        for (i, (op, want)) in ops.iter().zip(steps).enumerate() {
            let op = op.as_array().unwrap();
            let a = &op[1..];
            let ctx = format!(
                "seed {seed} op {i} {}",
                json::write(&Value::Arr(op.to_vec()))
            );
            match op[0].as_str().unwrap() {
                "tool" => ed.start_tool(match num(&a[0]) {
                    0 => Tool::Select,
                    1 => Tool::Brush,
                    _ => Tool::Font,
                }),
                "font" => ed.set_font(Some(fonts[num(&a[0]) as usize].clone())),
                "no_font" => ed.set_font(None),
                "colors" => ed.set_font_colors(
                    num(&a[0]) as u8,
                    num(&a[1]) as u8,
                    rgb_of(&a[2]),
                    rgb_of(&a[3]),
                ),
                "mdown" | "mup" => {
                    let ev = Pointer {
                        x: (num(&a[0]) * 8 + 4) as f64,
                        y: (num(&a[1]) * 16 + 8) as f64,
                        button: 0,
                        shift: false,
                        ctrl: false,
                        alt: false,
                    };
                    if op[0].as_str() == Some("mdown") {
                        ed.pointer_down(ev);
                    } else {
                        ed.pointer_up(ev);
                    }
                }
                "key" => ed.key_typed_event(num(&a[0]) as u8),
                "backspace" => ed.backspace_event(),
                "new_line" => ed.new_line_event(),
                "insert_mode" => ed.insert_mode = a[0].as_bool().unwrap(),
                "undo" => ed.undo(),
                "redo" => ed.redo(),
                other => panic!("unknown op {other}"),
            }
            let cols = ed.doc.columns as i64;
            let grid: Vec<String> = (0..ed.doc.columns * ed.doc.rows)
                .map(|i| cell_str(&ed.at(i as i64 % cols, i as i64 / cols).unwrap()))
                .collect();
            if let Some(g) = want.get("grid").filter(|g| g.as_array().is_some()) {
                prev_grid = strings(g);
            }
            let diffs: Vec<String> = grid
                .iter()
                .zip(&prev_grid)
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .map(|(i, (a, b))| format!("cell {i}: got {a} want {b}"))
                .collect();
            assert!(diffs.is_empty(), "grid {ctx}: {diffs:?}");
            let f = want.get("font").unwrap().as_array().unwrap();
            assert_eq!(
                (ed.font_tool.x, ed.font_tool.y),
                (num(&f[0]), num(&f[1])),
                "font cursor {ctx}"
            );
            let c = want.get("cursor").unwrap().as_array().unwrap();
            let cmode = match ed.cursor.mode {
                CursorMode::Editing => 0,
                CursorMode::Selection => 1,
                CursorMode::Operation => 2,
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
                "undo {ctx}"
            );
            total += 1;
        }
    }
    assert!(total > 2000, "{total}");
}
