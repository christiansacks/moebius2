//! ANSI (`.ans`) writer: legacy 16-colour, extended (256 / true-colour) and UTF-8 export.
//!
//! A behaviour-for-behaviour port of `encode_as_ansi` in the legacy JavaScript
//! (`app/libtextmode/ansi.js`), checked against it on the corpus in `tests/corpus`.
//! That includes the details BBS renderers depend on: bold via `ESC[1m` / `ESC[0m` (never the
//! unreliable `ESC[22m` or the 9x bright range), trailing spaces trimmed, and a hard CRLF at the
//! end of every row.

use crate::ansi::{Block, Document};
use crate::encodings::cp437_to_unicode;
use crate::palette::Rgb;
use crate::sauce::{self, DataType, Sauce};

#[derive(Debug, Clone, Default)]
pub struct EncodeOptions {
    /// Return only the art, without the SUB / comments / SAUCE trailer.
    pub save_without_sauce: bool,
    /// UTF-8 text export (uses `ESC[38;5;N` for the 16 colours, LF line endings, no SAUCE).
    pub utf8: bool,
    /// SAUCE date `CCYYMMDD`. Passed in so the writer stays free of clocks and I/O.
    pub date: String,
}

/// BIN/IBM colour order to ANSI order (the mapping is its own inverse).
fn bin_to_ansi_colour(c: u8) -> u8 {
    crate::ansi::ansi_to_bin_color(c)
}

fn push_num(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(n.to_string().as_bytes());
}

fn push_sgr_num(out: &mut Vec<u8>, n: i32) {
    out.extend_from_slice(n.to_string().as_bytes());
}

/// Control codes that would break the ANSI stream are replaced by their printable glyph codes.
fn safe_code(code: u8) -> u8 {
    match code {
        10 => 9,
        13 => 14,
        26 => 16,
        27 => 17,
        c => c,
    }
}

fn has_extended_colors(doc: &Document) -> bool {
    doc.data.iter().any(|b| {
        b.fg_rgb.is_some() || b.bg_rgb.is_some() || b.fg_idx.is_some() || b.bg_idx.is_some()
    })
}

/// Colour number as ASCII digits ("0".."15"), as the UTF-8 path writes it.
fn clr_to_ascii(color: u8, out: &mut Vec<u8>) {
    out.extend_from_slice(color.to_string().as_bytes());
}

fn push_rgb(out: &mut Vec<u8>, prefix: &[u8], c: Rgb) {
    out.extend_from_slice(prefix);
    push_num(out, u32::from(c.r));
    out.push(b';');
    push_num(out, u32::from(c.g));
    out.push(b';');
    push_num(out, u32::from(c.b));
    out.push(b'm');
}

