//! Replays editing sessions recorded from the legacy JavaScript editor
//! (`tools/gen_editor_oracle.js`) and checks the canvas after every operation.

use libtextmode::document::{Block, Document};
use libtextmode::json::{self, Value};
use libtextmode::palette::Rgb;
use moebius2_editor::{Editor, Ext, Mode, Press, Pt, Tool};

fn num(v: &Value) -> i64 {
    v.as_f64().expect("number") as i64
}

fn opt_rgb(v: &Value) -> Option<Rgb> {
    match v {
        Value::Null => None,
        o => Some(Rgb {
            r: num(o.get("r").unwrap()) as u8,
            g: num(o.get("g").unwrap()) as u8,
            b: num(o.get("b").unwrap()) as u8,
        }),
    }
}

fn opt_idx(v: &Value) -> Option<u32> {
    match v {
        Value::Null => None,
        o => Some(num(o) as u32),
    }
}

fn opt_col(v: &Value) -> Option<u8> {
    match v {
        Value::Null => None,
        o => Some(num(o) as u8),
    }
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

fn snapshot(ed: &Editor) -> (Vec<Vec<String>>, Option<Vec<String>>) {
    let cols = ed.doc.columns as i64;
    let top: Vec<String> = (0..ed.doc.columns * ed.doc.rows)
        .map(|i| cell_str(&ed.at(i as i64 % cols, i as i64 / cols).unwrap()))
        .collect();
    if ed.doc.layers.len() > 1 {
        let layers = ed
            .doc
            .layers
            .iter()
            .map(|l| {
                l.data
                    .iter()
                    .map(|c| c.as_ref().map_or("null".to_string(), cell_str))
                    .collect()
            })
            .collect();
        (layers, Some(top))
    } else {
        (vec![top], None)
    }
}

fn apply(ed: &mut Editor, op: &[Value]) {
    let name = op[0].as_str().unwrap();
    let a = &op[1..];
    let n = |i: usize| num(&a[i]);
    let b = |i: usize| a[i].as_bool().unwrap();
    let c8 = |i: usize| num(&a[i]) as u8;
    match name {
        "start_undo" => ed.start_undo(),
        "undo" => ed.undo(),
        "redo" => ed.redo(),
        "brush_size" => ed.brush_size = n(0),
        "custom_index" => ed.custom_block_index = c8(0),
        "mirror" => ed.mirror_mode = b(0),
        "add_layer" => ed.add_layer(None),
        "half_block_line" => ed.half_block_line(
            n(0),
            n(1),
            n(2),
            n(3),
            c8(4),
            b(5),
            opt_rgb(&a[6]),
            opt_idx(&a[7]),
        ),
        "custom_block_line" => {
            let ext = Ext {
                fg_rgb: opt_rgb(&a[7]),
                fg_idx: opt_idx(&a[8]),
                ..Ext::NONE
            };
            ed.custom_block_line(n(0), n(1), n(2), n(3), c8(4), c8(5), b(6), ext)
        }
        "shading_block_line" => {
            let ext = Ext {
                fg_rgb: opt_rgb(&a[8]),
                fg_idx: opt_idx(&a[9]),
                ..Ext::NONE
            };
            ed.shading_block_line(n(0), n(1), n(2), n(3), c8(4), c8(5), b(6), b(7), ext)
        }
        "clear_block_line" => ed.clear_block_line(n(0), n(1), n(2), n(3), b(4)),
        "replace_color_line" => ed.replace_color_line(
            n(0),
            n(1),
            n(2),
            n(3),
            c8(4),
            c8(5),
            b(6),
            opt_rgb(&a[7]),
            opt_idx(&a[8]),
            opt_rgb(&a[9]),
            opt_idx(&a[10]),
        ),
        "blink_line" => ed.blink_line(n(0), n(1), n(2), n(3), b(4), b(5)),
        "colorize_line" => ed.colorize_line(
            n(0),
            n(1),
            n(2),
            n(3),
            opt_col(&a[4]),
            opt_col(&a[5]),
            b(6),
            opt_rgb(&a[7]),
            opt_rgb(&a[8]),
            opt_idx(&a[9]),
            opt_idx(&a[10]),
        ),
        "palette" => {
            ed.set_fg(c8(0));
            ed.set_bg(c8(1));
            if let Some(c) = opt_rgb(&a[2]) {
                ed.set_truecolor_fg(c.r, c.g, c.b);
            } else if let Some(i) = opt_idx(&a[4]) {
                ed.set_extended_fg(i);
            }
            if let Some(c) = opt_rgb(&a[3]) {
                ed.set_truecolor_bg(c.r, c.g, c.b);
            } else if let Some(i) = opt_idx(&a[5]) {
                ed.set_extended_bg(i);
            }
        }
        "mode" => {
            ed.mode = [
                Mode::HalfBlock,
                Mode::CustomBlock,
                Mode::ShadingBlock,
                Mode::ReplaceColor,
                Mode::Blink,
                Mode::Colorize,
            ][n(0) as usize]
        }
        "colorize_sides" => {
            ed.colorize_fg = b(0);
            ed.colorize_bg = b(1);
        }
        "shape" => {
            let tool = a[0].as_str().unwrap();
            let pt = |i: usize| Pt {
                x: n(i),
                y: n(i + 1),
                half_y: n(i + 2),
            };
            ed.start_tool(match tool {
                "line" => Tool::Line,
                "rect_filled" => Tool::RectangleFilled,
                "rect_outline" => Tool::RectangleOutline,
                "ellipse_filled" => Tool::EllipseFilled,
                "ellipse_outline" => Tool::EllipseOutline,
                _ => Tool::Fill,
            });
            let press = Press {
                left: b(7),
                shift: b(8),
            };
            match tool {
                "line" => ed.tool_line(pt(1), pt(4), press),
                "rect_filled" => ed.tool_rectangle_filled(pt(1), pt(4), press),
                "rect_outline" => ed.tool_rectangle_outline(pt(1), pt(4), press),
                "ellipse_filled" => ed.tool_ellipse_filled(pt(1), pt(4), press),
                "ellipse_outline" => ed.tool_ellipse_outline(pt(1), pt(4), press),
                "fill" => {
                    ed.tool_fill(pt(1), press, true);
                }
                other => panic!("unknown tool {other}"),
            }
        }
        "erase" => ed.erase(n(0), n(1), n(2), n(3)),
        "fill_rect" => ed.fill_rect(n(0), n(1), n(2), n(3), c8(4)),
        "place_copy" => {
            let mut clip = ed.get_clip(n(0), n(1), n(2), n(3));
            clip.transparent = b(6);
            ed.place(&clip, n(4), n(5), b(7));
        }
        "justify" => match a[0].as_str().unwrap() {
            "left" => ed.left_justify_line(n(1) as usize),
            "right" => ed.right_justify_line(n(1) as usize),
            _ => ed.center_line(n(1) as usize),
        },
        "erase_part" => {
            let (x, y) = (n(1), n(2));
            match a[0].as_str().unwrap() {
                "line" => ed.erase_line(y),
                "to_start_of_line" => ed.erase_to_start_of_line(x, y),
                "to_end_of_line" => ed.erase_to_end_of_line(x, y),
                "column" => ed.erase_column(x),
                "to_start_of_column" => ed.erase_to_start_of_column(x, y),
                _ => ed.erase_to_end_of_column(x, y),
            }
        }
        "structural" => {
            let (cols, rows) = (ed.doc.columns, ed.doc.rows);
            let k = n(1) as usize;
            match a[0].as_str().unwrap() {
                "insert_row" => ed.insert_row(k % rows),
                "delete_row" => ed.delete_row(k % rows),
                "insert_column" => ed.insert_column(k % cols),
                "delete_column" => ed.delete_column(k % cols),
                "scroll_up" => ed.scroll_canvas_up(),
                "scroll_down" => ed.scroll_canvas_down(),
                "scroll_left" => ed.scroll_canvas_left(),
                _ => ed.scroll_canvas_right(),
            }
        }
        "change_data" => {
            let ext = Ext {
                fg_rgb: opt_rgb(&a[5]),
                fg_idx: opt_idx(&a[6]),
                ..Ext::NONE
            };
            ed.change_data(n(0), n(1), c8(2), c8(3), c8(4), None, true, ext)
        }
        other => panic!("unknown op {other}"),
    }
}

#[test]
fn sessions_match_legacy_editor() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/oracle/sessions.json"
    ))
    .unwrap();
    let sessions = json::parse(&text).unwrap();
    let mut total_ops = 0;
    for s in sessions.as_array().unwrap() {
        let seed = num(s.get("seed").unwrap());
        let (columns, rows) = (
            num(s.get("columns").unwrap()) as usize,
            num(s.get("rows").unwrap()) as usize,
        );
        let initial = s
            .get("initial")
            .unwrap()
            .get("data")
            .unwrap()
            .as_array()
            .unwrap()[0]
            .clone();
        let mut doc = Document::new(columns, rows);
        doc.data = strings(&initial)
            .iter()
            .map(|c| parse_cell(c).unwrap())
            .collect();
        doc.extended_colors = Some(s.get("extended0").unwrap().as_bool().unwrap());
        let mut ed = Editor::new(doc);
        let ops = s.get("ops").unwrap().as_array().unwrap();
        let grids = s.get("grids").unwrap().as_array().unwrap();
        assert_eq!(ops.len(), grids.len(), "seed {seed}");
        for (i, (op, g)) in ops.iter().zip(grids).enumerate() {
            apply(&mut ed, op.as_array().unwrap());
            let want_layers: Vec<Vec<String>> = g
                .get("data")
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(strings)
                .collect();
            let want_top = g.get("top").map(strings);
            let (got_layers, got_top) = snapshot(&ed);
            assert_eq!(
                got_layers,
                want_layers,
                "seed {seed} op {i} {}",
                json::write(op)
            );
            assert_eq!(
                got_top,
                want_top,
                "seed {seed} op {i} composite {}",
                json::write(op)
            );
            total_ops += 1;
        }
    }
    assert!(total_ops > 1000, "{total_ops}");
}
