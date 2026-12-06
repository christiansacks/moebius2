//! Compares the Rust ANSI parser with output captured from the legacy JavaScript parser.
//!
//! Every `tests/corpus/<name>.ans` has a `<name>.expected` dump produced by
//! `tools/gen_ansi_oracle.js`, and optionally a `<name>.cols` column override.

use libtextmode::ansi::{parse, Block, Document, PaletteKind, ParseOptions};
use std::fmt::Write;
use std::fs;
use std::path::Path;

fn cell(b: &Block) -> String {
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

fn dump(doc: &Document) -> String {
    let mut out = String::new();
    writeln!(out, "columns {}", doc.columns).unwrap();
    writeln!(out, "rows {}", doc.rows).unwrap();
    let pal = if doc.palette == PaletteKind::C64 {
        "c64"
    } else {
        "ega"
    };
    writeln!(out, "palette {pal}").unwrap();
    writeln!(out, "font {}", doc.font_name).unwrap();
    let custom: Vec<String> = doc
        .custom_colors
        .iter()
        .map(|c| format!("{}.{}.{}", c.r, c.g, c.b))
        .collect();
    writeln!(out, "{}", format!("custom {}", custom.join(" ")).trim_end()).unwrap();
    for y in 0..doc.rows {
        let cells: Vec<String> = (0..doc.columns)
            .map(|x| cell(&doc.data[y * doc.columns + x]))
            .collect();
        writeln!(out, "row {y} {}", cells.join(" ")).unwrap();
    }
    out
}

#[test]
fn matches_legacy_javascript_parser_on_the_whole_corpus() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus");
    let mut names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "ans"))
        .collect();
    names.sort();
    assert!(
        names.len() > 40,
        "corpus missing: found {} files",
        names.len()
    );

    let mut failures = Vec::new();
    for path in &names {
        let bytes = fs::read(path).unwrap();
        let expected = fs::read_to_string(path.with_extension("expected")).unwrap();
        let columns = fs::read_to_string(path.with_extension("cols"))
            .ok()
            .map(|s| s.trim().parse::<usize>().unwrap());
        let doc = parse(&bytes, &ParseOptions { columns });
        let actual = dump(&doc);
        if actual != expected {
            let first_diff = actual
                .lines()
                .zip(expected.lines())
                .position(|(a, e)| a != e)
                .map(|n| format!("line {}", n + 1))
                .unwrap_or_else(|| "length".to_string());
            failures.push(format!(
                "{} (first difference: {first_diff})",
                path.file_name().unwrap().to_string_lossy()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} corpus files differ from the JS parser:\n  {}",
        failures.len(),
        names.len(),
        failures.join("\n  ")
    );
}