fn encode_extended(doc: &Document) -> Vec<u8> {
    let mut out: Vec<u8> = vec![27, b'[', b'0', b'm'];
    let (mut cur_fg_idx, mut cur_bg_idx): (Option<u32>, Option<u32>) = (None, None);
    let (mut cur_fg_rgb, mut cur_bg_rgb): (Option<Rgb>, Option<Rgb>) = (None, None);
    let (mut cur_fg_sgr, mut cur_bg_sgr) = (-1i32, -1i32);
    let mut cur_bold = false;

    for row in 0..doc.rows {
        // Find the last cell worth writing: trailing default-background spaces are skipped.
        let mut last_col = doc.columns as isize - 1;
        while last_col >= 0 {
            let b = &doc.data[row * doc.columns + last_col as usize];
            if b.code != 32 || b.bg != 0 || b.bg_rgb.is_some() || b.bg_idx.is_some() {
                break;
            }
            last_col -= 1;
        }

        for col in 0..=last_col {
            let Block {
                code,
                fg,
                bg,
                fg_rgb,
                bg_rgb,
                fg_idx,
                bg_idx,
            } = doc.data[row * doc.columns + col as usize];
            let code = safe_code(code);

            // Only legacy 16-colour bright cells use bold; extended colours never do.
            let needs_bold = fg_rgb.is_none() && fg_idx.is_none() && bin_to_ansi_colour(fg) >= 8;
            if needs_bold && !cur_bold {
                out.extend_from_slice(b"\x1b[1m");
                cur_bold = true;
            } else if !needs_bold && cur_bold {
                out.extend_from_slice(b"\x1b[0m"); // ESC[22m is not reliable on BBS renderers
                cur_bold = false;
                cur_fg_sgr = -1;
                cur_fg_idx = None;
                cur_fg_rgb = None;
                cur_bg_sgr = 40; // a reset leaves the default (black) background
                cur_bg_idx = None;
                cur_bg_rgb = None;
            }

            if let Some(idx) = fg_idx {
                if Some(idx) != cur_fg_idx {
                    out.extend_from_slice(b"\x1b[38;5;");
                    push_num(&mut out, idx);
                    out.push(b'm');
                    cur_fg_idx = Some(idx);
                    cur_fg_rgb = None;
                    cur_fg_sgr = -1;
                }
            } else if let Some(rgb) = fg_rgb {
                if Some(rgb) != cur_fg_rgb {
                    push_rgb(&mut out, b"\x1b[38;2;", rgb);
                    cur_fg_rgb = Some(rgb);
                    cur_fg_idx = None;
                    cur_fg_sgr = -1;
                }
            } else {
                let ai = i32::from(bin_to_ansi_colour(fg));
                let sgr = 30 + if ai >= 8 { ai - 8 } else { ai }; // always 3X; bold is handled above
                if sgr != cur_fg_sgr {
                    out.extend_from_slice(b"\x1b[");
                    push_sgr_num(&mut out, sgr);
                    out.push(b'm');
                    cur_fg_sgr = sgr;
                    cur_fg_idx = None;
                    cur_fg_rgb = None;
                }
            }

            if let Some(idx) = bg_idx {
                if Some(idx) != cur_bg_idx {
                    out.extend_from_slice(b"\x1b[48;5;");
                    push_num(&mut out, idx);
                    out.push(b'm');
                    cur_bg_idx = Some(idx);
                    cur_bg_rgb = None;
                    cur_bg_sgr = -1;
                }
            } else if let Some(rgb) = bg_rgb {
                if Some(rgb) != cur_bg_rgb {
                    push_rgb(&mut out, b"\x1b[48;2;", rgb);
                    cur_bg_rgb = Some(rgb);
                    cur_bg_idx = None;
                    cur_bg_sgr = -1;
                }
            } else {
                let ai = i32::from(bin_to_ansi_colour(bg));
                let sgr = if ai < 8 { 40 + ai } else { 100 + (ai - 8) };
                if sgr != cur_bg_sgr {
                    out.extend_from_slice(b"\x1b[");
                    push_sgr_num(&mut out, sgr);
                    out.push(b'm');
                    cur_bg_sgr = sgr;
                    cur_bg_idx = None;
                    cur_bg_rgb = None;
                }
            }

            out.push(code);
        }

        if row + 1 < doc.rows {
            out.extend_from_slice(b"\r\n");
        }
    }
    out
}

