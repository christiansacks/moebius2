//! Compares the Rust `.icy` reader (v0 and v1, with zstd) against the legacy JavaScript reader.
//! Inputs and expected dumps come from `tools/gen_icy_oracle.js`.

use libtextmode::document::Block;
use libtextmode::icy;
use libtextmode::json;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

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

fn dump(bytes: &[u8]) -> String {
    let Ok(d) = icy::parse(bytes) else {
        return "error\n".into();
    };
    let mut o = String::new();
    writeln!(
        o,
        "columns {}\nrows {}\nextended {}\nlayers {}",
        d.columns,
        d.rows,
        u8::from(d.extended_colors == Some(true)),
        d.layers.len()
    )
    .unwrap();
    for l in &d.layers {
        writeln!(
            o,
            "layer {} {} {}",
            json::write(&json::Value::Str(l.name.clone())),
            u8::from(l.visible),
            u8::from(l.locked)
        )
        .unwrap();
        writeln!(
            o,
            "cells {}",
            l.data.iter().map(cell).collect::<Vec<_>>().join(" ")
        )
        .unwrap();
    }
    writeln!(
        o,
        "flat {}",
        d.data
            .iter()
            .map(|b| cell(&Some(*b)))
            .collect::<Vec<_>>()
            .join(" ")
    )
    .unwrap();
    o
}

#[test]
fn icy_files_match_the_legacy_reader() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/icy");
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "icy"))
        .collect();
    files.sort();
    assert!(files.len() >= 20, "icy corpus missing");
    let mut failures = Vec::new();
    for p in &files {
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        let expected = fs::read_to_string(dir.join(format!("{name}.expected"))).unwrap();
        // Error text comes from different runtimes; only compare "it failed".
        let expected = if expected.starts_with("error") {
            "error\n".to_string()
        } else {
            expected
        };
        let actual = dump(&fs::read(p).unwrap());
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
