//! Layer and animation sessions recorded from the legacy `doc.js` (`tools/gen_layer_oracle.js`).

use libtextmode::document::{Block, Document, BLANK};
use libtextmode::json::{self, Value};
use libtextmode::layers::Layer;
use libtextmode::palette::Rgb;
use moebius2_editor::Editor;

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

fn layer_str(l: &Layer) -> String {
    let cells: Vec<String> = l
        .data
        .iter()
        .map(|b| b.as_ref().map_or("null".to_string(), cell_str))
        .collect();
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}",
        l.name,
        l.visible,
        l.locked,
        l.opacity,
        l.blend_mode,
        l.offset_x,
        l.offset_y,
        cells.join(",")
    )
}

fn layer_strs(layers: &[Layer], fallback: &Editor) -> Vec<String> {
    if layers.is_empty() {
        // A plain document is one Background layer holding its cells.
        let cells: Vec<String> = fallback.doc.data.iter().map(cell_str).collect();
        return vec![format!(
            "Background|true|false|1|normal|0|0|{}",
            cells.join(",")
        )];
    }
    layers.iter().map(layer_str).collect()
}

fn check_layers(ed: &Editor, want: &Value, ctx: &str) {
    let want = json::parse(want.as_str().unwrap()).unwrap();
    assert_eq!(
        layer_strs(&ed.doc.layers, ed),
        strings(want.get("layers").unwrap()),
        "layers {ctx}"
    );
    assert_eq!(
        ed.active_layer as i64,
        num(want.get("active").unwrap()),
        "active {ctx}"
    );
    assert_eq!(
        ed.current_frame as i64,
        num(want.get("frame").unwrap()),
        "frame {ctx}"
    );
    match want.get("anim").unwrap() {
        Value::Null => assert!(ed.doc.animation.is_none(), "animation {ctx}"),
        a => {
            let anim = ed.doc.animation.as_ref().expect(ctx);
            assert_eq!(
                anim.fps,
                a.get("fps").unwrap().as_f64().unwrap(),
                "fps {ctx}"
            );
            let frames = a.get("frames").unwrap().as_array().unwrap();
            assert_eq!(anim.frames.len(), frames.len(), "frame count {ctx}");
            for (i, (f, w)) in anim.frames.iter().zip(frames).enumerate() {
                assert_eq!(
                    f.delay_ms,
                    w.get("delay").unwrap().as_f64().unwrap(),
                    "delay {i} {ctx}"
                );
                assert_eq!(
                    f.reveal,
                    w.get("reveal").unwrap().as_str().unwrap(),
                    "reveal {i} {ctx}"
                );
                let sb = match w.get("scene").unwrap() {
                    Value::Null => None,
                    v => Some(v.as_bool().unwrap()),
                };
                assert_eq!(
                    f.scene_break.as_ref().map(|v| v.as_bool().unwrap()),
                    sb,
                    "scene {i} {ctx}"
                );
                let layers = ed.frame_layers(i).unwrap();
                assert_eq!(
                    layer_strs(layers, ed),
                    strings(w.get("layers").unwrap()),
                    "frame {i} layers {ctx}"
                );
            }
        }
    }
}

#[test]
fn layer_sessions_match_legacy_doc() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/oracle/layer_sessions.json"
    ))
    .unwrap();
    let root = json::parse(&text).unwrap();
    let blank = cell_str(&BLANK);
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
            let st = |v: &Value| v.as_str().unwrap().to_string();
            let flag = |v: &Value| v.as_bool().unwrap();
            match op[0].as_str().unwrap() {
                "draw" => {
                    ed.start_undo();
                    ed.change_data(
                        num(&a[0]),
                        num(&a[1]),
                        num(&a[2]) as u8,
                        num(&a[3]) as u8,
                        num(&a[4]) as u8,
                        None,
                        true,
                        Default::default(),
                    );
                }
                "resize" => {
                    ed.resize(num(&a[0]) as usize, num(&a[1]) as usize);
                    if ed.layer_count() > 1 {
                        ed.reset_undos();
                    }
                }
                "undo" => ed.undo(),
                "redo" => ed.redo(),
                "add_layer" => ed.add_layer(a[0].as_str()),
                "duplicate" => ed.duplicate_layer(),
                "delete_layer" => ed.delete_layer(num(&a[0])),
                "up" => ed.move_layer_up(num(&a[0])),
                "down" => ed.move_layer_down(num(&a[0])),
                "move_to" => ed.move_layer_to(num(&a[0]), num(&a[1])),
                "rename" => ed.rename_layer(num(&a[0]), &st(&a[1])),
                "visible" => ed.set_layer_visible(num(&a[0]), flag(&a[1])),
                "locked" => ed.set_layer_locked(num(&a[0]), flag(&a[1])),
                "opacity" => ed.set_layer_opacity(num(&a[0]), a[1].as_f64().unwrap()),
                "blend" => ed.set_layer_blend_mode(num(&a[0]), &st(&a[1])),
                "merge_down" => ed.merge_layer_down(num(&a[0])),
                "merge_all" => ed.merge_all_layers(),
                "flatten" => ed.flatten(),
                "active" => ed.set_active_layer(num(&a[0])),
                "anim_on" => ed.enable_animation_mode(),
                "anim_off" => ed.disable_animation_mode(),
                "goto" => ed.goto_frame(num(&a[0])),
                "clone_frame" => ed.clone_frame(num(&a[0])),
                "blank_frame" => ed.add_blank_frame(num(&a[0]), flag(&a[1])),
                "delete_frame" => ed.delete_frame(num(&a[0])),
                "move_frame" => ed.move_frame(num(&a[0]), num(&a[1])),
                "delay" => ed.set_frame_delay(num(&a[0]), a[1].as_f64().unwrap()),
                "reveal" => ed.set_frame_reveal(num(&a[0]), &st(&a[1])),
                "scene_break" => ed.set_scene_break(num(&a[0]), flag(&a[1])),
                "fps" => ed.set_animation_fps(a[0].as_f64().unwrap()),
                other => panic!("unknown op {other}"),
            }
            if let Some(g) = want.get("grid").filter(|g| g.as_array().is_some()) {
                // A single layer with transparent cells shows as blank in the Rust document.
                prev_grid = strings(g)
                    .into_iter()
                    .map(|c| if c == "null" { blank.clone() } else { c })
                    .collect();
            }
            let cols = ed.doc.columns as i64;
            let grid: Vec<String> = (0..ed.doc.columns * ed.doc.rows)
                .map(|i| cell_str(&ed.at(i as i64 % cols, i as i64 / cols).unwrap()))
                .collect();
            assert_eq!(grid.len(), prev_grid.len(), "grid size {ctx}");
            let diffs: Vec<String> = grid
                .iter()
                .zip(&prev_grid)
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .map(|(i, (a, b))| format!("cell {i}: got {a} want {b}"))
                .collect();
            assert!(diffs.is_empty(), "grid {ctx}: {diffs:?}");
            if want.get("layers").unwrap().as_str().is_some() {
                check_layers(&ed, want.get("layers").unwrap(), &ctx);
                let _ = &mut prev_grid;
            }
            let u = want.get("undo").unwrap().as_array().unwrap();
            assert_eq!(
                (ed.undo_depth() as i64, ed.redo_depth() as i64),
                (num(&u[0]), num(&u[1])),
                "undo {ctx}"
            );
            total += 1;
        }
    }
    assert!(total > 3000, "{total}");
}