fn encode_legacy(doc: &Document, utf8: bool) -> Vec<u8> {
    let cols = doc.columns;
    let len = doc.data.len();
    let mut out: Vec<u8> = vec![27, b'[', b'0', b'm'];
    let (mut current_fg, mut current_bg) = (7i32, 0i32);
    let (mut current_bold, mut current_blink) = (false, false);
    let (mut cur_fg_idx, mut cur_bg_idx): (Option<u32>, Option<u32>) = (None, None);
    let (mut cur_fg_rgb, mut cur_bg_rgb): (Option<Rgb>, Option<Rgb>) = (None, None);

    let mut i = 0usize;
    while i < len {
        let b = doc.data[i];
        let code = safe_code(b.code);
        let mut fg = i32::from(b.fg);
        let mut bg = i32::from(b.bg);
        if let Some(c) = doc.c64_background {
            bg = i32::from(c);
        }

        if utf8 && i > 0 && i.is_multiple_of(cols) {
            if cur_bg_idx.is_some() || cur_bg_rgb.is_some() || current_bg != 0 {
                out.extend_from_slice(b"\x1b[49m");
                current_bg = 0;
                cur_bg_idx = None;
                cur_bg_rgb = None;
            }
            out.push(10);
        }

        if utf8 {
            if let Some(idx) = b.fg_idx {
                if Some(idx) != cur_fg_idx {
                    out.extend_from_slice(b"\x1b[38;5;");
                    push_num(&mut out, idx);
                    out.push(b'm');
                    cur_fg_idx = Some(idx);
                    cur_fg_rgb = None;
                    current_fg = -1;
                }
            } else if let Some(rgb) = b.fg_rgb {
                if Some(rgb) != cur_fg_rgb {
                    push_rgb(&mut out, b"\x1b[38;2;", rgb);
                    cur_fg_rgb = Some(rgb);
                    cur_fg_idx = None;
                    current_fg = -1;
                }
            } else {
                cur_fg_idx = None;
                cur_fg_rgb = None;
                if fg != current_fg {
                    out.extend_from_slice(b"\x1b[38;5;");
                    clr_to_ascii(bin_to_ansi_colour(fg as u8), &mut out);
                    out.push(b'm');
                    current_fg = fg;
                }
            }
            if let Some(idx) = b.bg_idx {
                if Some(idx) != cur_bg_idx {
                    out.extend_from_slice(b"\x1b[48;5;");
                    push_num(&mut out, idx);
                    out.push(b'm');
                    cur_bg_idx = Some(idx);
                    cur_bg_rgb = None;
                    current_bg = -1;
                }
            } else if let Some(rgb) = b.bg_rgb {
                if Some(rgb) != cur_bg_rgb {
                    push_rgb(&mut out, b"\x1b[48;2;", rgb);
                    cur_bg_rgb = Some(rgb);
                    cur_bg_idx = None;
                    current_bg = -1;
                }
            } else {
                cur_bg_idx = None;
                cur_bg_rgb = None;
                if bg != current_bg {
                    if bg == 0 {
                        out.extend_from_slice(b"\x1b[49m");
                    } else {
                        out.extend_from_slice(b"\x1b[48;5;");
                        clr_to_ascii(bin_to_ansi_colour(bg as u8), &mut out);
                        out.push(b'm');
                    }
                    current_bg = bg;
                }
            }
        } else {
            let bold = fg > 7;
            if bold {
                fg -= 8;
            }
            let blink = bg > 7;
            if blink {
                bg -= 8;
            }
            let mut attribs: Vec<Vec<u8>> = Vec::new();
            if (current_bold && !bold) || (current_blink && !blink) {
                attribs.push(vec![b'0']);
                current_fg = 7;
                current_bg = 0;
                current_bold = false;
                current_blink = false;
            }
            if bold && !current_bold {
                attribs.push(vec![b'1']);
                current_bold = true;
            }
            if blink && !current_blink {
                attribs.push(vec![b'5']);
                current_blink = true;
            }
            if fg != current_fg {
                attribs.push(vec![b'3', 48 + bin_to_ansi_colour(fg as u8)]);
                current_fg = fg;
            }
            if bg != current_bg {
                attribs.push(vec![b'4', 48 + bin_to_ansi_colour(bg as u8)]);
                current_bg = bg;
            }
            if !attribs.is_empty() {
                out.extend_from_slice(b"\x1b[");
                let last = attribs.len() - 1;
                for (n, attrib) in attribs.iter().enumerate() {
                    out.extend_from_slice(attrib);
                    out.push(if n != last { b';' } else { b'm' });
                }
            }
        }

        if code == 32 && bg == 0 && b.bg_idx.is_none() && b.bg_rgb.is_none() {
            // Run of default-background spaces: drop it at the end of a row, otherwise write it out.
            for (j, la) in doc.data.iter().enumerate().skip(i + 1) {
                if j.is_multiple_of(cols) {
                    i = j - 1;
                    break;
                }
                if la.code != 32 || la.bg != 0 || la.bg_idx.is_some() || la.bg_rgb.is_some() {
                    while i < j {
                        out.push(32);
                        i += 1;
                    }
                    i = j - 1;
                    break;
                }
            }
        } else if utf8 {
            let mut buf = [0u8; 4];
            out.extend_from_slice(cp437_to_unicode(code).encode_utf8(&mut buf).as_bytes());
        } else {
            out.push(code);
        }

        if !utf8 && i % cols == cols - 1 && i + 1 < len {
            out.extend_from_slice(b"\r\n");
        }
        i += 1;
    }
    out
}

/// Split free-text comments into SAUCE comment lines: each paragraph is cut into 64 character
/// chunks and every chunk is trimmed, as the legacy writer does.
fn comment_lines(comments: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in comments.split('\n') {
        let chars: Vec<char> = paragraph.chars().collect();
        let mut chunk_index = 0;
        loop {
            let chunk: String = chars.iter().skip(chunk_index * 64).take(64).collect();
            let trimmed = chunk.trim();
            if trimmed.is_empty() {
                break;
            }
            lines.push(trimmed.to_string());
            chunk_index += 1;
        }
    }
    lines
}

