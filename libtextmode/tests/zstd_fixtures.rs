//! The zstd decoder against real frames produced by node's zstd (levels 1, 3, 9 and 19, with and
//! without content checksums) for text, JSON, runs, random and skewed data up to 300 KB.

use libtextmode::zstd;
use std::fs;
use std::path::Path;

#[test]
fn decodes_every_fixture_exactly() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/zstd");
    let mut names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "zst"))
        .collect();
    names.sort();
    assert!(names.len() >= 50, "fixtures missing");
    let mut failures = Vec::new();
    for p in &names {
        let stem = p.file_name().unwrap().to_string_lossy().to_string();
        let base = stem.split('.').next().unwrap();
        let expected = fs::read(dir.join(format!("{base}.raw"))).unwrap();
        match zstd::decompress(&fs::read(p).unwrap(), 1 << 28) {
            Ok(got) if got == expected => {}
            Ok(got) => {
                let at = got.iter().zip(&expected).position(|(a, b)| a != b);
                failures.push(format!(
                    "{stem}: output differs (len {} vs {}, first diff {at:?})",
                    got.len(),
                    expected.len()
                ));
            }
            Err(e) => failures.push(format!("{stem}: {e}")),
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} failed:\n  {}",
        failures.len(),
        names.len(),
        failures.join("\n  ")
    );
}

#[test]
fn truncated_and_corrupt_frames_are_errors_not_panics() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/zstd");
    let z = fs::read(dir.join("text_20k.l3.zst")).unwrap();
    for cut in [5, 9, 20, z.len() / 2, z.len() - 1] {
        assert!(
            zstd::decompress(&z[..cut], 1 << 26).is_err(),
            "cut at {cut}"
        );
    }
    // flip bytes throughout: must never panic (an Ok with different data is acceptable)
    for i in (10..z.len()).step_by(7) {
        let mut bad = z.clone();
        bad[i] ^= 0x5a;
        let _ = zstd::decompress(&bad, 1 << 26);
    }
    assert!(
        zstd::decompress(&fs::read(dir.join("rle_run.l3.zst")).unwrap(), 100).is_err(),
        "output limit enforced"
    );
}
