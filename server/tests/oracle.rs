//! Replays scripted multi-client sessions recorded from the legacy Node server (see
//! `tools/gen_server_oracle.js`) against the Rust joint logic and compares every message each
//! client received, then the document the server ends up with.

use libtextmode::document::{Block, Document};
use libtextmode::formats::{self, Format};
use libtextmode::json::{self, Value};
use moebius2_server::joint::{Joint, Target};
use moebius2_server::server::{new_document, Config};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Cells of a `frame_doc` whether it still carries `compressed_data` (what the sender wrote, and what
/// the Rust server relays) or the expanded `data` the legacy server leaves behind after it
/// uncompresses the message in place.
fn frame_cells(v: &Value) -> Value {
    let cells: Vec<Block> = match v.get("compressed_data") {
        Some(c) => libtextmode::edit::uncompress_cells(c).unwrap_or_default(),
        None => v
            .get("data")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|c| {
                        let n = |k: &str| c.get(k).and_then(Value::as_f64).unwrap_or(0.0) as u8;
                        Block {
                            code: n("code"),
                            fg: n("fg"),
                            bg: n("bg"),
                            ..libtextmode::document::BLANK
                        }
                    })
                    .collect()
            })
            .unwrap_or_default(),
    };
    Value::Arr(
        cells
            .iter()
            .map(|b| Value::Str(format!("{},{},{}", b.code, b.fg, b.bg)))
            .collect(),
    )
}

/// Sort object keys (JSON objects are unordered); blank chat timestamps and dates; trim the
/// space padding the legacy reader leaves on SAUCE text; compare clone payloads by their cells.
fn normalise(v: &Value) -> Value {
    match v {
        Value::Obj(items) => {
            let sorted: BTreeMap<_, _> = items
                .iter()
                .map(|(k, x)| {
                    let x = match (k.as_str(), x) {
                        ("time" | "date", _) => Value::Str(String::new()),
                        ("title" | "author" | "group" | "comments", Value::Str(s)) => {
                            Value::Str(s.trim_end().to_string())
                        }
                        ("frame_doc", d) => frame_cells(d),
                        _ => normalise(x),
                    };
                    (k.clone(), x)
                })
                .collect();
            Value::Obj(sorted.into_iter().collect())
        }
        Value::Arr(a) => Value::Arr(a.iter().map(normalise).collect()),
        other => other.clone(),
    }
}

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/oracle")
}

fn roundtrip(doc: &Document, file: &str) -> Document {
    let fmt = Format::from_path(Path::new(file));
    let bytes = formats::write(doc, fmt, &libtextmode::document::EncodeOptions::default()).unwrap();
    formats::read(&bytes, fmt, None).unwrap()
}

fn cell(b: &Block) -> String {
    format!(
        "{},{},{},{:?},{:?},{:?},{:?}",
        b.code, b.fg, b.bg, b.fg_rgb, b.bg_rgb, b.fg_idx, b.bg_idx
    )
}

fn describe(d: &Document) -> Vec<String> {
    let mut o = vec![format!(
        "{}x{} {:?} {:?} {:?} {:?} font={} ice={} 9px={}",
        d.columns,
        d.rows,
        d.title,
        d.author,
        d.group,
        d.comments,
        d.font_name,
        d.ice_colors,
        d.use_9px_font
    )];
    o.push(d.data.iter().map(cell).collect::<Vec<_>>().join(" "));
    if let Some(a) = &d.animation {
        for (i, f) in a.frames.iter().enumerate() {
            let sb = f.scene_break.as_ref().map_or("-".to_string(), json::write);
            let cells: Vec<String> = f.layers[0]
                .data
                .iter()
                .map(|c| c.as_ref().map_or("-".into(), cell))
                .collect();
            o.push(format!(
                "frame {i} delay={} reveal={} sb={sb} {}",
                f.delay_ms,
                f.reveal,
                cells.join(" ")
            ));
        }
    }
    o
}

