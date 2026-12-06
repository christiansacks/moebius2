//! Software renderer: draws a document with a bitmap font into an RGBA image.
//!
//! Follows `render_split` / `font.draw` in the legacy code (8 or 9 pixel wide cells, iCE colours,
//! blink on/off frames, C64 background override, true-colour cells).

use crate::ansi::ansi_to_bin_color;
use crate::document::{Block, Document, PaletteKind};
use crate::font_table;
use crate::palette::{convert_ega_to_vga, Rgb};
use crate::palette_tables::{C64, EGA};
use crate::png::Image;

#[derive(Debug, Clone)]
pub struct Font {
    pub width: usize,
    pub height: usize,
    pub use_9px: bool,
    bitmask: Vec<u8>,
}

impl Font {
    /// `bytes` holds 256 glyphs of `height` rows, one byte per row (`.F08` ... `.F19`, XBin fonts).
    pub fn new(bytes: &[u8], use_9px: bool) -> Result<Font, String> {
        if bytes.is_empty() || !bytes.len().is_multiple_of(256) {
            return Err("Error loading font.".into());
        }
        Ok(Font {
            width: if use_9px { 9 } else { 8 },
            height: bytes.len() / 256,
            use_9px,
            bitmask: bytes.to_vec(),
        })
    }

    /// Look a font up by its SAUCE name; unknown names give the default IBM VGA font.
    pub fn named(name: &str, use_9px: bool) -> Font {
        Font::new(
            font_table::lookup(name).unwrap_or_else(font_table::default_font),
            use_9px,
        )
        .expect("built-in fonts are valid")
    }

    /// Font for a document: its embedded XBin font, or the named one.
    pub fn for_document(doc: &Document) -> Font {
        match &doc.font_bytes {
            Some(b) if Font::new(b, doc.use_9px_font).is_ok() => {
                Font::new(b, doc.use_9px_font).unwrap()
            }
            _ => Font::named(&doc.font_name, doc.use_9px_font),
        }
    }

    fn lit(&self, code: u8, x: usize, y: usize) -> bool {
        let row =
            |c: usize| (self.bitmask[usize::from(code) * self.height + y] >> (7 - c)) & 1 == 1;
        if x < 8 {
            row(x)
        } else {
            // The ninth column repeats the eighth for the line-drawing range.
            (0xc0..=0xdf).contains(&code) && row(7)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Bright backgrounds shown as bright backgrounds (iCE colours).
    Ice,
    /// Blinking cells in their "off" phase: bright background folded to dark, glyph visible.
    BlinkOff,
    /// Blinking cells in their "on" phase: glyph hidden, dark background only.
    BlinkOn,
}

/// The 16 display colours (palette converted to 8 bits per channel).
pub fn display_palette(doc: &Document) -> [Rgb; 16] {
    let table: &[Rgb] = match (&doc.custom_palette, doc.palette) {
        (Some(p), _) if p.len() >= 16 => p,
        (_, PaletteKind::C64) => &C64,
        _ => &EGA,
    };
    std::array::from_fn(|i| convert_ega_to_vga(table[i]))
}

fn visible_block(b: &Block, extended: bool, xterm_base16: bool) -> Block {
    let has_rgb = b.fg_rgb.is_some() || b.bg_rgb.is_some();
    if extended || !has_rgb {
        if xterm_base16 && (b.fg_idx.is_some_and(|i| i < 16) || b.bg_idx.is_some_and(|i| i < 16)) {
            let mut o = *b;
            if let Some(i) = b.fg_idx.filter(|i| *i < 16) {
                o.fg = ansi_to_bin_color(i as u8);
                o.fg_idx = None;
                o.fg_rgb = None;
            }
            if let Some(i) = b.bg_idx.filter(|i| *i < 16) {
                o.bg = ansi_to_bin_color(i as u8);
                o.bg_idx = None;
                o.bg_rgb = None;
            }
            return o;
        }
        return *b;
    }
    Block {
        fg_rgb: None,
        bg_rgb: None,
        fg_idx: None,
        bg_idx: None,
        ..*b
    }
}

struct Ctx<'a> {
    font: &'a Font,
    pal: [Rgb; 16],
    c64_background: Option<u8>,
}

impl Ctx<'_> {
    fn fill_bg(&self, img: &mut Image, px: usize, py: usize, color: Rgb) {
        for y in 0..self.font.height {
            for x in 0..self.font.width {
                put(img, px + x, py + y, color);
            }
        }
    }

