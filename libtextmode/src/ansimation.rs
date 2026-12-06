//! ANSI animations ("ansimation"): frames separated by `ESC[2J`, and the writer that turns an
//! animated document back into a byte stream with a reveal effect per frame.

use crate::ansi;
use crate::ansi_encode::{self, EncodeOptions};
use crate::document::{base_document, split_sauce, Block, Document, BLANK};
use crate::layers::{composite_layers, make_layer, Animation, Frame};

const SEP_2J: [u8; 4] = [0x1b, 0x5b, 0x32, 0x4a];
const CLEAR: [u8; 9] = [27, 91, 52, 48, 109, 27, 91, 50, 74]; // ESC[40m ESC[2J

fn split_on_separator<'a>(data: &'a [u8], sep: &[u8]) -> Vec<&'a [u8]> {
    let mut chunks = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i + sep.len() <= data.len() {
        if &data[i..i + sep.len()] == sep {
            chunks.push(&data[start..i]);
            start = i + sep.len();
            i += sep.len();
        } else {
            i += 1;
        }
    }
    chunks.push(&data[start..]);
    chunks
}

/// If `bytes` holds several `ESC[2J`-separated frames, return them as an animated document
/// (one background layer per frame); otherwise `None`.
pub fn detect(bytes: &[u8]) -> Option<Document> {
    let (sauce, content) = split_sauce(bytes);
    let frames: Vec<Document> = split_on_separator(content, &SEP_2J)
        .into_iter()
        .filter(|c| c.len() >= 50)
        .map(|c| ansi::parse(c, &ansi::ParseOptions::default()))
        .collect();
    if frames.len() < 2 {
        return None;
    }
    let columns = if frames[0].columns == 0 {
        80
    } else {
        frames[0].columns
    };
    let rows = frames
        .iter()
        .map(|f| if f.rows == 0 { 25 } else { f.rows })
        .max()
        .unwrap_or(25);
    let frame_layers: Vec<_> = frames
        .iter()
        .map(|f| {
            let mut bg = make_layer("Background", columns, rows);
            for (i, slot) in bg.data.iter_mut().enumerate() {
                *slot = Some(f.data.get(i).copied().unwrap_or(BLANK));
            }
            vec![bg]
        })
        .collect();
    let data = composite_layers(&frame_layers[0], columns, rows, false);
    let mut doc = base_document(sauce, columns, rows, data);
    doc.extended_colors = Some(false);
    doc.palette = frames[0].palette;
    doc.layers = frame_layers[0].clone();
    doc.animation = Some(Animation {
        fps: 8.0,
        frames: frame_layers
            .into_iter()
            .map(|layers| Frame {
                delay_ms: 0.0,
                reveal: "inchworm".into(),
                scene_break: None,
                layers,
            })
            .collect(),
    });
    Some(doc)
}

fn cursor_move(row: usize, col: usize) -> Vec<u8> {
    format!("\x1b[{row};{col}H").into_bytes()
}

fn cells_equal(a: Option<&Block>, b: Option<&Block>) -> bool {
    let (a, b) = (a.unwrap_or(&BLANK), b.unwrap_or(&BLANK));
    a == b
}

struct Opts {
    ice_colors: bool,
    extended_colors: bool,
    c64_background: Option<u8>,
}

fn encode_cells(data: Vec<Block>, columns: usize, rows: usize, o: &Opts) -> Vec<u8> {
    let mut d = Document::new(columns, rows);
    d.data = data;
    d.ice_colors = o.ice_colors;
    d.extended_colors = Some(o.extended_colors);
    d.c64_background = o.c64_background;
    ansi_encode::encode(
        &d,
        &EncodeOptions {
            save_without_sauce: true,
            ..Default::default()
        },
    )
}

fn diff_frame(prev: &[Block], curr: &[Block], columns: usize, rows: usize, o: &Opts) -> Vec<u8> {
    let mut out = Vec::new();
    for row in 0..rows {
        let base = row * columns;
        let changed: Vec<usize> = (0..columns)
            .filter(|&c| !cells_equal(prev.get(base + c), curr.get(base + c)))
            .collect();
        let (Some(&first), Some(&last)) = (changed.first(), changed.last()) else {
            continue;
        };
        out.extend(cursor_move(row + 1, first + 1));
        out.extend(encode_cells(
            curr[base + first..base + last + 1].to_vec(),
            last - first + 1,
            1,
            o,
        ));
    }
    out
}

fn emit_cells_ordered(data: &[Block], columns: usize, indices: &[usize], o: &Opts) -> Vec<u8> {
    let mut out = CLEAR.to_vec();
    for &i in indices {
        let cell = data[i];
        if cell.code == 32 && cell.bg == 0 && cell.bg_rgb.is_none() && cell.bg_idx.is_none() {
            continue;
        }
        out.extend(cursor_move(i / columns + 1, i % columns + 1));
        out.extend(encode_cells(vec![cell], 1, 1, o));
    }
    out
}

