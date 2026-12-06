//! Compares layers, `.mob` files and the editing operations with the legacy JavaScript.
//!
//! `tests/docs/*.mob` + `.expected` are files written by the JS `.mob` encoder and the dump of what
//! the JS reader makes of them. `tests/docs/ops.txt` holds one block of input/output per edit
//! operation. Everything is produced by `tools/gen_doc_oracle.js`.

use libtextmode::document::{Block, Blocks, Document, PaletteKind};
use libtextmode::edit;
use libtextmode::json;
use libtextmode::layers::Layer;
use libtextmode::mob;
use libtextmode::palette::Rgb;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

fn docs_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/docs")
}

fn cell(b: &Option<Block>) -> String {
    let Some(b) = b else { return "-".into() };
    let mut s = format!("{},{},{}", b.code, b.fg, b.bg);
    if let Some(c) = b.fg_rgb {
        write!(s, ",F{}.{}.{}", c.r, c.g, c.b).unwrap();
    }
    if let Some(c) = b.bg_rgb {
        write!(s, ",B{}.{}.{}", c.r, c.g, c.b).unwrap();
    }
    if let Some(i) = b.fg_idx {
        write!(s, ",f{i}").unwrap();
    }
    if let Some(i) = b.bg_idx {
        write!(s, ",b{i}").unwrap();
    }
    s
}

fn cells(it: impl Iterator<Item = Option<Block>>) -> String {
    it.map(|b| cell(&b)).collect::<Vec<_>>().join(" ")
}

fn js(s: &str) -> String {
    json::write(&json::Value::Str(s.to_string()))
}

fn layer_lines(out: &mut String, layers: &[Layer]) {
    writeln!(out, "layers {}", layers.len()).unwrap();
    for l in layers {
        writeln!(
            out,
            "layer {} {} {} {} {} {} {}",
            js(&l.name),
            u8::from(l.visible),
            u8::from(l.locked),
            l.opacity,
            js(&l.blend_mode),
            l.offset_x,
            l.offset_y
        )
        .unwrap();
        writeln!(out, "cells {}", cells(l.data.iter().copied())).unwrap();
    }
}

