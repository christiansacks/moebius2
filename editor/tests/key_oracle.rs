//! Key press sessions recorded from the legacy `keyboard.js` and the tools it drives
//! (`tools/gen_key_oracle.js`).

use libtextmode::document::{Block, Document};
use libtextmode::json::{self, Value};
use libtextmode::palette::Rgb;
use moebius2_editor::{Clip, CursorMode, Editor, KeyEvent, Pointer, Tool};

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

fn clip_snap(c: &Clip) -> String {
    let data: Vec<String> = c
        .data
        .iter()
        .map(|b| b.as_ref().map_or("null".to_string(), cell_str))
        .collect();
    format!(
        "{}x{} t{} u{} m{} {}",
        c.columns,
        c.rows,
        c.transparent,
        c.underneath,
        c.is_move,
        data.join(",")
    )
}

fn want_clip(v: &Value) -> Option<String> {
    if matches!(v, Value::Null) {
        return None;
    }
    let data = strings(v.get("data").unwrap()).join(",");
    Some(format!(
        "{}x{} t{} u{} m{} {}",
        num(v.get("columns").unwrap()),
        num(v.get("rows").unwrap()),
        v.get("transparent").unwrap().as_bool().unwrap(),
        v.get("underneath").unwrap().as_bool().unwrap(),
        v.get("is_move").unwrap().as_bool().unwrap(),
        data
    ))
}

#[test]
fn key_sessions_match_legacy_keyboard() {
    run("key_sessions.json", false);
}

#[test]
fn key_sessions_match_legacy_keyboard_on_macos() {
    run("key_sessions_darwin.json", true);
}

fn run(file: &str, darwin: bool) {
    let text = std::fs::read_to_string(format!(
        "{}/tests/oracle/{file}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let root = json::parse(&text).unwrap();
    let mut total = 0;
    for s in root.as_array().unwrap() {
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
        ed.darwin = darwin;
        ed.fkey_sets = s
            .get("fkey_sets")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|set| {
                let mut a = [0u8; 12];
                for (i, k) in set.as_array().unwrap().iter().enumerate() {
                    a[i] = num(k) as u8;
                }
                a
            })
            .collect();
        ed.change_fkeys(0);
        ed.start_tool(Tool::Select);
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
            let flag = |v: &Value| v.as_bool().unwrap();
            match op[0].as_str().unwrap() {
                "key" => {
                    ed.keydown(&KeyEvent {
                        code: a[0].as_str().unwrap().to_string(),
                        key: a[1].as_str().unwrap().to_string(),
                        shift: flag(&a[2]),
                        ctrl: flag(&a[3]),
                        alt: flag(&a[4]),
                        meta: flag(&a[5]),
                    });
                }
                "numpad" => ed.use_numpad = flag(&a[0]),
                "use_shift" => ed.use_shift = flag(&a[0]),
                "tool" => ed.start_tool(match num(&a[0]) {
                    0 => Tool::Select,
                    1 => Tool::Brush,
                    3 => Tool::Line,
                    _ => Tool::Font,
                }),
                "click" => {
                    let ev = Pointer {
                        x: (num(&a[0]) * 8 + 4) as f64,
                        y: (num(&a[1]) * 16 + 8) as f64,
                        button: 0,
                        shift: false,
                        ctrl: false,
                        alt: false,
                    };
                    ed.pointer_down(ev);
                    ed.pointer_up(ev);
                }
                "insert_mode" => ed.insert_mode = flag(&a[0]),
                "overwrite_mode" => ed.overwrite_mode = flag(&a[0]),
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
            let c = want.get("cursor").unwrap().as_array().unwrap();
            let cmode = match ed.cursor.mode {
                CursorMode::Editing => 0,
                CursorMode::Selection => 1,
                CursorMode::Operation => 2,
            };
            let sel = ed.cursor.selection;
            assert_eq!(
                (
                    cmode,
                    ed.cursor.x,
                    ed.cursor.y,
                    ed.cursor.hidden,
                    sel.sx,
                    sel.sy
                ),
                (
                    num(&c[0]),
                    num(&c[1]),
                    num(&c[2]),
                    c[3].as_bool().unwrap(),
                    num(&c[4]),
                    num(&c[5])
                ),
                "cursor {ctx}"
            );
            if !matches!(c[6], Value::Null) {
                assert_eq!(
                    (sel.dx, sel.dy),
                    (num(&c[6]), num(&c[7])),
                    "selection {ctx}"
                );
            }
            assert_eq!(
                ed.cursor
                    .operation
                    .as_ref()
                    .filter(|_| cmode == 2)
                    .map(clip_snap),
                want_clip(want.get("op").unwrap()),
                "operation {ctx}"
            );
            assert_eq!(
                ed.clipboard.as_ref().map(clip_snap),
                want_clip(want.get("copied").unwrap()),
                "clipboard {ctx}"
            );
            let col = want.get("colors").unwrap().as_array().unwrap();
            assert_eq!(
                (ed.colors.fg as i64, ed.colors.bg as i64),
                (num(&col[0]), num(&col[1])),
                "colors {ctx}"
            );
            let f = want.get("fkey").unwrap().as_array().unwrap();
            assert_eq!(
                (
                    ed.fkey_index as i64,
                    ed.custom_block_index as i64,
                    ed.mode as i64
                ),
                (num(&f[0]), num(&f[1]), num(&f[2])),
                "fkey {ctx}"
            );
            let u = want.get("undo").unwrap().as_array().unwrap();
            assert_eq!(
                (ed.undo_depth() as i64, ed.redo_depth() as i64),
                (num(&u[0]), num(&u[1])),
                "undo {ctx}"
            );
            total += 1;
        }
    }
    assert!(total > 4000, "{total}");
}
