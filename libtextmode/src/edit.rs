//! Canvas editing operations: flips, rotation, row/column insertion and deletion, scrolling,
//! resizing, block extraction and the compact wire format used when collaborating.

use crate::document::{Block, Blocks, Document, BLANK};
use crate::json::Value;
use crate::palette::Rgb;

/// Mirror a CP437 glyph left/right (box drawing, brackets, half blocks...).
pub fn flip_code_x(code: u8) -> u8 {
    match code {
        40 => 41,
        41 => 40,
        47 => 92,
        60 => 62,
        62 => 60,
        91 => 93,
        92 => 47,
        93 => 91,
        123 => 125,
        125 => 123,
        169 => 170,
        170 => 169,
        174 => 175,
        175 => 174,
        180 => 195,
        181 => 198,
        182 => 199,
        183 => 214,
        185 => 204,
        187 => 201,
        188 => 200,
        189 => 211,
        195 => 180,
        198 => 181,
        190 => 212,
        191 => 218,
        192 => 217,
        199 => 182,
        200 => 188,
        201 => 187,
        204 => 185,
        211 => 189,
        214 => 183,
        212 => 190,
        217 => 192,
        218 => 191,
        221 => 222,
        222 => 221,
        242 => 243,
        243 => 242,
        c => c,
    }
}

/// Mirror a CP437 glyph top/bottom.
pub fn flip_code_y(code: u8) -> u8 {
    match code {
        183 => 189,
        184 => 190,
        187 => 188,
        188 => 187,
        189 => 183,
        190 => 184,
        191 => 217,
        192 => 218,
        193 => 194,
        194 => 193,
        200 => 201,
        201 => 200,
        202 => 203,
        203 => 202,
        207 => 209,
        208 => 210,
        209 => 207,
        210 => 208,
        211 => 214,
        212 => 213,
        213 => 212,
        214 => 211,
        217 => 191,
        218 => 192,
        220 => 223,
        223 => 220,
        c => c,
    }
}

fn rotate_code(code: u8) -> u8 {
    match code {
        220 => 221,
        221 => 223,
        222 => 220,
        187 => 188,
        223 => 222,
        c => c,
    }
}

pub fn flip_x(blocks: &mut Blocks) {
    let (cols, rows) = (blocks.columns, blocks.rows);
    let mut out = blocks.data.clone();
    for y in 0..rows {
        for x in 0..cols {
            let mut b = blocks.data[y * cols + x];
            b.code = flip_code_x(b.code);
            out[y * cols + cols - 1 - x] = b;
        }
    }
    blocks.data = out;
}

pub fn flip_y(blocks: &mut Blocks) {
    let (cols, rows) = (blocks.columns, blocks.rows);
    let mut out = blocks.data.clone();
    for y in 0..rows {
        for x in 0..cols {
            let mut b = blocks.data[y * cols + x];
            b.code = flip_code_y(b.code);
            out[(rows - 1 - y) * cols + x] = b;
        }
    }
    blocks.data = out;
}

/// Rotate a quarter turn.
pub fn rotate(blocks: &mut Blocks) {
    let (new_columns, new_rows) = (blocks.rows, blocks.columns);
    let mut out = Vec::with_capacity(blocks.data.len());
    for y in 0..new_rows {
        for x in 0..new_columns {
            let mut b = blocks.data[(new_columns - 1 - x) * blocks.columns + y];
            b.code = rotate_code(b.code);
            out.push(b);
        }
    }
    blocks.data = out;
    blocks.columns = new_columns;
    blocks.rows = new_rows;
}

/// Copy a rectangle out of the canvas (coordinates are clamped to the canvas).
pub fn get_blocks(doc: &Document, sx: usize, sy: usize, dx: usize, dy: usize) -> Blocks {
    let dx = dx.min(doc.columns.saturating_sub(1));
    let dy = dy.min(doc.rows.saturating_sub(1));
    let (columns, rows) = ((dx + 1).saturating_sub(sx), (dy + 1).saturating_sub(sy));
    let mut data = Vec::with_capacity(columns * rows);
    for y in sy..sy + rows {
        for x in sx..sx + columns {
            data.push(doc.data.get(y * doc.columns + x).copied().unwrap_or(BLANK));
        }
    }
    Blocks {
        columns,
        rows,
        data,
    }
}

pub fn get_all_blocks(doc: &Document) -> Blocks {
    get_blocks(
        doc,
        0,
        0,
        doc.columns.saturating_sub(1),
        doc.rows.saturating_sub(1),
    )
}

