//! XBin (`.xb`): header, optional palette and font, then (optionally RLE-compressed) cells.

use crate::binary_text;
use crate::document::{
    base_document, cells_from_pairs, split_sauce, Block, Document, EncodeOptions, FormatError,
    PaletteKind, BLANK,
};
use crate::palette::Rgb;
use crate::palette_tables::{C64, EGA};
use crate::sauce::{self, RecordKind};

fn err(msg: &str) -> FormatError {
    FormatError(msg.to_string())
}

fn uncompress(bytes: &[u8], count: usize) -> Vec<Block> {
    let mut data: Vec<Block> = Vec::with_capacity(count);
    let get = |i: usize| bytes.get(i).copied().unwrap_or(0);
    let cell = |code: u8, attr: u8| Block {
        code,
        fg: attr & 0xf,
        bg: attr >> 4,
        ..BLANK
    };
    let mut i = 0;
    while i < bytes.len() {
        let value = bytes[i];
        i += 1;
        let run = usize::from(value & 63) + 1;
        match value >> 6 {
            0 => {
                for _ in 0..run {
                    data.push(cell(get(i), get(i + 1)));
                    i += 2;
                }
            }
            1 => {
                let code = get(i);
                i += 1;
                for _ in 0..run {
                    data.push(cell(code, get(i)));
                    i += 1;
                }
            }
            2 => {
                let attr = get(i);
                i += 1;
                for _ in 0..run {
                    data.push(cell(get(i), attr));
                    i += 1;
                }
            }
            _ => {
                let (code, attr) = (get(i), get(i + 1));
                i += 2;
                for _ in 0..run {
                    data.push(cell(code, attr));
                }
            }
        }
        if data.len() > 1 << 24 {
            break; // runaway guard for corrupt input
        }
    }
    data.resize(count, BLANK);
    data.truncate(count);
    data
}

pub fn parse(bytes: &[u8]) -> Result<Document, FormatError> {
    let (sauce, body) = split_sauce(bytes);
    if body.len() < 11 || &body[0..4] != b"XBIN" || body[4] != 0x1A {
        return Err(err(
            "Error whilst attempting to load XBin file: Unexpected header.",
        ));
    }
    let columns = (usize::from(body[6]) << 8) + usize::from(body[5]);
    let rows = (usize::from(body[8]) << 8) + usize::from(body[7]);
    let font_height = if body[9] == 0 { 16 } else { body[9] };
    let flags = body[10];
    let (palette_flag, font_flag, compress_flag) =
        (flags & 1 == 1, flags >> 1 & 1 == 1, flags >> 2 & 1 == 1);
    let ice_colors = flags >> 3 & 1 == 1;
    if flags >> 4 & 1 == 1 {
        return Err(err(
            "Error whilst attempting to load XBin file: Unsupported font size.",
        ));
    }
    let mut i = 11;
    let mut custom_palette = None;
    if palette_flag {
        let pal: Vec<Rgb> = (0..16)
            .map(|n| {
                let at = |k: usize| body.get(11 + n * 3 + k).copied().unwrap_or(0);
                Rgb {
                    r: at(0),
                    g: at(1),
                    b: at(2),
                }
            })
            .collect();
        custom_palette = Some(pal);
        i += 48;
    }
    let mut font_bytes = None;
    if font_flag {
        let end = i + 256 * usize::from(font_height);
        font_bytes = Some(body.get(i..end.min(body.len())).unwrap_or(&[]).to_vec());
        i = end;
    }
    let cells = body.get(i..).unwrap_or(&[]);
    let count = columns * rows;
    let data = if compress_flag {
        uncompress(cells, count)
    } else {
        cells_from_pairs(count, cells)
    };
    let mut doc = base_document(sauce, columns, rows, data);
    doc.ice_colors = ice_colors;
    doc.font_height = Some(font_height);
    doc.palette = PaletteKind::Ega;
    doc.custom_palette = custom_palette;
    if font_flag {
        doc.font_name = "Custom".into();
    }
    doc.font_bytes = font_bytes;
    Ok(doc)
}

pub fn encode(doc: &Document, options: &EncodeOptions) -> Result<Vec<u8>, FormatError> {
    let cells = binary_text::encode_cells(doc)?;
    let mut flags = 1u8; // the legacy writer always stores a palette
    let mut out: Vec<u8> = vec![
        88,
        66,
        73,
        78,
        26,
        (doc.columns & 255) as u8,
        (doc.columns >> 8) as u8,
        (doc.rows & 255) as u8,
        (doc.rows >> 8) as u8,
        doc.font_height.unwrap_or(0),
        0,
    ];
    let table: &[Rgb] = match (&doc.custom_palette, doc.palette) {
        (Some(p), _) => p,
        (None, PaletteKind::C64) => &C64,
        (None, PaletteKind::Ega) => &EGA,
    };
    for c in table {
        out.extend_from_slice(&[c.r, c.g, c.b]);
    }
    if let Some(font) = &doc.font_bytes {
        flags += 1 << 1;
        out.extend_from_slice(font);
    }
    if doc.ice_colors || doc.c64_background.is_some() {
        flags += 1 << 3;
    }
    out[10] = flags;
    out.extend(cells);
    if options.save_without_sauce {
        return Ok(out);
    }
    Ok(sauce::append_record(
        doc,
        out,
        RecordKind::XBin,
        &options.date,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_cell_data_reads_as_blank_cells_instead_of_holes() {
        let mut file = vec![88, 66, 73, 78, 26, 4, 0, 2, 0, 16, 0];
        file.extend_from_slice(&[65, 7, 66, 7, 67, 7]); // 3 of the 8 cells
        let doc = parse(&file).unwrap();
        assert_eq!((doc.columns, doc.rows, doc.data.len()), (4, 2, 8));
        assert_eq!(doc.data[2].code, 67);
        assert_eq!(doc.data[3], BLANK_CELL);
    }

    const BLANK_CELL: Block = BLANK;

    #[test]
    fn round_trips_font_palette_and_ice_flag() {
        let mut doc = parse(&{
            let mut f = vec![88, 66, 73, 78, 26, 2, 0, 1, 0, 8, 1 | 2 | 8];
            f.extend((0..48).map(|i| i as u8));
            f.extend(std::iter::repeat_n(9u8, 256 * 8));
            f.extend_from_slice(&[65, 0x1f, 66, 0x2e]);
            f
        })
        .unwrap();
        assert!(doc.ice_colors);
        doc.title = "t".into();
        let out = encode(
            &doc,
            &EncodeOptions {
                date: "20260102".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let again = parse(&out).unwrap();
        assert_eq!(again.font_bytes, doc.font_bytes);
        assert_eq!(again.custom_palette, doc.custom_palette);
        assert!(again.ice_colors);
        assert_eq!(again.data, doc.data);
        // exactly one SAUCE record: the legacy writer accidentally embedded a second one
        let n = out.windows(7).filter(|w| *w == b"SAUCE00").count();
        assert_eq!(n, 1);
    }
}
