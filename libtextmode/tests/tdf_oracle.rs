//! Compares the Rust TDF reader, font index and glyph conversion with the legacy JavaScript.
//! Inputs and expected dumps come from `tools/gen_tdf_oracle.js`.

use libtextmode::document::Block;
use libtextmode::json;
use libtextmode::palette::Rgb;
use libtextmode::tdf::{build_font_index, font_char_to_blocks, parse_tdf_file};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tdf")
}

fn cell_text(b: &Option<Block>) -> String {
    let Some(b) = b else { return "-".into() };
    let mut s = format!("{},{},{}", b.code, b.fg, b.bg);
    if let Some(c) = b.fg_rgb {
        write!(s, ",F{}.{}.{}", c.r, c.g, c.b).unwrap();
    }
    if let Some(c) = b.bg_rgb {
        write!(s, ",B{}.{}.{}", c.r, c.g, c.b).unwrap();
    }
    s
}

#[allow(clippy::type_complexity)]
fn dump(bytes: &[u8]) -> String {
    let fonts = parse_tdf_file(bytes);
    if fonts.is_empty() {
        return "none\n".into();
    }
    let mut out = String::new();
    for (i, f) in fonts.iter().enumerate() {
        writeln!(
            out,
            "font {i} {} {} {} {}",
            json::write(&json::Value::Str(f.name.clone())),
            f.kind,
            f.spacing,
            f.block_size
        )
        .unwrap();
        for (code, rows) in &f.chars {
            let text: Vec<String> = rows
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|c| format!("{},{},{}", c.code, c.fg, c.bg))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect();
            writeln!(out, "char {code} {}", text.join(" | ")).unwrap();
            let variants: [(u8, u8, bool, Option<Rgb>, Option<Rgb>); 3] = [
                (9, 3, false, None, None),
                (9, 3, true, None, None),
                (
                    1,
                    2,
                    false,
                    Some(Rgb { r: 1, g: 2, b: 3 }),
                    Some(Rgb { r: 4, g: 5, b: 6 }),
                ),
            ];
            for (fg, bg, color, frgb, brgb) in variants {
                let b = font_char_to_blocks(rows, f.block_size, fg, bg, color, frgb, brgb);
                let tag = format!(
                    "{}{}",
                    if color { "c" } else { "m" },
                    if frgb.is_some() { "r" } else { "" }
                );
                let cells: Vec<String> = b.data.iter().map(cell_text).collect();
                writeln!(
                    out,
                    "blocks {tag} {} {} {}",
                    b.columns,
                    b.rows,
                    cells.join(" ")
                )
                .unwrap();
            }
        }
    }
    out
}

#[test]
fn fonts_match_the_legacy_reader() {
    let mut files: Vec<PathBuf> = fs::read_dir(dir())
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "tdf"))
        .collect();
    files.sort();
    assert!(files.len() >= 15, "tdf corpus missing");
    let mut failures = Vec::new();
    for p in files {
        let expected = fs::read_to_string(format!("{}.expected", p.display())).unwrap();
        let actual = dump(&fs::read(&p).unwrap());
        if actual != expected {
            let at = actual
                .lines()
                .zip(expected.lines())
                .position(|(a, e)| a != e);
            failures.push(format!(
                "{}: first difference at line {:?}",
                p.file_name().unwrap().to_string_lossy(),
                at.map(|n| n + 1)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn font_index_matches_the_legacy_index() {
    let idx = dir().join("index");
    let actual: String = build_font_index(&idx)
        .iter()
        .map(|e| {
            let rel = e
                .file
                .strip_prefix(&idx)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let n = if e.is_dir {
                "-".to_string()
            } else {
                e.font_index.to_string()
            };
            format!(
                "{} {} {rel} {n}\n",
                if e.is_dir { "dir" } else { "font" },
                e.name
            )
        })
        .collect();
    assert_eq!(
        actual,
        fs::read_to_string(dir().join("index.expected")).unwrap()
    );
}