/// Insert a row at `y`, pushing the rest down; the row that falls off the bottom is returned.
pub fn insert_row(doc: &mut Document, y: usize, blocks: Option<&[Block]>) -> Vec<Block> {
    let (cols, rows) = (doc.columns, doc.rows);
    if y >= rows {
        return Vec::new();
    }
    let removed = doc.data[(rows - 1) * cols..rows * cols].to_vec();
    for row in (y + 1..rows).rev() {
        doc.data
            .copy_within((row - 1) * cols..row * cols, row * cols);
    }
    for x in 0..cols {
        doc.data[y * cols + x] = blocks.and_then(|b| b.get(x)).copied().unwrap_or(BLANK);
    }
    removed
}

/// Delete row `y`, pulling the rest up; the deleted row is returned.
pub fn delete_row(doc: &mut Document, y: usize, blocks: Option<&[Block]>) -> Vec<Block> {
    let (cols, rows) = (doc.columns, doc.rows);
    if y >= rows {
        return Vec::new();
    }
    let removed = doc.data[y * cols..(y + 1) * cols].to_vec();
    for row in y..rows - 1 {
        doc.data
            .copy_within((row + 1) * cols..(row + 2) * cols, row * cols);
    }
    for x in 0..cols {
        doc.data[(rows - 1) * cols + x] = blocks.and_then(|b| b.get(x)).copied().unwrap_or(BLANK);
    }
    removed
}

pub fn insert_column(doc: &mut Document, x: usize, blocks: Option<&[Block]>) -> Vec<Block> {
    let (cols, rows) = (doc.columns, doc.rows);
    if x >= cols {
        return Vec::new();
    }
    let removed: Vec<Block> = (0..rows).map(|y| doc.data[y * cols + cols - 1]).collect();
    for y in 0..rows {
        for cx in (x + 1..cols).rev() {
            doc.data[y * cols + cx] = doc.data[y * cols + cx - 1];
        }
        doc.data[y * cols + x] = blocks.and_then(|b| b.get(y)).copied().unwrap_or(BLANK);
    }
    removed
}

pub fn delete_column(doc: &mut Document, x: usize, blocks: Option<&[Block]>) -> Vec<Block> {
    let (cols, rows) = (doc.columns, doc.rows);
    if x >= cols {
        return Vec::new();
    }
    let removed: Vec<Block> = (0..rows).map(|y| doc.data[y * cols + x]).collect();
    for y in 0..rows {
        for cx in x..cols - 1 {
            doc.data[y * cols + cx] = doc.data[y * cols + cx + 1];
        }
        doc.data[y * cols + cols - 1] = blocks.and_then(|b| b.get(y)).copied().unwrap_or(BLANK);
    }
    removed
}

/// Scroll the whole canvas up one row; the top row wraps to the bottom.
pub fn scroll_canvas_up(doc: &mut Document) {
    if doc.rows > 0 {
        let cols = doc.columns;
        doc.data[..doc.rows * cols].rotate_left(cols);
    }
}

/// Scroll down one row; the bottom row wraps to the top. (The legacy version also wrote a stray
/// extra row past the end of the canvas.)
pub fn scroll_canvas_down(doc: &mut Document) {
    if doc.rows > 0 {
        let cols = doc.columns;
        doc.data[..doc.rows * cols].rotate_right(cols);
    }
}

pub fn scroll_canvas_left(doc: &mut Document) {
    let cols = doc.columns;
    if cols > 0 {
        for row in doc.data.chunks_mut(cols).take(doc.rows) {
            row.rotate_left(1);
        }
    }
}

pub fn scroll_canvas_right(doc: &mut Document) {
    let cols = doc.columns;
    if cols > 0 {
        for row in doc.data.chunks_mut(cols).take(doc.rows) {
            row.rotate_right(1);
        }
    }
}

/// Resize the canvas, keeping the overlapping area at the top left.
pub fn resize_canvas(doc: &mut Document, columns: usize, rows: usize) {
    let mut data = vec![BLANK; columns * rows];
    for y in 0..doc.rows.min(rows) {
        for x in 0..doc.columns.min(columns) {
            data[y * columns + x] = doc.data[y * doc.columns + x];
        }
    }
    doc.data = data;
    doc.columns = columns;
    doc.rows = rows;
    if doc.layers.len() == 1 {
        doc.layers[0].data = doc.data.iter().map(|b| Some(*b)).collect();
    }
}