    fn draw(&self, img: &mut Image, b: &Block, px: usize, py: usize) {
        let bg = match (self.c64_background, b.bg_rgb) {
            (Some(c), _) => self.pal[usize::from(c) & 15],
            (None, Some(c)) => c,
            _ => self.pal[usize::from(b.bg) & 15],
        };
        self.fill_bg(img, px, py, bg);
        let fg = b.fg_rgb.unwrap_or(self.pal[usize::from(b.fg) & 15]);
        for y in 0..self.font.height {
            for x in 0..self.font.width {
                if self.font.lit(b.code, x, y) {
                    put(img, px + x, py + y, fg);
                }
            }
        }
    }
}

fn put(img: &mut Image, x: usize, y: usize, c: Rgb) {
    let i = (y * img.width + x) * 4;
    img.rgba[i..i + 4].copy_from_slice(&[c.r, c.g, c.b, 255]);
}

/// Render the whole document.
pub fn render(doc: &Document, font: &Font, mode: Mode) -> Image {
    let mut img = Image::new(font.width * doc.columns, font.height * doc.rows);
    let ctx = Ctx {
        font,
        pal: display_palette(doc),
        c64_background: doc.c64_background,
    };
    let extended = doc.has_extended_colors();
    for y in 0..doc.rows {
        for x in 0..doc.columns {
            let raw = doc.data[y * doc.columns + x];
            let (px, py) = (x * font.width, y * font.height);
            ctx.draw(
                &mut img,
                &visible_block(&raw, extended, doc.xterm_base16),
                px,
                py,
            );
            if mode != Mode::Ice
                && doc.c64_background.is_none()
                && raw.bg >= 8
                && raw.bg_rgb.is_none()
            {
                let folded = usize::from(raw.bg) - 8;
                if mode == Mode::BlinkOn {
                    ctx.fill_bg(&mut img, px, py, ctx.pal[folded & 15]);
                } else {
                    ctx.draw(
                        &mut img,
                        &Block {
                            bg: raw.bg - 8,
                            ..raw
                        },
                        px,
                        py,
                    );
                }
            }
        }
    }
    img
}

/// What the legacy PNG export writes: iCE colours if the file asks for them, otherwise the blink-off frame.
pub fn export_png(doc: &Document) -> Vec<u8> {
    let font = Font::for_document(doc);
    let mode = if doc.ice_colors {
        Mode::Ice
    } else {
        Mode::BlinkOff
    };
    crate::png::encode(&render(doc, &font, mode))
}

