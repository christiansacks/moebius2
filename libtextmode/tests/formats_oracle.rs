//! Compares the Rust BIN / XBin / Ctrl-A readers and writers with the legacy JavaScript ones.
//!
//! `tests/formats/<name>.<ext>` is a file written by the JS encoder (or hand-built), and
//! `<name>.<ext>.expected` is what the JS reader made of it. Files that come from the ANSI corpus
//! also check the encoder: parsing `corpus/<name>.ans` and encoding must give the same bytes.

use libtextmode::document::{Document, EncodeOptions, FormatError, PaletteKind};
use libtextmode::{ansi, binary_text, ctrla, xbin};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn dump(doc: &Document) -> String {
    let pal = match (&doc.custom_palette, doc.palette) {
        (Some(p), _) => {
            let list: Vec<String> = p
                .iter()
                .map(|c| format!("{}.{}.{}", c.r, c.g, c.b))
                .collect();
            format!("custom {}", list.join(" "))
        }
        (None, PaletteKind::C64) => "c64".to_string(),
        (None, PaletteKind::Ega) => "ega".to_string(),
    };
    let mut out = String::new();
    writeln!(
        out,
        "columns {}\nrows {}\npalette {pal}\nfont {}",
        doc.columns, doc.rows, doc.font_name
    )
    .unwrap();
    writeln!(out, "ice {}", u8::from(doc.ice_colors)).unwrap();
    match doc.font_height {
        Some(h) => writeln!(out, "fheight {h}"),
        None => writeln!(out, "fheight -"),
    }
    .unwrap();
    match &doc.font_bytes {
        Some(f) => writeln!(out, "fontbytes {} {:016x}", f.len(), fnv1a64(f)),
        None => writeln!(out, "fontbytes -"),
    }
    .unwrap();
    for y in 0..doc.rows {
        let cells: Vec<String> = (0..doc.columns)
            .map(|x| {
                let b = &doc.data[y * doc.columns + x];
                format!("{},{},{}", b.code, b.fg, b.bg)
            })
            .collect();
        writeln!(out, "row {y} {}", cells.join(" ")).unwrap();
    }
    out
}

fn read(ext: &str, bytes: &[u8]) -> String {
    let result: Result<Document, FormatError> = match ext {
        "bin" => binary_text::parse(bytes),
        "xb" => xbin::parse(bytes),
        _ => Ok(ctrla::parse(bytes)),
    };
    match result {
        Ok(doc) => dump(&doc),
        Err(e) => format!("error {e}\n"),
    }
}

fn first_diff(a: &str, b: &str) -> String {
    a.lines()
        .zip(b.lines())
        .position(|(x, y)| x != y)
        .map_or("length".to_string(), |n| format!("line {}", n + 1))
}

#[test]
fn readers_and_writers_match_the_legacy_javascript() {
    let dir: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/formats");
    let corpus = dir.join("../corpus");
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .is_some_and(|e| matches!(e.to_str(), Some("bin" | "xb" | "ica")))
        })
        .collect();
    files.sort();
    assert!(files.len() > 100, "formats corpus missing: {}", files.len());

    let (mut failures, mut encoded) = (Vec::new(), 0);
    for path in &files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let ext = path.extension().unwrap().to_str().unwrap();
        let bytes = fs::read(path).unwrap();

        let expected = fs::read_to_string(dir.join(format!("{name}.expected"))).unwrap();
        let actual = read(ext, &bytes);
        if actual != expected {
            failures.push(format!(
                "read {name}: first difference at {}",
                first_diff(&actual, &expected)
            ));
        }

        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        let ans = corpus.join(format!("{stem}.ans"));
        if name.starts_with("h_") || !ans.exists() {
            continue;
        }
        let columns = fs::read_to_string(corpus.join(format!("{stem}.cols")))
            .ok()
            .map(|s| s.trim().parse().unwrap());
        let doc = ansi::parse(&fs::read(&ans).unwrap(), &ansi::ParseOptions { columns });
        let options = EncodeOptions {
            date: "20260102".into(),
            ..Default::default()
        };
        let encoded_bytes = match ext {
            "bin" => binary_text::encode(&doc, &options).unwrap(),
            "xb" => xbin::encode(&doc, &options).unwrap(),
            _ => ctrla::encode(&doc, &options),
        };
        encoded += 1;
        if encoded_bytes != bytes {
            let at = encoded_bytes.iter().zip(&bytes).position(|(a, b)| a != b);
            failures.push(format!(
                "write {name}: rust {} bytes vs js {} bytes, first difference at {at:?}",
                encoded_bytes.len(),
                bytes.len()
            ));
        }
    }
    assert!(encoded > 100, "only {encoded} writer outputs checked");
    assert!(
        failures.is_empty(),
        "{} mismatches:\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
}