// ---- compact wire format (collaboration protocol) ----

fn has_ext(b: &Block) -> bool {
    b.fg_rgb.is_some() || b.bg_rgb.is_some() || b.fg_idx.is_some() || b.bg_idx.is_some()
}

fn rgb_json(c: Option<Rgb>) -> Value {
    c.map_or(Value::Null, |c| {
        Value::Obj(vec![
            ("r".into(), Value::Num(c.r.into())),
            ("g".into(), Value::Num(c.g.into())),
            ("b".into(), Value::Num(c.b.into())),
        ])
    })
}

/// Run-length encode cells into the `{code, fg, bg, ext}` JSON the legacy protocol sends.
pub fn compress_cells(data: &[Block]) -> Value {
    let (mut code, mut fg, mut bg, mut ext) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let pair = |v: u8, r: usize| Value::Arr(vec![Value::Num(v.into()), Value::Num(r as f64)]);
    let (mut code_rep, mut fg_rep, mut bg_rep) = (0usize, 0usize, 0usize);
    for (i, b) in data.iter().enumerate() {
        if has_ext(b) {
            ext.push(Value::Arr(vec![
                Value::Num(i as f64),
                rgb_json(b.fg_rgb),
                rgb_json(b.bg_rgb),
                b.fg_idx.map_or(Value::Null, |v| Value::Num(v.into())),
                b.bg_idx.map_or(Value::Null, |v| Value::Num(v.into())),
            ]));
        }
        match data.get(i + 1) {
            None => {
                code.push(pair(b.code, code_rep));
                fg.push(pair(b.fg, fg_rep));
                bg.push(pair(b.bg, bg_rep));
            }
            Some(next) => {
                for (cur, nxt, list, rep) in [
                    (b.code, next.code, &mut code, &mut code_rep),
                    (b.fg, next.fg, &mut fg, &mut fg_rep),
                    (b.bg, next.bg, &mut bg, &mut bg_rep),
                ] {
                    if cur != nxt {
                        list.push(pair(cur, *rep));
                        *rep = 0;
                    } else {
                        *rep += 1;
                    }
                }
            }
        }
    }
    Value::Obj(vec![
        ("code".into(), Value::Arr(code)),
        ("fg".into(), Value::Arr(fg)),
        ("bg".into(), Value::Arr(bg)),
        ("ext".into(), Value::Arr(ext)),
    ])
}

/// Inverse of [`compress_cells`]. Returns `None` for malformed input.
pub fn uncompress_cells(v: &Value) -> Option<Vec<Block>> {
    let expand = |key: &str| -> Option<Vec<u8>> {
        let mut out = Vec::new();
        for pair in v.get(key)?.as_array()? {
            let p = pair.as_array()?;
            let value = p.first()?.as_f64()? as u8;
            let repeat = p.get(1)?.as_f64()? as usize;
            if out.len() + repeat + 1 > 1 << 24 {
                return None;
            }
            out.extend(std::iter::repeat_n(value, repeat + 1));
        }
        Some(out)
    };
    let (codes, fgs, bgs) = (expand("code")?, expand("fg")?, expand("bg")?);
    let mut data: Vec<Block> = codes
        .iter()
        .enumerate()
        .map(|(i, &code)| Block {
            code,
            fg: fgs.get(i).copied().unwrap_or(7),
            bg: bgs.get(i).copied().unwrap_or(0),
            ..BLANK
        })
        .collect();
    if let Some(ext) = v.get("ext").and_then(Value::as_array) {
        for e in ext {
            let e = e.as_array()?;
            let i = e.first()?.as_f64()? as usize;
            if let Some(b) = data.get_mut(i) {
                let rgb = |x: Option<&Value>| {
                    x.filter(|x| matches!(x, Value::Obj(_))).map(|x| {
                        let c = |k: &str| x.get(k).and_then(Value::as_f64).unwrap_or(0.0) as u8;
                        Rgb {
                            r: c("r"),
                            g: c("g"),
                            b: c("b"),
                        }
                    })
                };
                b.fg_rgb = rgb(e.get(1));
                b.bg_rgb = rgb(e.get(2));
                b.fg_idx = e.get(3).and_then(Value::as_f64).map(|n| n as u32);
                b.bg_idx = e.get(4).and_then(Value::as_f64).map(|n| n as u32);
            }
        }
    }
    Some(data)
}
