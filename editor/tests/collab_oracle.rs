//! Collaboration client sessions recorded from the legacy `Connection` class in `doc.js`
//! (`tools/gen_collab_oracle.js`).

use libtextmode::document::{Block, Document};
use libtextmode::json::{self, Value};
use libtextmode::layers::Layer;
use libtextmode::palette::Rgb;
use moebius2_editor::{Clip, CursorMode, Editor, KeyEvent, Tool};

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

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

/// JSON with object keys sorted, so frames compare regardless of key order.
fn canon(v: &Value) -> String {
    match v {
        Value::Obj(items) => {
            // The legacy client sometimes sends `null` where this one leaves a field out.
            let mut items: Vec<_> = items.iter().filter(|(_, v)| *v != Value::Null).collect();
            items.sort_by(|a, b| a.0.cmp(&b.0));
            let parts: Vec<String> = items
                .iter()
                .map(|(k, v)| format!("{}:{}", json::write(&Value::Str(k.clone())), canon(v)))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Arr(a) => format!("[{}]", a.iter().map(canon).collect::<Vec<_>>().join(",")),
        other => json::write(other),
    }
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

fn layer_strs(layers: &[Layer], ed: &Editor) -> Vec<String> {
    if layers.is_empty() {
        let cells: Vec<String> = ed.doc.data.iter().map(cell_str).collect();
        return vec![format!(
            "Background|true|false|1|normal|0|0|{}",
            cells.join(",")
        )];
    }
    layers.iter().map(layer_str).collect()
}

fn clip_from(v: &Value) -> Clip {
    let data = v
        .get("data")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(moebius2_editor::block_from_value)
        .collect();
    Clip {
        columns: num(v.get("columns").unwrap()) as usize,
        rows: num(v.get("rows").unwrap()) as usize,
        data,
        transparent: false,
        underneath: false,
        is_move: false,
    }
}

fn clip_snap(c: &Clip) -> String {
    let d: Vec<String> = c
        .data
        .iter()
        .map(|b| b.as_ref().map_or("null".to_string(), cell_str))
        .collect();
    format!("{}x{} {}", c.columns, c.rows, d.join(","))
}

fn want_clip(v: &Value) -> Option<String> {
    if matches!(v, Value::Null) {
        return None;
    }
    Some(format!(
        "{}x{} {}",
        num(v.get("columns").unwrap()),
        num(v.get("rows").unwrap()),
        strings(v.get("data").unwrap()).join(",")
    ))
}

#[test]
fn collab_sessions_match_legacy_connection() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/oracle/collab_sessions.json"
    ))
    .unwrap();
    let root = json::parse(&text).unwrap();
    let mut total = 0;
    for s in root.as_array().unwrap() {
        let seed = num(s.get("seed").unwrap());
        let mut ed = Editor::new(Document::new(4, 3));
        let nick = s.get("nick").unwrap().as_str().unwrap();
        let group = s.get("group").unwrap().as_str().unwrap();
        ed.collab_connect(nick, group);
        let mut now: u64 = num(s.get("t0").unwrap()) as u64;
        ed.collab_set_time(now);
        ed.collab.as_mut().unwrap().open("pw");
        let mut prev_grid: Option<Vec<String>> = None;
        let mut prev_frames: Option<Value> = None;
        let ops = s.get("ops").unwrap().as_array().unwrap();
        let steps = s.get("steps").unwrap().as_array().unwrap();
        for (i, (op, want)) in ops.iter().zip(steps).enumerate() {
            let op = op.as_array().unwrap();
            let a = &op[1..];
            let ctx = format!(
                "seed {seed} op {i} {}",
                json::write(&Value::Arr(op.to_vec()))
            );
            let n = |k: usize| num(&a[k]);
            match op[0].as_str().unwrap() {
                "recv" => ed.collab_receive(&json::write(&a[0])),
                "close" => ed.collab_closed(),
                "tick" => {
                    now += n(0) as u64;
                    ed.collab_tick(now);
                }
                "move_to" => ed.move_to(n(0), n(1)),
                "mode" => match a[0].as_str().unwrap() {
                    "editing" => ed.start_editing_mode(),
                    "selection" => ed.start_selection_mode(),
                    _ => ed.start_operation_mode(false),
                },
                "tool" => ed.start_tool(if n(0) == 0 { Tool::Select } else { Tool::Brush }),
                "rotate" => ed.op_rotate(),
                "flip_x" => ed.op_flip_x(),
                "flip_y" => ed.op_flip_y(),
                "paste_sel" => ed.paste_as_selection(clip_from(&a[0])),
                "draw" => {
                    ed.start_undo();
                    ed.change_data(
                        n(0),
                        n(1),
                        n(2) as u8,
                        n(3) as u8,
                        n(4) as u8,
                        None,
                        true,
                        Default::default(),
                    );
                }
                "undo" => ed.undo(),
                "redo" => ed.redo(),
                "chat" => ed.collab_chat(a[0].as_str().unwrap()),
                "set_bg" => ed.collab_set_bg(n(0) as u8),
                "alt_digit" => {
                    ed.keydown(&KeyEvent {
                        code: format!("Digit{}", n(0)),
                        key: n(0).to_string(),
                        alt: true,
                        ..Default::default()
                    });
                }
                "sauce" => ed.set_sauce(
                    a[0].as_str().unwrap(),
                    a[1].as_str().unwrap(),
                    a[2].as_str().unwrap(),
                    a[3].as_str().unwrap(),
                ),
                "font" => ed.set_font_name(a[0].as_str().unwrap()),
                "ice" => ed.set_ice_colors(a[0].as_bool().unwrap()),
                "nine" => ed.set_use_9px_font(a[0].as_bool().unwrap()),
                "canvas_size" => ed
                    .collab
                    .as_mut()
                    .unwrap()
                    .set_canvas_size(n(0) as usize, n(1) as usize),
                "blank_frame" => ed.add_blank_frame(n(0), a[1].as_bool().unwrap()),
                "clone_frame" => ed.clone_frame(n(0)),
                "delete_frame" => ed.delete_frame(n(0)),
                "move_frame" => ed.move_frame(n(0), n(1)),
                "delay" => ed.set_frame_delay(n(0), a[1].as_f64().unwrap()),
                "reveal" => ed.set_frame_reveal(n(0), a[1].as_str().unwrap()),
                "scene_break" => ed.set_scene_break(n(0), a[1].as_bool().unwrap()),
                other => panic!("unknown op {other}"),
            }
            ed.flush_deferred();
            let c = ed.collab.as_mut().unwrap();
            // frames sent
            let sent: Vec<String> = std::mem::take(&mut c.sent)
                .iter()
                .map(|t| canon(&json::parse(t).unwrap()))
                .collect();
            let want_sent: Vec<String> = want
                .get("sent")
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(|t| canon(&json::parse(t.as_str().unwrap()).unwrap()))
                .collect();
            assert_eq!(sent, want_sent, "sent {ctx}");
            // notifications
            let notes: Vec<String> = ed
                .take_notes()
                .iter()
                .map(|n| {
                    let mut v = vec![Value::Str(n.name.clone())];
                    v.extend(n.args.clone());
                    canon(&Value::Arr(v))
                })
                .collect();
            let want_notes: Vec<String> = want
                .get("notes")
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(canon)
                .collect();
            assert_eq!(notes, want_notes, "notes {ctx}");
            // connection state
            let c = ed.collab.as_ref().unwrap();
            let w = want.get("conn").unwrap().as_array().unwrap();
            assert_eq!(
                (c.connected, c.ready, c.animation_server),
                (
                    w[0].as_bool().unwrap(),
                    w[3].as_bool().unwrap(),
                    w[4].as_bool().unwrap()
                ),
                "conn {ctx}"
            );
            if c.ready {
                assert_eq!((c.id, c.status), (num(&w[1]), num(&w[2])), "conn id {ctx}");
            }
            // users
            let wu = want.get("users").unwrap();
            let Value::Obj(wu) = wu else { panic!("users") };
            assert_eq!(c.users.len(), wu.len(), "user count {ctx}");
            for (id, wv) in wu {
                let u = c
                    .users
                    .get(&id.parse::<i64>().unwrap())
                    .unwrap_or_else(|| panic!("user {id} {ctx}"));
                let wv = wv.as_array().unwrap();
                let opt = |v: &Value| v.as_str().map(str::to_string);
                assert_eq!(u.nick, opt(&wv[0]), "nick {id} {ctx}");
                assert_eq!(u.group, opt(&wv[1]), "group {id} {ctx}");
                assert_eq!(u.status, num(&wv[2]), "status {id} {ctx}");
                assert_eq!(
                    u.last_row,
                    wv[3].as_f64().map(|r| r as i64),
                    "last_row {id} {ctx}"
                );
                match (&u.cursor, &wv[4]) {
                    (None, Value::Null) => {}
                    (Some(cur), Value::Arr(wc)) => {
                        let mode = match cur.mode {
                            CursorMode::Editing => 0,
                            CursorMode::Selection => 1,
                            CursorMode::Operation => 2,
                        };
                        assert_eq!(
                            (
                                mode,
                                cur.x,
                                cur.y,
                                cur.hidden,
                                cur.selection.sx,
                                cur.selection.sy,
                                cur.selection.dx,
                                cur.selection.dy
                            ),
                            (
                                num(&wc[0]),
                                num(&wc[1]),
                                num(&wc[2]),
                                wc[3].as_bool().unwrap(),
                                num(&wc[4]),
                                num(&wc[5]),
                                num(&wc[6]),
                                num(&wc[7])
                            ),
                            "cursor {id} {ctx}"
                        );
                        assert_eq!(
                            cur.operation.as_ref().map(clip_snap),
                            want_clip(&wc[8]),
                            "operation {id} {ctx}"
                        );
                    }
                    (got, want) => panic!("cursor presence {id} {ctx}: {got:?} vs {want:?}"),
                }
            }
            // document
            let d = want.get("doc").unwrap().as_array().unwrap();
            let pal = match ed.doc.palette {
                libtextmode::document::PaletteKind::Ega => "ega",
                libtextmode::document::PaletteKind::C64 => "c64",
            };
            assert_eq!(
                (
                    ed.doc.columns as i64,
                    ed.doc.rows as i64,
                    ed.doc.title.as_str(),
                    ed.doc.author.as_str(),
                    ed.doc.group.as_str(),
                    ed.doc.comments.as_str(),
                    ed.doc.ice_colors,
                    ed.doc.use_9px_font,
                    ed.doc.font_name.as_str(),
                    pal,
                    ed.doc.extended_colors.unwrap_or(false)
                ),
                (
                    num(&d[0]),
                    num(&d[1]),
                    d[2].as_str().unwrap(),
                    d[3].as_str().unwrap(),
                    d[4].as_str().unwrap(),
                    d[5].as_str().unwrap(),
                    d[6].as_bool().unwrap(),
                    d[7].as_bool().unwrap(),
                    d[8].as_str().unwrap(),
                    d[9].as_str().unwrap(),
                    d[10].as_bool().unwrap_or(false)
                ),
                "doc {ctx}"
            );
            if let Some(g) = want.get("grid").filter(|g| g.as_array().is_some()) {
                prev_grid = Some(strings(g));
            }
            let cols = ed.doc.columns as i64;
            let grid: Vec<String> = (0..ed.doc.columns * ed.doc.rows)
                .map(|i| cell_str(&ed.at(i as i64 % cols, i as i64 / cols).unwrap()))
                .collect();
            let want_grid = prev_grid.clone().unwrap();
            let diffs: Vec<String> = grid
                .iter()
                .zip(&want_grid)
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .map(|(i, (a, b))| format!("cell {i}: got {a} want {b}"))
                .collect();
            assert!(
                diffs.is_empty() && grid.len() == want_grid.len(),
                "grid {ctx}: {diffs:?}"
            );
            // frames
            if let Some(f) = want.get("frames").filter(|f| f.as_str().is_some()) {
                prev_frames = Some(json::parse(f.as_str().unwrap()).unwrap());
            }
            if let Some(wf) = &prev_frames {
                let anim = ed.doc.animation.as_ref().expect(&ctx);
                assert_eq!(
                    ed.current_frame as i64,
                    num(wf.get("cur").unwrap()),
                    "cur frame {ctx}"
                );
                assert_eq!(
                    anim.fps,
                    wf.get("fps").unwrap().as_f64().unwrap(),
                    "fps {ctx}"
                );
                let frames = wf.get("frames").unwrap().as_array().unwrap();
                assert_eq!(anim.frames.len(), frames.len(), "frame count {ctx}");
                for (j, (f, w)) in anim.frames.iter().zip(frames).enumerate() {
                    assert_eq!(
                        f.delay_ms,
                        w.get("d").unwrap().as_f64().unwrap(),
                        "delay {j} {ctx}"
                    );
                    assert_eq!(
                        f.reveal,
                        w.get("rv").unwrap().as_str().unwrap(),
                        "reveal {j} {ctx}"
                    );
                    let sb = f.scene_break.as_ref().map(|v| v.as_bool().unwrap());
                    let wsb = w.get("sb").unwrap().as_bool();
                    assert_eq!(sb, wsb, "scene {j} {ctx}");
                    assert_eq!(
                        layer_strs(ed.frame_layers(j).unwrap(), &ed),
                        strings(w.get("layers").unwrap()),
                        "frame {j} {ctx}"
                    );
                }
                assert_eq!(
                    layer_strs(&ed.doc.layers, &ed),
                    strings(wf.get("layers").unwrap()),
                    "live layers {ctx}"
                );
            }
            // local cursor
            let lc = want.get("cursor").unwrap().as_array().unwrap();
            let lmode = match ed.cursor.mode {
                CursorMode::Editing => 0,
                CursorMode::Selection => 1,
                CursorMode::Operation => 2,
            };
            assert_eq!(
                (lmode, ed.cursor.x, ed.cursor.y, ed.cursor.hidden),
                (
                    num(&lc[0]),
                    num(&lc[1]),
                    num(&lc[2]),
                    lc[3].as_bool().unwrap()
                ),
                "local cursor {ctx}"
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
    assert!(total > 2500, "{total}");
}
