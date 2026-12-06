//! IcyDraw (`.icy`) reader: a PNG container whose text/`icYD` chunks hold the layers.
//! Supports the v0 (base64 in tEXt/zTXt) and v1 (icYD, optionally zstd) layouts.

use crate::document::{base_document, Block, Document, FormatError, BLANK};
use crate::encodings::unicode_to_cp437;
use crate::layers::{composite_layers, Layer};
use crate::palette::Rgb;
use crate::{zlib, zstd};

const PNG_SIG: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
const MAX_CELLS: usize = 1 << 26;
const MAX_INFLATED: usize = 512 * 1024 * 1024;

fn err(msg: &str) -> FormatError {
    FormatError(msg.to_string())
}

#[derive(Clone, Copy)]
enum Color {
    Palette(u8),
    Extended(u8),
    Rgb(u8, u8, u8),
}

struct RawLayer {
    name: String,
    visible: bool,
    locked: bool,
    width: usize,
    height: usize,
    data: Vec<Option<Block>>,
}

fn u32le(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn i32le(d: &[u8], o: usize) -> Option<i32> {
    u32le(d, o).map(|v| v as i32)
}

fn u16le(d: &[u8], o: usize) -> Option<u16> {
    d.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

/// Walk the PNG chunks (CRCs are not checked, like the legacy reader).
fn chunks(buf: &[u8]) -> Vec<(String, &[u8])> {
    let mut out = Vec::new();
    let mut off = 8;
    while off + 12 <= buf.len() {
        let len = u32::from_be_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]) as usize;
        let kind = String::from_utf8_lossy(&buf[off + 4..off + 8]).to_string();
        let end = (off + 8).saturating_add(len).min(buf.len());
        out.push((kind.clone(), &buf[off + 8..end]));
        off = off.saturating_add(12).saturating_add(len);
        if kind == "IEND" {
            break;
        }
    }
    out
}

fn apply(cell: &mut Block, color: Option<Color>, foreground: bool) {
    match (color, foreground) {
        (Some(Color::Palette(i)), true) => cell.fg = i,
        (Some(Color::Palette(i)), false) => cell.bg = i,
        (Some(Color::Extended(i)), true) => {
            cell.fg = i & 0x0f;
            cell.fg_idx = Some(u32::from(i));
        }
        (Some(Color::Extended(i)), false) => {
            cell.bg = i & 0x0f;
            cell.bg_idx = Some(u32::from(i));
        }
        (Some(Color::Rgb(r, g, b)), true) => cell.fg_rgb = Some(Rgb { r, g, b }),
        (Some(Color::Rgb(r, g, b)), false) => cell.bg_rgb = Some(Rgb { r, g, b }),
        (None, _) => {}
    }
}

/// Characters above 0xFF are Unicode code points; map them back to CP437. (The legacy reader passed
/// a string to the numeric lookup, so every such cell became code 0.)
fn code_from(cp: u32) -> u8 {
    if cp <= 0xFF {
        cp as u8
    } else {
        match unicode_to_cp437(cp) {
            0 => 0x20,
            c => c,
        }
    }
}

fn read_string(d: &[u8], o: usize) -> Option<(String, usize)> {
    let len = u32le(d, o)? as usize;
    let bytes = d.get(o + 4..).map(|r| &r[..len.min(r.len())])?;
    Some((
        String::from_utf8_lossy(bytes).to_string(),
        4usize.saturating_add(len),
    ))
}

fn v1_color(d: &[u8], o: usize) -> (Option<Color>, usize) {
    match d.get(o).copied() {
        Some(t @ 0x01..=0x10) => (Some(Color::Palette(t - 1)), 1),
        Some(0x11) => (Some(Color::Extended(d.get(o + 1).copied().unwrap_or(0))), 2),
        Some(0x12) => {
            let g = |k: usize| d.get(o + k).copied().unwrap_or(0);
            (Some(Color::Rgb(g(1), g(2), g(3))), 4)
        }
        _ => (None, 1),
    }
}

