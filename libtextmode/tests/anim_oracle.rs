//! Compares ANSI-animation detection and stream generation against the legacy JavaScript.
//! Inputs and expected output come from `tools/gen_anim_oracle.js`.

use libtextmode::ansimation;
use libtextmode::document::Block;
use libtextmode::json;
use libtextmode::mob;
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

fn q(s: &str) -> String {
    json::write(&json::Value::Str(s.to_string()))
}

fn dump_detect(bytes: &[u8]) -> String {
    let Some(d) = ansimation::detect(bytes) else {
        return "none\n".into();
    };
    let a = d.animation.as_ref().unwrap();
    let mut o = String::new();
    writeln!(
        o,
        "columns {}\nrows {}\ntitle {}\nauthor {}\nfont {}",
        d.columns,
        d.rows,
        q(&d.title),
        q(&d.author),
        q(&d.font_name)
    )
    .unwrap();
    writeln!(
        o,
        "flags {} {} {}",
        u8::from(d.ice_colors),
        u8::from(d.use_9px_font),
        u8::from(d.extended_colors == Some(true))
    )
    .unwrap();
    writeln!(o, "animation {} {}", a.fps, a.frames.len()).unwrap();
    for (i, f) in a.frames.iter().enumerate() {
        let sb = f
            .scene_break
            .as_ref()
            .map_or("undefined".to_string(), json::write);
        writeln!(
            o,
            "frame {i} {} {} {sb} {}",
            f.delay_ms,
            q(&f.reveal),
            f.layers.len()
        )
        .unwrap();
        for l in &f.layers {
            let cells: Vec<String> = l
                .data
                .iter()
                .map(|c| c.as_ref().map_or("-".into(), cell))
                .collect();
            writeln!(o, "cells {}", cells.join(" ")).unwrap();
        }
    }
    o
}

#[test]
fn detection_matches_the_legacy_reader() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/anim");
    let mut n = 0;
    let mut failures = Vec::new();
    for e in fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if !name.starts_with("detect_") || !name.ends_with(".ans") {
            continue;
        }
        n += 1;
        // JS keeps SAUCE text space-padded; the port trims it (documented difference).
        let expected = fs::read_to_string(dir.join(format!("{name}.expected"))).unwrap();
        let expected = expected
            .lines()
            .map(|l| match l.split_once(' ') {
                Some((k @ ("title" | "author"), v)) => {
                    format!("{k} \"{}\"", v.trim_matches('"').trim_end())
                }
                _ => l.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let actual = dump_detect(&fs::read(&p).unwrap());
        if actual != expected {
            let at = actual
                .lines()
                .zip(expected.lines())
                .position(|(a, e)| a != e);
            failures.push(format!(
                "{name}: first difference at line {:?}",
                at.map(|x| x + 1)
            ));
        }
    }
    assert!(n >= 10);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn streams_match_the_legacy_writer() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/anim");
    let mut n = 0;
    let mut failures = Vec::new();
    for e in fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if !name.ends_with(".mob") {
            continue;
        }
        n += 1;
        let expected = fs::read(dir.join(format!("{name}.expected"))).unwrap();
        let doc = mob::parse(&fs::read(&p).unwrap()).unwrap();
        // Same LCG as the generator's Math.random replacement.
        let mut s: u32 = 123_456_789;
        let mut rng = move || {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(s) / 4_294_967_296.0
        };
        let actual = ansimation::generate_stream_with(&doc, &mut rng).unwrap_or_default();
        if actual != expected {
            let at = actual.iter().zip(&expected).position(|(a, e)| a != e);
            failures.push(format!(
                "{name}: len {} vs {}, first diff {:?}",
                actual.len(),
                expected.len(),
                at
            ));
        }
    }
    assert!(n >= 30);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
