//! Compares the Rust ANSI encoder with output captured from the legacy JavaScript encoder.
//!
//! For each corpus file and each variant, `tools/gen_encode_oracle.js` stored the encoded length and
//! an FNV-1a hash (`<name>.enc_<variant>.hash`), plus the full bytes (`.bin`) for smaller files.
//! `<name>.opts` optionally sets metadata (title, comments, C64 background...) before encoding.

use libtextmode::ansi::{parse, Document, ParseOptions};
use libtextmode::ansi_encode::{encode, EncodeOptions};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn read_opts(path: &Path) -> HashMap<String, String> {
    fs::read_to_string(path)
        .map(|text| {
            text.lines()
                .filter_map(|l| l.split_once('='))
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn apply_opts(doc: &mut Document, o: &HashMap<String, String>) {
    if let Some(v) = o.get("title") {
        doc.title = v.clone();
    }
    if let Some(v) = o.get("author") {
        doc.author = v.clone();
    }
    if let Some(v) = o.get("group") {
        doc.group = v.clone();
    }
    if let Some(v) = o.get("comments") {
        doc.comments = v.replace("\\n", "\n");
    }
    if let Some(v) = o.get("ice") {
        doc.ice_colors = v == "1";
    }
    if let Some(v) = o.get("ninepx") {
        doc.use_9px_font = v == "1";
    }
    if let Some(v) = o.get("font") {
        doc.font_name = v.clone();
    }
    if let Some(v) = o.get("c64_background") {
        doc.c64_background = Some(v.parse().unwrap());
    }
}

fn first_diff(a: &[u8], b: &[u8]) -> String {
    match a.iter().zip(b.iter()).position(|(x, y)| x != y) {
        Some(i) => {
            let lo = i.saturating_sub(12);
            format!(
                "byte {i}: rust ...{:?} vs js ...{:?}",
                String::from_utf8_lossy(&a[lo..(i + 12).min(a.len())]),
                String::from_utf8_lossy(&b[lo..(i + 12).min(b.len())])
            )
        }
        None => format!("lengths differ: rust {} vs js {}", a.len(), b.len()),
    }
}

#[test]
fn matches_legacy_javascript_encoder_on_the_whole_corpus() {
    let dir: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus");
    let mut inputs: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "ans"))
        .collect();
    inputs.sort();

    let mut checked = 0;
    let mut failures = Vec::new();
    for path in &inputs {
        let bytes = fs::read(path).unwrap();
        let columns = fs::read_to_string(path.with_extension("cols"))
            .ok()
            .map(|s| s.trim().parse::<usize>().unwrap());
        let opts = read_opts(&path.with_extension("opts"));
        let name = path.file_stem().unwrap().to_string_lossy().to_string();

        for variant in ["def", "nosauce", "utf8", "noext"] {
            let mut doc = parse(&bytes, &ParseOptions { columns });
            apply_opts(&mut doc, &opts);
            let mut options = EncodeOptions {
                date: "20260102".to_string(),
                ..Default::default()
            };
            match variant {
                "nosauce" => options.save_without_sauce = true,
                "utf8" => options.utf8 = true,
                "noext" => doc.extended_colors = Some(false),
                _ => {}
            }
            let actual = encode(&doc, &options);

            let hash_text =
                fs::read_to_string(dir.join(format!("{name}.enc_{variant}.hash"))).unwrap();
            let (len, hash) = hash_text.trim().split_once(' ').unwrap();
            checked += 1;
            let hash_ok = actual.len() == len.parse::<usize>().unwrap()
                && format!("{:016x}", fnv1a64(&actual)) == hash;
            if hash_ok {
                continue;
            }
            let detail = match fs::read(dir.join(format!("{name}.enc_{variant}.bin"))) {
                Ok(expected) => first_diff(&actual, &expected),
                Err(_) => format!(
                    "(no .bin stored) rust length {}, js length {len}",
                    actual.len()
                ),
            };
            failures.push(format!("{name} [{variant}]: {detail}"));
        }
    }
    assert!(
        checked >= 200,
        "encoder corpus missing: only {checked} outputs found"
    );
    assert!(
        failures.is_empty(),
        "{} of {checked} encoder outputs differ from the JS encoder:\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
}