fn dump_mob(d: &Document) -> String {
    let pal = match (&d.custom_palette, d.palette) {
        (Some(p), _) => format!(
            "custom {}",
            p.iter()
                .map(|c: &Rgb| format!("{}.{}.{}", c.r, c.g, c.b))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        (None, PaletteKind::C64) => "c64".into(),
        (None, PaletteKind::Ega) => "ega".into(),
    };
    let mut o = String::new();
    writeln!(o, "columns {}\nrows {}", d.columns, d.rows).unwrap();
    for (k, v) in [
        ("title", &d.title),
        ("author", &d.author),
        ("group", &d.group),
        ("date", &d.date),
        ("comments", &d.comments),
        ("font", &d.font_name),
    ] {
        writeln!(o, "{k} {}", js(v)).unwrap();
    }
    writeln!(
        o,
        "flags {} {} {}",
        u8::from(d.use_9px_font),
        u8::from(d.ice_colors),
        u8::from(d.extended_colors == Some(true))
    )
    .unwrap();
    writeln!(o, "palette {pal}").unwrap();
    layer_lines(&mut o, &d.layers);
    writeln!(o, "flat {}", cells(d.data.iter().map(|b| Some(*b)))).unwrap();
    match &d.animation {
        None => writeln!(o, "animation none").unwrap(),
        Some(a) => {
            writeln!(o, "animation {} {}", a.fps, a.frames.len()).unwrap();
            for (i, f) in a.frames.iter().enumerate() {
                let sb = f
                    .scene_break
                    .as_ref()
                    .map_or("undefined".to_string(), json::write);
                writeln!(o, "frame {i} {} {} {sb}", f.delay_ms, js(&f.reveal)).unwrap();
                layer_lines(&mut o, &f.layers);
            }
        }
    }
    o
}

#[test]
fn mob_files_match_the_legacy_reader() {
    let mut files: Vec<PathBuf> = fs::read_dir(docs_dir())
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "mob"))
        .collect();
    files.sort();
    assert!(files.len() > 25, "docs corpus missing: {}", files.len());
    let mut failures = Vec::new();
    for path in &files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let expected = fs::read_to_string(docs_dir().join(format!("{name}.expected"))).unwrap();
        let bytes = fs::read(path).unwrap();
        let actual = match mob::parse(&bytes) {
            Ok(d) => dump_mob(&d),
            Err(_) => "error\n".to_string(),
        };
        // Error messages come from zlib / JSON.parse and differ between runtimes: only compare "an error".
        let expected = if expected.starts_with("error") {
            "error\n".to_string()
        } else {
            expected
        };
        if actual != expected {
            let at = actual
                .lines()
                .zip(expected.lines())
                .position(|(a, e)| a != e);
            failures.push(format!(
                "{name}: first difference at line {:?}",
                at.map(|n| n + 1)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} mismatches:\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
}

#[test]
fn mob_round_trips_through_the_rust_writer() {
    for name in [
        "basic",
        "blend_multiply_0p5_ext",
        "animation",
        "hidden_locked_offset",
        "palette_custom",
        "flags",
    ] {
        let bytes = fs::read(docs_dir().join(format!("{name}.mob"))).unwrap();
        let doc = mob::parse(&bytes).unwrap();
        let again = mob::parse(&mob::encode(&doc)).unwrap();
        assert_eq!(dump_mob(&doc), dump_mob(&again), "{name}");
    }
}

fn parse_cell(s: &str) -> Block {
    let mut it = s.split(',');
    let mut n = || it.next().unwrap().parse::<u8>().unwrap();
    let (code, fg, bg) = (n(), n(), n());
    let mut b = Block {
        code,
        fg,
        bg,
        ..Document::new(1, 1).data[0]
    };
    let rgb = |t: &str| {
        let v: Vec<u8> = t.split('.').map(|x| x.parse().unwrap()).collect();
        Rgb {
            r: v[0],
            g: v[1],
            b: v[2],
        }
    };
    for extra in it {
        let (tag, rest) = extra.split_at(1);
        match tag {
            "F" => b.fg_rgb = Some(rgb(rest)),
            "B" => b.bg_rgb = Some(rgb(rest)),
            "f" => b.fg_idx = Some(rest.parse().unwrap()),
            "b" => b.bg_idx = Some(rest.parse().unwrap()),
            _ => panic!("bad cell {s}"),
        }
    }
    b
}

fn parse_blocks(line: &str, cells_line: &str) -> Blocks {
    let mut it = line.split_whitespace().map(|n| n.parse::<usize>().unwrap());
    let (columns, rows) = (it.next().unwrap(), it.next().unwrap());
    let data: Vec<Block> = cells_line.split_whitespace().map(parse_cell).collect();
    assert_eq!(data.len(), columns * rows);
    Blocks {
        columns,
        rows,
        data,
    }
}

fn doc_from(b: &Blocks) -> Document {
    let mut d = Document::new(b.columns, b.rows);
    d.data = b.data.clone();
    d
}

fn blocks_text(columns: usize, rows: usize, data: &[Block]) -> String {
    format!("{columns} {rows}\n{}", cells(data.iter().map(|b| Some(*b))))
}

#[test]
#[allow(clippy::needless_late_init)]
fn edit_operations_match_the_legacy_javascript() {
    let text = fs::read_to_string(docs_dir().join("ops.txt")).unwrap();
    let mut failures = Vec::new();
    let mut count = 0;
    for case in text.split("end\n").filter(|c| !c.trim().is_empty()) {
        let lines: Vec<&str> = case.lines().collect();
        let header: Vec<&str> = lines[0]
            .strip_prefix("case ")
            .unwrap()
            .split_whitespace()
            .collect();
        let (name, args) = (header[0], &header[1..]);
        let input = parse_blocks(lines[1].strip_prefix("in ").unwrap(), lines[2]);
        let mut removed: Option<Vec<Block>> = None;
        let mut expected_removed: Option<String> = None;
        let mut expected_out: Option<String> = None;
        let mut wire: Option<String> = None;
        let mut repl_cells: Option<Vec<Block>> = None;
        let mut i = 3;
        while i < lines.len() {
            if let Some(h) = lines[i].strip_prefix("out ") {
                expected_out = Some(format!("{h}\n{}", lines[i + 1]));
                i += 2;
            } else if let Some(r) = lines[i].strip_prefix("removed ") {
                expected_removed = Some(r.to_string());
                i += 1;
            } else if let Some(r) = lines[i].strip_prefix("repl ") {
                repl_cells = Some(r.split_whitespace().map(parse_cell).collect());
                i += 1;
            } else if let Some(w) = lines[i].strip_prefix("wire ") {
                wire = Some(w.to_string());
                i += 1;
            } else {
                i += 1;
            }
        }
        let num = |k: usize| args[k].parse::<usize>().unwrap();
        let label = format!("{name} {}", args.join(" "));
        let mut d = doc_from(&input);
        let result: (usize, usize, Vec<Block>);
        match name {
            "flip_x" | "flip_y" | "rotate" => {
                let mut b = input.clone();
                match name {
                    "flip_x" => edit::flip_x(&mut b),
                    "flip_y" => edit::flip_y(&mut b),
                    _ => edit::rotate(&mut b),
                }
                result = (b.columns, b.rows, b.data);
            }
            "get_blocks" => {
                let b = edit::get_blocks(&d, num(0), num(1), num(2), num(3));
                result = (b.columns, b.rows, b.data);
            }
            "compress" => {
                let got = json::write(&edit::compress_cells(&input.data));
                if Some(&got) != wire.as_ref() {
                    failures.push(format!("{label}: wire format differs"));
                }
                let back = edit::uncompress_cells(&json::parse(&got).unwrap()).unwrap();
                if back != input.data {
                    failures.push(format!("{label}: does not round-trip"));
                }
                count += 1;
                continue;
            }
            _ => {
                let base = name.trim_end_matches("_blocks");
                let arg0 = if args.is_empty() { 0 } else { num(0) };
                match base {
                    "insert_row" | "delete_row" | "insert_column" | "delete_column" => {
                        let f = match base {
                            "insert_row" => edit::insert_row,
                            "delete_row" => edit::delete_row,
                            "insert_column" => edit::insert_column,
                            _ => edit::delete_column,
                        };
                        removed = Some(f(&mut d, arg0, repl_cells.as_deref()));
                    }
                    "scroll_up" => edit::scroll_canvas_up(&mut d),
                    "scroll_down" => edit::scroll_canvas_down(&mut d),
                    "scroll_left" => edit::scroll_canvas_left(&mut d),
                    "scroll_right" => edit::scroll_canvas_right(&mut d),
                    "resize" => edit::resize_canvas(&mut d, num(0), num(1)),
                    other => panic!("unknown op {other}"),
                }
                result = (d.columns, d.rows, d.data.clone());
            }
        }
        count += 1;
        let (c, r, data) = result;
        let actual = blocks_text(c, r, &data);
        if Some(&actual) != expected_out.as_ref() {
            failures.push(format!("{label}: output differs"));
        }
        if let (Some(rem), Some(exp)) = (removed, expected_removed) {
            if cells(rem.iter().map(|b| Some(*b))) != exp {
                failures.push(format!("{label}: removed cells differ"));
            }
        }
    }
    assert!(count >= 35, "only {count} cases ran");
    assert!(
        failures.is_empty(),
        "{} mismatches:\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
}
