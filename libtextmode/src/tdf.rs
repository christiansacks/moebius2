//! TheDraw fonts (`.tdf`): parsing, font index and conversion of a glyph into cells.

use crate::document::Block;
use crate::palette::Rgb;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 20] = b"\x13TheDraw FONTS file\x1a";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TdfCell {
    pub code: u8,
    pub fg: u8,
    pub bg: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TdfFont {
    pub name: String,
    /// 0 = outline, 1 = block, 2 = colour.
    pub kind: u8,
    pub spacing: u8,
    pub block_size: u8,
    /// Glyphs keyed by the ASCII code they stand for (33..=126), as rows of cells.
    pub chars: BTreeMap<u8, Vec<Vec<TdfCell>>>,
}

fn parse_font_block(buf: &[u8], offset: usize) -> Option<TdfFont> {
    if offset + 213 > buf.len() || buf[offset] != 0x55 || buf[offset + 1] != 0xAA {
        return None;
    }
    let name_len = usize::from(buf[offset + 4]);
    if name_len > 12 {
        return None;
    }
    // Node's "ascii" decoding drops the high bit of each byte; keep that behaviour.
    let name: String = buf[offset + 5..offset + 5 + name_len]
        .iter()
        .map(|b| b & 0x7f)
        .filter(|b| (0x20..=0x7e).contains(b))
        .map(char::from)
        .collect::<String>()
        .trim()
        .to_string();
    if name.is_empty() {
        return None;
    }
    let (kind, spacing, block_size) = (buf[offset + 21], buf[offset + 22], buf[offset + 23]);
    let table = offset + 25;
    let data = offset + 213;
    let mut chars = BTreeMap::new();
    for i in 0..94usize {
        let char_off = usize::from(u16::from_le_bytes([
            buf[table + i * 2],
            buf[table + i * 2 + 1],
        ]));
        if char_off == 0xffff {
            continue;
        }
        let abs = data + char_off;
        if abs + 2 > buf.len() {
            continue;
        }
        let mut p = abs + 2;
        let mut rows: Vec<Vec<TdfCell>> = Vec::new();
        let mut row: Vec<TdfCell> = Vec::new();
        while p < buf.len() && buf[p] != 0 {
            let ch = buf[p];
            p += 1;
            if ch == 0x0D {
                rows.push(std::mem::take(&mut row));
            } else {
                let (fg, bg) = if kind == 2 {
                    let attr = buf.get(p).copied().unwrap_or(0);
                    p += 1;
                    (attr & 0x0f, (attr >> 4) & 0x0f)
                } else {
                    (7, 0)
                };
                row.push(TdfCell { code: ch, fg, bg });
            }
        }
        if !row.is_empty() {
            rows.push(row);
        }
        if !rows.is_empty() {
            chars.insert(33 + i as u8, rows);
        }
    }
    Some(TdfFont {
        name,
        kind,
        spacing,
        block_size,
        chars,
    })
}

/// Parse every font in a `.tdf` file (empty if the file is not a TDF).
pub fn parse_tdf_file(buf: &[u8]) -> Vec<TdfFont> {
    if buf.len() < 233 || &buf[..20] != MAGIC {
        return Vec::new();
    }
    let mut fonts = Vec::new();
    let mut i = 20;
    while i + 4 < buf.len() {
        if buf[i] == 0x55 && buf[i + 1] == 0xAA && buf[i + 2] == 0x00 && buf[i + 3] == 0xFF {
            if let Some(f) = parse_font_block(buf, i) {
                fonts.push(f);
            }
        }
        i += 1;
    }
    fonts
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexEntry {
    pub name: String,
    pub file: PathBuf,
    pub font_index: usize,
    pub is_dir: bool,
}

/// List sub-folders, then every font found in the `.tdf` files of `dir` (names only).
pub fn build_font_index(dir: &Path) -> Vec<IndexEntry> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut subdirs = Vec::new();
    let mut files = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        if path.is_dir() {
            if !name.starts_with('.') {
                subdirs.push(IndexEntry {
                    name,
                    file: path,
                    font_index: 0,
                    is_dir: true,
                });
            }
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("tdf"))
        {
            files.push(path);
        }
    }
    subdirs.sort_by_key(|e| e.name.to_lowercase());
    files.sort();
    let mut index: Vec<IndexEntry> = Vec::new();
    for file in files {
        if let Ok(buf) = std::fs::read(&file) {
            for (font_index, f) in parse_tdf_file(&buf).into_iter().enumerate() {
                index.push(IndexEntry {
                    name: f.name,
                    file: file.clone(),
                    font_index,
                    is_dir: false,
                });
            }
        }
    }
    index.sort_by_key(|e| e.name.to_lowercase());
    subdirs.extend(index);
    subdirs
}

/// Load one font from an index entry.
pub fn get_font(entry: &IndexEntry) -> Option<TdfFont> {
    let buf = std::fs::read(&entry.file).ok()?;
    parse_tdf_file(&buf).into_iter().nth(entry.font_index)
}

/// A glyph converted to cells; `None` cells are transparent.
#[derive(Debug, Clone, PartialEq)]
pub struct Stamp {
    pub columns: usize,
    pub rows: usize,
    pub data: Vec<Option<Block>>,
}

/// Convert glyph rows into cells. Colour fonts keep their own attributes; for outline and block
/// fonts the caller's colours are used.
pub fn font_char_to_blocks(
    rows: &[Vec<TdfCell>],
    block_size: u8,
    fg: u8,
    bg: u8,
    is_color: bool,
    fg_rgb: Option<Rgb>,
    bg_rgb: Option<Rgb>,
) -> Stamp {
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let height = if block_size != 0 {
        usize::from(block_size)
    } else {
        rows.len()
    };
    let mut data = vec![None; width * height];
    for (r, row) in rows.iter().enumerate().take(height) {
        for (c, cell) in row.iter().enumerate() {
            let mut b = Block {
                code: cell.code,
                fg: if is_color { cell.fg } else { fg },
                bg: if is_color { cell.bg } else { bg },
                fg_rgb: None,
                bg_rgb: None,
                fg_idx: None,
                bg_idx: None,
            };
            if !is_color {
                b.fg_rgb = fg_rgb;
                b.bg_rgb = bg_rgb;
            }
            data[r * width + c] = Some(b);
        }
    }
    Stamp {
        columns: width,
        rows: height,
        data,
    }
}