fn frame_stream(
    frame: &Frame,
    columns: usize,
    rows: usize,
    o: &Opts,
    effect: &str,
    rng: &mut dyn FnMut() -> f64,
) -> Vec<u8> {
    let data = composite_layers(&frame.layers, columns, rows, o.extended_colors);
    let row_bytes = |row: usize| {
        encode_cells(
            data[row * columns..(row + 1) * columns].to_vec(),
            columns,
            1,
            o,
        )
    };
    let mut out = Vec::new();
    let emit_rows = |order: Vec<usize>, out: &mut Vec<u8>| {
        out.extend_from_slice(&CLEAR);
        for row in order {
            out.extend(cursor_move(row + 1, 1));
            out.extend(row_bytes(row));
        }
    };
    match effect {
        "instant" => {
            out.extend_from_slice(&[27, 91, 50, 74]);
            out.extend(encode_cells(data.clone(), columns, rows, o));
        }
        "wipe_down" => emit_rows((0..rows).collect(), &mut out),
        "wipe_up" => emit_rows((0..rows).rev().collect(), &mut out),
        "wipe_right" => {
            let idx: Vec<usize> = (0..columns)
                .flat_map(|c| (0..rows).map(move |r| r * columns + c))
                .collect();
            return emit_cells_ordered(&data, columns, &idx, o);
        }
        "wipe_left" => {
            let idx: Vec<usize> = (0..columns)
                .rev()
                .flat_map(|c| (0..rows).map(move |r| r * columns + c))
                .collect();
            return emit_cells_ordered(&data, columns, &idx, o);
        }
        "diagonal" => {
            let mut all: Vec<(usize, usize)> = (0..rows)
                .flat_map(|r| (0..columns).map(move |c| (r * columns + c, r + c)))
                .collect();
            all.sort_by_key(|&(_, k)| k);
            let idx: Vec<usize> = all.into_iter().map(|(i, _)| i).collect();
            return emit_cells_ordered(&data, columns, &idx, o);
        }
        "starburst" => {
            let (cx, cy) = ((columns as f64 - 1.0) / 2.0, (rows as f64 - 1.0) / 2.0);
            let mut all: Vec<(usize, f64)> = (0..rows)
                .flat_map(|r| {
                    (0..columns).map(move |c| {
                        (
                            r * columns + c,
                            (r as f64 - cy).powi(2) + (c as f64 - cx).powi(2),
                        )
                    })
                })
                .collect();
            all.sort_by(|a, b| a.1.total_cmp(&b.1));
            let idx: Vec<usize> = all.into_iter().map(|(i, _)| i).collect();
            return emit_cells_ordered(&data, columns, &idx, o);
        }
        "scramble" => {
            let mut idx: Vec<usize> = (0..rows * columns).collect();
            for i in (1..idx.len()).rev() {
                let j = (rng() * (i as f64 + 1.0)).floor() as usize;
                idx.swap(i, j);
            }
            return emit_cells_ordered(&data, columns, &idx, o);
        }
        "checkerboard" => {
            let (mut even, mut odd) = (Vec::new(), Vec::new());
            for r in 0..rows {
                for c in 0..columns {
                    if (r + c) % 2 == 0 {
                        &mut even
                    } else {
                        &mut odd
                    }
                    .push(r * columns + c);
                }
            }
            even.extend(odd);
            return emit_cells_ordered(&data, columns, &even, o);
        }
        _ => {
            // inchworm: clear, then reveal row by row with ESC[s, newline, ESC[u
            out.extend_from_slice(&CLEAR);
            for row in 0..rows {
                out.extend(cursor_move(row + 1, 1));
                out.extend(row_bytes(row));
                if row + 1 < rows {
                    out.extend_from_slice(&[27, 91, 115, 10, 27, 91, 117]);
                }
            }
        }
    }
    out
}

/// The full byte stream for an animated document. `rng` supplies values in `[0, 1)` for the
/// scramble effect. Returns `None` if the document has no animation frames.
pub fn generate_stream_with(doc: &Document, rng: &mut dyn FnMut() -> f64) -> Option<Vec<u8>> {
    let anim = doc.animation.as_ref().filter(|a| !a.frames.is_empty())?;
    let o = Opts {
        ice_colors: doc.ice_colors,
        extended_colors: doc.extended_colors == Some(true),
        c64_background: doc.c64_background,
    };
    let (columns, rows) = (doc.columns, doc.rows);
    let mut out = Vec::new();
    let mut prev: Option<Vec<Block>> = None;
    for f in &anim.frames {
        let curr = composite_layers(&f.layers, columns, rows, o.extended_colors);
        let is_diff = matches!(f.scene_break, Some(crate::json::Value::Bool(false)));
        match (&prev, is_diff) {
            (Some(p), true) => out.extend(diff_frame(p, &curr, columns, rows, &o)),
            _ => {
                let effect = if f.reveal.is_empty() {
                    "inchworm"
                } else {
                    &f.reveal
                };
                out.extend(frame_stream(f, columns, rows, &o, effect, rng));
            }
        }
        prev = Some(curr);
    }
    Some(out)
}

/// Like [`generate_stream_with`], seeding the scramble effect from the clock.
pub fn generate_stream(doc: &Document) -> Option<Vec<u8>> {
    let mut state = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
        | 1;
    let mut rng = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / (1u64 << 53) as f64
    };
    generate_stream_with(doc, &mut rng)
}