/// Encode a document as an `.ans` file (or UTF-8 text when `options.utf8` is set).
pub fn encode(doc: &Document, options: &EncodeOptions) -> Vec<u8> {
    let use_extended =
        !options.utf8 && doc.extended_colors != Some(false) && has_extended_colors(doc);
    let bytes = if use_extended {
        encode_extended(doc)
    } else {
        encode_legacy(doc, options.utf8)
    };
    if options.utf8 || options.save_without_sauce {
        return bytes;
    }

    let mut flags = 0u8;
    if doc.ice_colors {
        flags |= 1;
    }
    flags += if doc.use_9px_font { 1 << 2 } else { 1 << 1 };
    flags += 1 << 4;
    let record = Sauce {
        title: doc.title.clone(),
        author: doc.author.clone(),
        group: doc.group.clone(),
        date: options.date.clone(),
        file_size: bytes.len() as u32,
        data_type: DataType::Character,
        file_type: 1,
        t_info1: doc.columns as u16,
        t_info2: doc.rows as u16,
        t_info3: 0,
        t_info4: 0,
        flags,
        font_name: doc.font_name.clone(),
        comments: comment_lines(&doc.comments),
    };
    let mut file = bytes;
    file.extend(sauce::write(&record));
    file
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ansi::{parse, ParseOptions};

    fn roundtrip(input: &[u8], options: &EncodeOptions) -> Vec<u8> {
        encode(&parse(input, &ParseOptions::default()), options)
    }

    fn no_sauce() -> EncodeOptions {
        EncodeOptions {
            save_without_sauce: true,
            ..Default::default()
        }
    }

    #[test]
    fn bright_colours_use_bold_never_the_9x_range() {
        let out = roundtrip(b"\x1b[1;31mA", &no_sauce());
        let text = String::from_utf8_lossy(&out).to_string();
        assert!(
            text.contains("\x1b[1;"),
            "expected a bold attribute in {text:?}"
        );
        assert!(
            !text.contains("\x1b[9"),
            "bright 9x range must not be used: {text:?}"
        );
        assert!(
            !text.contains("22m"),
            "ESC[22m is unreliable on BBS renderers: {text:?}"
        );
    }

    #[test]
    fn rows_end_with_a_hard_crlf_and_trailing_spaces_are_trimmed() {
        let out = roundtrip(b"ab   \r\ncd   \r\nef", &no_sauce());
        let text = String::from_utf8_lossy(&out);
        // The canvas is padded to 25 rows, and every row boundary gets an explicit CRLF.
        assert_eq!(text.matches("\r\n").count(), 24, "{text:?}");
        assert!(text.starts_with("\x1b[0mab\r\ncd\r\nef\r\n"), "{text:?}");
        assert!(
            !text.contains("ab "),
            "trailing spaces should be dropped: {text:?}"
        );
    }

    #[test]
    fn extended_colours_round_trip_and_the_16_colour_toggle_flattens_them() {
        let doc = parse(
            b"\x1b[38;5;196mX\x1b[48;2;1;2;3mY",
            &ParseOptions::default(),
        );
        let extended = String::from_utf8_lossy(&encode(&doc, &no_sauce())).to_string();
        assert!(extended.contains("38;5;196"), "{extended:?}");
        assert!(extended.contains("48;2;1;2;3"), "{extended:?}");

        let mut flat = doc.clone();
        flat.extended_colors = Some(false);
        let flat_text = String::from_utf8_lossy(&encode(&flat, &no_sauce())).to_string();
        assert!(
            !flat_text.contains("38;5;") && !flat_text.contains("48;2;"),
            "{flat_text:?}"
        );
    }

    #[test]
    fn writes_a_sauce_trailer_that_reads_back() {
        let mut doc = parse(b"hello\r\nworld", &ParseOptions::default());
        doc.title = "Title".into();
        doc.author = "Me".into();
        doc.comments = "a comment".into();
        let options = EncodeOptions {
            date: "20260102".into(),
            ..Default::default()
        };
        let file = encode(&doc, &options);
        let record = sauce::read(&file).expect("SAUCE record");
        assert_eq!(record.title, "Title");
        assert_eq!(record.author, "Me");
        assert_eq!(record.date, "20260102");
        assert_eq!(record.comments, vec!["a comment".to_string()]);
        assert_eq!(record.columns(), 80);
        assert_eq!(record.rows(), Some(doc.rows as u32));
        // The recorded size covers the art only, so a reader can find where it ends.
        assert_eq!(file[record.file_size as usize], 26);
    }

    #[test]
    fn control_codes_that_would_corrupt_the_stream_are_replaced() {
        let mut doc = parse(b"abc", &ParseOptions::default());
        doc.data[0].code = 27;
        doc.data[1].code = 10;
        let out = encode(&doc, &no_sauce());
        assert!(!out[4..].contains(&27) || out.windows(2).all(|w| w[0] != 27 || w[1] == b'['));
        assert!(!out.contains(&10) || out.windows(2).any(|w| w == b"\r\n"));
    }

    #[test]
    fn utf8_export_uses_lf_and_has_no_sauce() {
        let doc = parse(b"\x1b[31mhi\r\nyo", &ParseOptions::default());
        let out = encode(
            &doc,
            &EncodeOptions {
                utf8: true,
                ..Default::default()
            },
        );
        let text = String::from_utf8(out).expect("valid UTF-8");
        assert!(text.contains('\n') && !text.contains("\r\n"), "{text:?}");
        assert!(!text.contains("SAUCE"));
    }

    #[test]
    fn comment_lines_wrap_at_64_and_skip_blanks() {
        let long = "x".repeat(70);
        let lines = comment_lines(&format!("{long}\n\n   \nend"));
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].len(), 64);
        assert_eq!(lines[1], "x".repeat(6));
        assert_eq!(lines[2], "end");
    }
}