fn parse_v1_layer(d: &[u8]) -> Option<RawLayer> {
    let (name, ns) = read_string(d, 0)?;
    let mut o = ns;
    if d.len() < o + 25 {
        return None;
    }
    o += 1 + 4;
    let flags = u32le(d, o)?;
    o += 4 + 8;
    let (width, height) = (i32le(d, o)?, i32le(d, o + 4)?);
    o += 8;
    let (w, h) = (width.max(0) as usize, height.max(0) as usize);
    let mut data = Vec::new();
    for _ in 0..h {
        for _ in 0..w {
            let cp = u32le(d, o)?;
            o += 4;
            let (fg, n) = v1_color(d, o);
            o += n;
            let (bg, n) = v1_color(d, o);
            o += n + 3;
            if fg.is_none() && bg.is_none() && (cp == 0x20 || cp == 0) {
                data.push(None);
                continue;
            }
            let mut cell = Block {
                code: code_from(cp),
                ..BLANK
            };
            apply(&mut cell, fg, true);
            apply(&mut cell, bg, false);
            data.push(Some(cell));
            if data.len() > MAX_CELLS {
                return None;
            }
        }
    }
    Some(RawLayer {
        name,
        visible: flags & 1 != 0,
        locked: flags & 4 != 0,
        width: w,
        height: h,
        data,
    })
}

fn read_v1(buf: &[u8]) -> Result<Option<(usize, usize, Vec<RawLayer>)>, FormatError> {
    let icyd: Vec<&[u8]> = chunks(buf)
        .into_iter()
        .filter(|(k, _)| k == "icYD")
        .map(|(_, d)| d)
        .collect();
    if icyd.is_empty() {
        return Ok(None);
    }
    let (mut compression, mut columns, mut rows) = (0u8, 80usize, 25usize);
    let mut layers = Vec::new();
    for chunk in icyd {
        if chunk.len() < 7 {
            continue;
        }
        let kw_len = usize::from(u16le(chunk, 1).ok_or_else(|| err("bad icYD chunk"))?);
        let kw_end = (3 + kw_len).min(chunk.len());
        let keyword = String::from_utf8_lossy(&chunk[3..kw_end]).to_string();
        let data_len = u32le(chunk, 3 + kw_len).ok_or_else(|| err("bad icYD chunk"))? as usize;
        let start = (3 + kw_len + 4).min(chunk.len());
        let mut data: Vec<u8> =
            chunk[start..start.saturating_add(data_len).min(chunk.len())].to_vec();
        if keyword == "END" {
            break;
        }
        if keyword != "ICED" && keyword != "SIXEL" && compression == 0x02 {
            data = zstd::decompress(&data, MAX_INFLATED)
                .map_err(|e| FormatError(format!("Invalid .icy data: {e}")))?;
        }
        if keyword == "ICED" {
            if data.len() < 17 {
                continue;
            }
            compression = data[2];
            let w_off = data.len() - 10;
            columns = u32le(&data, w_off).unwrap_or(0) as usize;
            rows = u32le(&data, w_off + 4).unwrap_or(0) as usize;
        } else if keyword == "LAYER" {
            if let Some(l) = parse_v1_layer(&data) {
                layers.push(l);
            }
        }
    }
    Ok(if layers.is_empty() {
        None
    } else {
        Some((columns, rows, layers))
    })
}

// ---- v0 ----

