//! The in-memory document shared by every file format.

use crate::palette::Rgb;
use crate::sauce::Sauce;

/// One character cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub code: u8,
    /// Foreground colour index 0-15 in BIN (IBM) order.
    pub fg: u8,
    /// Background colour index 0-15 in BIN (IBM) order.
    pub bg: u8,
    pub fg_rgb: Option<Rgb>,
    pub bg_rgb: Option<Rgb>,
    /// 256-colour palette index when the foreground came from `38;5;N`.
    pub fg_idx: Option<u32>,
    pub bg_idx: Option<u32>,
}

pub const BLANK: Block = Block {
    code: 32,
    fg: 7,
    bg: 0,
    fg_rgb: None,
    bg_rgb: None,
    fg_idx: None,
    bg_idx: None,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteKind {
    Ega,
    C64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub columns: usize,
    pub rows: usize,
    pub data: Vec<Block>,
    pub palette: PaletteKind,
    pub font_name: String,
    /// Distinct extended colours used, in order of first use.
    pub custom_colors: Vec<Rgb>,
    pub sauce: Option<Sauce>,
    /// Font height in pixels when known (XBin); written to the XBin header.
    pub font_height: Option<u8>,
    /// Embedded 256-glyph bitmap font (XBin).
    pub font_bytes: Option<Vec<u8>>,
    /// A custom 16-colour palette (XBin), as stored in the file (6-bit components).
    pub custom_palette: Option<Vec<Rgb>>,
    /// Layers (empty for single-layer formats). The flattened result is always in `data`.
    pub layers: Vec<crate::layers::Layer>,
    pub animation: Option<crate::layers::Animation>,
    /// `CCYYMMDD`, only stored by `.mob` files.
    pub date: String,
    /// Treat extended-colour indexes below 16 as the 16 base colours (xterm order).
    pub xterm_base16: bool,
    pub title: String,
    pub author: String,
    pub group: String,
    /// Comment lines joined with `\n`.
    pub comments: String,
    pub ice_colors: bool,
    pub use_9px_font: bool,
    /// `Some(false)` forces 16-colour output (the "Extended Colors" toggle); otherwise extended
    /// colours are written whenever the document contains any.
    pub extended_colors: Option<bool>,
    /// Commodore 64 background override (replaces every cell's background when set).
    pub c64_background: Option<u8>,
}

/// Options shared by the encoders.
#[derive(Debug, Clone, Default)]
pub struct EncodeOptions {
    /// Return only the art, without the SUB / comments / SAUCE trailer.
    pub save_without_sauce: bool,
    /// UTF-8 text export (ANSI only: uses `ESC[38;5;N` for the 16 colours, LF line endings, no SAUCE).
    pub utf8: bool,
    /// SAUCE date `CCYYMMDD`. Passed in so the writers stay free of clocks and I/O.
    pub date: String,
}

/// Build a document from decoded cells and whatever SAUCE metadata the file carried.
pub(crate) fn base_document(
    sauce: Option<Sauce>,
    columns: usize,
    rows: usize,
    data: Vec<Block>,
) -> Document {
    let font_name = match &sauce {
        Some(s) if !s.font_name.is_empty() => s.font_name.clone(),
        _ => "IBM VGA".to_string(),
    };
    let palette = if font_name == "C64 PETSCII unshifted" || font_name == "C64 PETSCII shifted" {
        PaletteKind::C64
    } else {
        PaletteKind::Ega
    };
    let text = |f: fn(&Sauce) -> &String| sauce.as_ref().map(|s| f(s).clone()).unwrap_or_default();
    Document {
        columns,
        rows,
        data,
        palette,
        font_name,
        custom_colors: Vec::new(),
        title: text(|s| &s.title),
        author: text(|s| &s.author),
        group: text(|s| &s.group),
        comments: sauce
            .as_ref()
            .map(|s| s.comments.join("\n"))
            .unwrap_or_default(),
        ice_colors: sauce.as_ref().is_some_and(|s| s.ice_colors()),
        use_9px_font: sauce.as_ref().is_some_and(|s| s.use_9px_font()),
        extended_colors: None,
        c64_background: None,
        font_height: None,
        font_bytes: None,
        custom_palette: None,
        layers: Vec::new(),
        animation: None,
        xterm_base16: false,
        date: String::new(),
        sauce,
    }
}

/// Reasons a file could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatError(pub String);

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FormatError {}

/// Split off the SAUCE record: returns it plus the file body it describes.
pub(crate) fn split_sauce(bytes: &[u8]) -> (Option<Sauce>, &[u8]) {
    let sauce = crate::sauce::read(bytes);
    let len = match &sauce {
        Some(s) => (s.file_size as usize).min(bytes.len()),
        None => bytes.len(),
    };
    (sauce, &bytes[..len])
}

/// Decode raw `char, attribute` pairs. Cells past the end of the data are blank.
pub(crate) fn cells_from_pairs(count: usize, bytes: &[u8]) -> Vec<Block> {
    (0..count)
        .map(|i| {
            let (Some(&code), Some(&attr)) = (bytes.get(i * 2), bytes.get(i * 2 + 1)) else {
                return BLANK;
            };
            Block {
                code,
                fg: attr & 0xf,
                bg: attr >> 4,
                ..BLANK
            }
        })
        .collect()
}

impl Document {
    /// Whether any cell uses a 256-colour or true-colour value (unless explicitly overridden).
    pub fn has_extended_colors(&self) -> bool {
        self.extended_colors.unwrap_or_else(|| {
            self.data.iter().any(|b| {
                b.fg_rgb.is_some() || b.bg_rgb.is_some() || b.fg_idx.is_some() || b.bg_idx.is_some()
            })
        })
    }

    /// A blank canvas (light grey on black spaces), IBM VGA font, EGA palette.
    pub fn new(columns: usize, rows: usize) -> Document {
        base_document(None, columns, rows, vec![BLANK; columns * rows])
    }
}

/// A rectangle of cells, as used for the clipboard and for transforms.
#[derive(Debug, Clone, PartialEq)]
pub struct Blocks {
    pub columns: usize,
    pub rows: usize,
    pub data: Vec<Block>,
}

fn remove_ice_for_block(b: &Block) -> Block {
    let make = |fg: u8, bg: u8, code: u8| Block {
        code,
        fg,
        bg,
        ..BLANK
    };
    if b.fg == b.bg {
        return make(b.bg, 0, 219);
    }
    match b.code {
        0 | 32 | 255 => return make(b.bg, 0, 219),
        219 => return make(b.fg, 0, 219),
        _ => {}
    }
    if b.fg < 8 {
        let swapped = match b.code {
            176 => Some(178),
            177 => Some(177),
            178 => Some(176),
            220 => Some(223),
            221 => Some(222),
            222 => Some(221),
            223 => Some(220),
            _ => None,
        };
        if let Some(code) = swapped {
            return make(b.bg, b.fg, code);
        }
    }
    make(b.fg, b.bg - 8, b.code)
}

impl Document {
    /// A copy without iCE colours: bright backgrounds become shades or block characters
    /// (legacy `remove_ice_colors`; used by "Remove iCE Colors as New Document").
    pub fn without_ice_colors(&self) -> Document {
        let mut doc = Document::new(self.columns, self.rows);
        doc.palette = self.palette;
        doc.font_name = self.font_name.clone();
        doc.use_9px_font = self.use_9px_font;
        doc.ice_colors = false;
        doc.data = self
            .data
            .iter()
            .map(|b| {
                if b.bg >= 8 {
                    remove_ice_for_block(b)
                } else {
                    *b
                }
            })
            .collect();
        doc
    }
}

#[cfg(test)]
mod ice_tests {
    use super::*;

    #[test]
    fn remove_ice_matches_legacy() {
        let mut doc = Document::new(256, 256);
        let mut i = 0;
        for code in 0..=255u8 {
            for fg in 0..16u8 {
                for bg in 0..16u8 {
                    doc.data[i] = Block {
                        code,
                        fg,
                        bg,
                        ..BLANK
                    };
                    i += 1;
                }
            }
        }
        let out = doc.without_ice_colors();
        let mut h: u64 = 0xcbf29ce484222325;
        for b in &out.data {
            for v in [b.code, b.fg, b.bg] {
                h ^= v as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
        }
        let want = include_str!("../tests/fixtures/remove_ice.hash");
        assert_eq!(format!("{h:016x}"), want.trim());
        assert!(!out.ice_colors);
    }
}