/// The blink animation the legacy app exports: blink-off then blink-on, 300 ms each, looping.
pub fn export_apng(doc: &Document) -> Vec<u8> {
    let font = Font::for_document(doc);
    let off = render(doc, &font, Mode::BlinkOff);
    let on = render(doc, &font, Mode::BlinkOn);
    crate::png::encode_apng(&[off, on], &[300, 300])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::png;

    fn doc_with(blocks: &[(u8, u8, u8)], columns: usize) -> Document {
        let mut d = Document::new(columns, blocks.len().div_ceil(columns));
        for (i, &(code, fg, bg)) in blocks.iter().enumerate() {
            d.data[i] = Block {
                code,
                fg,
                bg,
                ..d.data[i]
            };
        }
        d
    }

    #[test]
    fn apng_has_two_frames_and_a_valid_default_image() {
        let d = doc_with(&[(65, 7, 9)], 1);
        let bytes = export_apng(&d);
        let font = Font::for_document(&d);
        assert_eq!(
            png::decode(&bytes).unwrap(),
            render(&d, &font, Mode::BlinkOff)
        );
        let kinds: Vec<&[u8]> = bytes[8..]
            .windows(4)
            .filter(|w| matches!(*w, b"acTL" | b"fcTL" | b"IDAT" | b"fdAT"))
            .collect();
        assert_eq!(kinds, [&b"acTL"[..], b"fcTL", b"IDAT", b"fcTL", b"fdAT"]);
        let at = bytes.windows(4).position(|w| w == b"fdAT").unwrap();
        let len = u32::from_be_bytes(bytes[at - 4..at].try_into().unwrap()) as usize;
        let z = &bytes[at + 8..at + 4 + len];
        let raw = crate::zlib::decompress(z, 1 << 20).unwrap();
        assert_eq!(raw.len(), (font.width * 4 + 1) * font.height);
    }

    #[test]
    fn image_size_follows_font_and_columns() {
        let d = Document::new(10, 3);
        let f = Font::named("IBM VGA", false);
        let img = render(&d, &f, Mode::Ice);
        assert_eq!((img.width, img.height), (80, 48));
        let f9 = Font::named("IBM VGA", true);
        assert_eq!(render(&d, &f9, Mode::Ice).width, 90);
        let f8 = Font::named("IBM VGA50", false);
        assert_eq!(render(&d, &f8, Mode::Ice).height, 24);
    }

    #[test]
    fn solid_block_and_colours() {
        // code 219 is the full block: every pixel is the foreground colour, bg unused
        let d = doc_with(&[(219, 4, 1), (32, 7, 1), (219, 15, 0)], 3);
        let img = render(&d, &Font::named("IBM VGA", false), Mode::Ice);
        // EGA red (6-bit 42,0,0) -> VGA 8-bit 170,0,0 ; EGA blue 0,0,42 -> 0,0,170
        assert_eq!(img.pixel(3, 5), [170, 0, 0, 255]);
        assert_eq!(img.pixel(8 + 3, 5), [0, 0, 170, 255]);
        assert_eq!(img.pixel(16 + 3, 5), [255, 255, 255, 255]);
    }

    #[test]
    fn glyph_bits_are_drawn_msb_left() {
        let mut bytes = vec![0u8; 256 * 8];
        bytes[65 * 8] = 0b1000_0001; // 'A', first row: leftmost and rightmost pixel
        let f = Font::new(&bytes, false).unwrap();
        let d = doc_with(&[(65, 15, 0)], 1);
        let img = render(&d, &f, Mode::Ice);
        assert_eq!(img.pixel(0, 0), [255, 255, 255, 255]);
        assert_eq!(img.pixel(7, 0), [255, 255, 255, 255]);
        assert_eq!(img.pixel(3, 0), [0, 0, 0, 255]);
        assert_eq!(img.pixel(0, 1), [0, 0, 0, 255]);
    }

    #[test]
    fn ninth_column_repeats_only_for_line_drawing_codes() {
        let mut bytes = vec![0u8; 256 * 8];
        bytes[0xc4 * 8] = 0b0000_0001;
        bytes[0x41 * 8] = 0b0000_0001;
        let f = Font::new(&bytes, true).unwrap();
        let d = doc_with(&[(0xc4, 15, 0), (0x41, 15, 0)], 2);
        let img = render(&d, &f, Mode::Ice);
        assert_eq!(
            img.pixel(8, 0),
            [255, 255, 255, 255],
            "line drawing: 9th column copies the 8th"
        );
        assert_eq!(
            img.pixel(9 + 8, 0),
            [0, 0, 0, 255],
            "letters keep an empty 9th column"
        );
    }

    #[test]
    fn bright_background_modes() {
        let d = doc_with(&[(219, 1, 12)], 1);
        let f = Font::named("IBM VGA", false);
        // iCE: background 12 (bright red) shows... but the full block hides it; use a space instead
        let d2 = doc_with(&[(32, 1, 12)], 1);
        assert_eq!(render(&d2, &f, Mode::Ice).pixel(0, 0), [255, 85, 85, 255]);
        assert_eq!(
            render(&d2, &f, Mode::BlinkOff).pixel(0, 0),
            [170, 0, 0, 255],
            "blink off folds to the dark colour"
        );
        assert_eq!(render(&d2, &f, Mode::BlinkOn).pixel(0, 0), [170, 0, 0, 255]);
        // glyph stays visible while blink is off and disappears while on
        assert_eq!(render(&d, &f, Mode::BlinkOff).pixel(3, 5), [0, 0, 170, 255]);
        assert_eq!(render(&d, &f, Mode::BlinkOn).pixel(3, 5), [170, 0, 0, 255]);
    }

    #[test]
    fn true_colour_cells_and_c64_background() {
        let mut d = doc_with(&[(219, 7, 0)], 1);
        d.data[0].fg_rgb = Some(Rgb { r: 1, g: 2, b: 3 });
        let f = Font::named("IBM VGA", false);
        assert_eq!(render(&d, &f, Mode::Ice).pixel(0, 0), [1, 2, 3, 255]);
        d.extended_colors = Some(false); // extended colours switched off: rgb ignored
        assert_eq!(render(&d, &f, Mode::Ice).pixel(0, 0), [170, 170, 170, 255]);
        let mut c = doc_with(&[(32, 7, 0)], 1);
        c.palette = PaletteKind::C64;
        c.c64_background = Some(6);
        let p = render(&c, &f, Mode::Ice).pixel(0, 0);
        assert_eq!(p, {
            let blue = display_palette(&c)[6];
            [blue.r, blue.g, blue.b, 255]
        });
    }

    #[test]
    fn png_export_decodes_back_to_the_rendered_image() {
        let d = doc_with(&[(1, 14, 4), (2, 3, 9)], 2);
        let img = render(&d, &Font::named("IBM VGA", false), Mode::BlinkOff);
        assert_eq!(png::decode(&export_png(&d)).unwrap(), img);
    }

    #[test]
    fn unknown_font_names_fall_back_and_bad_font_data_is_rejected() {
        assert_eq!(Font::named("No Such Font", false).height, 16);
        assert!(Font::new(&[0u8; 100], false).is_err());
        assert!(Font::new(&[], false).is_err());
    }
}