fn base64_decode(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &c in text {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

fn v0_records(buf: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for (kind, data) in chunks(buf) {
        let Some(nul) = data.iter().position(|&b| b == 0) else {
            continue;
        };
        let keyword: String = data[..nul].iter().map(|&b| char::from(b & 0x7f)).collect();
        match kind.as_str() {
            "tEXt" => out.push((keyword, base64_decode(&data[nul + 1..]))),
            "zTXt" => {
                let Some(z) = data.get(nul + 2..) else {
                    continue;
                };
                if let Ok(text) = zlib::decompress(z, MAX_INFLATED) {
                    out.push((keyword, base64_decode(&text)));
                }
            }
            _ => {}
        }
    }
    out
}

fn v0_legacy_color(raw: u32, ext: u8, is_fg: bool) -> Option<Color> {
    if raw == 0x8000_0000 {
        return None;
    }
    let (rgb_flag, ext_flag) = if is_fg { (0x01, 0x04) } else { (0x02, 0x08) };
    Some(if ext & rgb_flag != 0 {
        Color::Rgb((raw >> 16) as u8, (raw >> 8) as u8, raw as u8)
    } else if ext & ext_flag != 0 {
        Color::Extended(raw as u8)
    } else {
        Color::Palette(raw as u8)
    })
}

/// Decode cell records into `cells` starting at row `start_y`; returns the row reached.
fn v0_cells(
    d: &[u8],
    mut o: usize,
    width: usize,
    height: usize,
    start_y: usize,
    cells: &mut [Option<Block>],
) -> usize {
    let mut y = start_y;
    while y < height && o + 2 <= d.len() {
        for x in 0..width {
            let Some(attr_raw) = u16le(d, o) else {
                return y;
            };
            o += 2;
            if attr_raw == 0xC000 {
                break;
            }
            let is_short = attr_raw & 0x4800 != 0;
            if attr_raw & !0x4800 == 0x8000 {
                continue;
            }
            if is_short {
                if o + 4 > d.len() {
                    return y;
                }
                cells[y * width + x] = Some(Block {
                    code: d[o],
                    fg: d[o + 1] & 0x0f,
                    bg: d[o + 2] & 0x0f,
                    ..BLANK
                });
                o += 4;
            } else {
                if o + 14 > d.len() {
                    return y;
                }
                let ch = u32le(d, o).unwrap_or(0);
                let (fg_raw, bg_raw) = (u32le(d, o + 4).unwrap_or(0), u32le(d, o + 8).unwrap_or(0));
                let ext = d[o + 13];
                o += 14;
                let mut cell = Block {
                    code: code_from(ch),
                    ..BLANK
                };
                apply(&mut cell, v0_legacy_color(fg_raw, ext, true), true);
                apply(&mut cell, v0_legacy_color(bg_raw, ext, false), false);
                cells[y * width + x] = Some(cell);
            }
        }
        y += 1;
    }
    y
}

fn parse_v0_layer(d: &[u8]) -> Option<RawLayer> {
    let (name, ns) = read_string(d, 0)?;
    let mut o = ns;
    let role = *d.get(o)?;
    o += 1 + 4 + 1 + 4;
    let flags = u32le(d, o)?;
    o += 4 + 1 + 8;
    let (width, height) = (i32le(d, o)?, i32le(d, o + 4)?);
    o += 8 + 2 + 8;
    if role == 1 || width <= 0 || height <= 0 {
        return None;
    }
    let (w, h) = (width as usize, height as usize);
    if w.checked_mul(h).is_none_or(|n| n > MAX_CELLS) {
        return None;
    }
    let mut cells = vec![None; w * h];
    v0_cells(d, o, w, h, 0, &mut cells);
    Some(RawLayer {
        name,
        visible: flags & 1 != 0,
        locked: flags & 4 != 0,
        width: w,
        height: h,
        data: cells,
    })
}

fn read_v0(buf: &[u8]) -> Option<(usize, usize, Vec<RawLayer>)> {
    let records = v0_records(buf);
    let iced = records
        .iter()
        .find(|(k, d)| k == "ICED" && d.len() >= 17)
        .map(|(_, d)| d)?;
    let version = u16le(iced, 0)?;
    let w_off = if version == 0 {
        iced.len() - 8
    } else {
        iced.len() - 10
    };
    let (columns, rows) = (
        u32le(iced, w_off)? as usize,
        u32le(iced, w_off + 4)? as usize,
    );
    if columns == 0 || rows == 0 || columns > 65535 || rows > 65535 {
        return None;
    }
    let mut layers: Vec<RawLayer> = Vec::new();
    let mut resume: Vec<usize> = Vec::new();
    for (keyword, data) in &records {
        if keyword == "END" {
            break;
        }
        if keyword == "ICED" || keyword == "FONT" || keyword.starts_with("FONT_") {
            continue;
        }
        let cont = keyword
            .strip_prefix("LAYER_")
            .and_then(|r| r.split_once('~'))
            .and_then(|(a, b)| {
                let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
                (all_digits(a) && all_digits(b))
                    .then(|| a.parse::<usize>().ok())
                    .flatten()
            });
        if let Some(idx) = cont {
            if let Some(l) = layers.get_mut(idx) {
                let start = resume.get(idx).copied().unwrap_or(0);
                let (w, h) = (l.width, l.height);
                let next = v0_cells(data, 0, w, h, start, &mut l.data);
                if let Some(r) = resume.get_mut(idx) {
                    *r = next;
                }
            }
            continue;
        }
        if keyword.starts_with("LAYER_") {
            if let Some(l) = parse_v0_layer(data) {
                resume.push(l.height);
                layers.push(l);
            }
        }
    }
    if layers.is_empty() {
        None
    } else {
        Some((columns, rows, layers))
    }
}

pub fn parse(bytes: &[u8]) -> Result<Document, FormatError> {
    if bytes.len() < 8 || bytes[..8] != PNG_SIG {
        return Err(err("not a PNG/ICY file"));
    }
    let (columns, rows, raw) = match read_v1(bytes)? {
        Some(r) => r,
        None => read_v0(bytes).ok_or_else(|| err("no character layers found in .icy file"))?,
    };
    if columns.checked_mul(rows).is_none_or(|n| n > MAX_CELLS) {
        return Err(err("canvas size is too large"));
    }
    let layers: Vec<Layer> = raw
        .into_iter()
        .map(|l| {
            let mut data = vec![None; columns * rows];
            for y in 0..l.height.min(rows) {
                for x in 0..l.width.min(columns) {
                    data[y * columns + x] = l.data.get(y * l.width + x).copied().flatten();
                }
            }
            Layer {
                name: if l.name.is_empty() {
                    "Layer".into()
                } else {
                    l.name
                },
                visible: l.visible,
                locked: l.locked,
                opacity: 1.0,
                blend_mode: "normal".into(),
                offset_x: 0,
                offset_y: 0,
                data,
            }
        })
        .collect();
    let extended = layers.iter().any(|l| {
        l.data.iter().flatten().any(|b| {
            b.fg_rgb.is_some() || b.bg_rgb.is_some() || b.fg_idx.is_some() || b.bg_idx.is_some()
        })
    });
    let data = composite_layers(&layers, columns, rows, extended);
    let mut doc = base_document(None, columns, rows, data);
    doc.layers = layers;
    doc.extended_colors = Some(extended);
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_usual_alphabet() {
        assert_eq!(base64_decode(b"aGVsbG8="), b"hello");
        assert_eq!(base64_decode(b"aGVs\nbG8"), b"hello");
        assert_eq!(base64_decode(b""), b"");
    }

    #[test]
    fn unicode_cells_map_back_to_cp437() {
        assert_eq!(code_from(0x2588), 219);
        assert_eq!(code_from(0x41), 0x41);
        assert_eq!(code_from(0xC4), 0xC4);
        assert_eq!(code_from(0x1F600), 0x20);
    }

    #[test]
    fn rejects_non_png_and_empty_icy() {
        assert!(parse(b"not a png at all").is_err());
        assert!(parse(&PNG_SIG).is_err());
    }
}