fn run_scenario(name: &str) -> Result<(), String> {
    let d = dir();
    let sc = json::parse(&fs::read_to_string(d.join(format!("{name}.json"))).unwrap()).unwrap();
    let file_name = sc
        .get("file_name")
        .and_then(Value::as_str)
        .unwrap()
        .to_string();
    let columns = sc.get("columns").and_then(Value::as_f64).unwrap() as usize;
    let rows = sc.get("rows").and_then(Value::as_f64).unwrap() as usize;
    let pass = sc.get("pass").and_then(Value::as_str).unwrap_or("");
    let fmt = Format::from_path(Path::new(&file_name));
    let doc = if sc.get("has_initial").is_some_and(Value::truthy) {
        formats::read(
            &fs::read(d.join(format!("{name}.initial"))).unwrap(),
            fmt,
            None,
        )
        .unwrap()
    } else {
        new_document(&Config {
            file: PathBuf::from(&file_name),
            columns,
            rows,
            ..Default::default()
        })
    };
    let mut joint = Joint::new(doc, pass);

    let mut ids: BTreeMap<usize, Option<usize>> = BTreeMap::new();
    let mut owner: BTreeMap<usize, usize> = BTreeMap::new();
    let mut got: BTreeMap<usize, Vec<Value>> = BTreeMap::new();
    let route = |outs: Vec<moebius2_server::joint::Out>,
                 sender: usize,
                 owner: &BTreeMap<usize, usize>,
                 got: &mut BTreeMap<usize, Vec<Value>>| {
        for o in outs {
            let client = match o.to {
                Target::Sender => sender,
                Target::Conn(id) => owner[&id],
            };
            got.entry(client)
                .or_default()
                .push(json::parse(&o.text).unwrap());
        }
    };
    for step in sc.get("steps").and_then(Value::as_array).unwrap() {
        if let Some(c) = step.get("connect").and_then(Value::as_f64) {
            ids.insert(c as usize, None);
            got.entry(c as usize).or_default();
        } else if let Some(msg) = step.get("send") {
            let c = step.get("client").and_then(Value::as_f64).unwrap() as usize;
            let reply = joint.handle(ids[&c], &json::write(msg));
            if let Some(id) = reply.joined {
                ids.insert(c, Some(id));
                owner.insert(id, c);
            }
            route(reply.out, c, &owner, &mut got);
        } else if let Some(c) = step.get("close").and_then(Value::as_f64) {
            let c = c as usize;
            if let Some(id) = ids.get_mut(&c).and_then(Option::take) {
                let outs = joint.leave(id);
                owner.remove(&id);
                // A closed connection's own entry is gone, but others may still hear about it.
                route(outs, c, &owner, &mut got);
            }
        }
    }

    let expected = sc.get("expected").unwrap();
    for (client, msgs) in &got {
        let want = expected
            .get(&client.to_string())
            .and_then(Value::as_array)
            .unwrap_or(&[]);
        for i in 0..msgs.len().max(want.len()) {
            let (g, w) = (msgs.get(i).map(normalise), want.get(i).map(normalise));
            if g != w {
                let short = |v: &Option<Value>| -> String {
                    v.as_ref().map_or("<none>".into(), |v| {
                        json::write(v).chars().take(400).collect()
                    })
                };
                return Err(format!(
                    "{name}: client {client} message {i}\n  rust: {}\n  js:   {}",
                    short(&g),
                    short(&w)
                ));
            }
        }
    }

    let js_final = formats::read(
        &fs::read(d.join(format!("{name}.final"))).unwrap(),
        fmt,
        None,
    )
    .unwrap();
    let (a, b) = (
        describe(&roundtrip(&joint.doc, &file_name)),
        describe(&js_final),
    );
    if a != b {
        let at = a.iter().zip(&b).position(|(x, y)| x != y);
        return Err(format!(
            "{name}: final document differs at part {at:?}\n  rust: {:?}\n  js:   {:?}",
            at.map(|i| a[i].chars().take(300).collect::<String>()),
            at.map(|i| b[i].chars().take(300).collect::<String>())
        ));
    }
    Ok(())
}

#[test]
fn sessions_match_the_legacy_server() {
    let mut failures = Vec::new();
    for name in ["basic_ans", "password", "existing_ans", "animation"] {
        if let Err(e) = run_scenario(name) {
            failures.push(e);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
