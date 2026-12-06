//! Ctrl-A (`.ica`-style) text: Synchronet / Wildcat `^A` colour codes.

use crate::document::{base_document, split_sauce, Block, Document, EncodeOptions, BLANK};
use crate::sauce::{self, RecordKind};

const MAX_ROWS: usize = 5000;
const BG_CODES: [u8; 8] = *b"04261537";
const FG_CODES: [u8; 8] = *b"KBGCRMYW";

fn bg_index(c: u8) -> Option<u8> {
    BG_CODES.iter().position(|&x| x == c).map(|p| p as u8)
}

fn fg_index(c: u8) -> Option<u8> {
    FG_CODES
        .iter()
        .position(|&x| x == c.to_ascii_uppercase())
        .filter(|_| c.is_ascii_alphabetic())
        .map(|p| p as u8)
}

#[derive(Clone, Copy)]
struct Attr {
    fg: u8,
    bg: u8,
    bold: bool,
    blink: bool,
}

const DEFAULT_ATTR: Attr = Attr {
    fg: 7,
    bg: 0,
    bold: false,
    blink: false,
};

pub fn parse(bytes: &[u8]) -> Document {
    let (sauce, body) = split_sauce(bytes);
    let mut columns = sauce.as_ref().map_or(0, |s| s.columns() as usize);
    if columns == 0 {
        columns = 80;
    }
    let mut data: Vec<Option<Block>> = vec![None; columns * MAX_ROWS];
    let (mut x, mut y) = (0usize, 0usize);
    let mut a = DEFAULT_ATTR;
    let mut stack: Vec<Attr> = Vec::new();

    macro_rules! put {
        ($code:expr) => {{
            let idx = y * columns + x;
            if idx < data.len() {
                data[idx] = Some(Block {
                    code: $code,
                    fg: a.fg + if a.bold { 8 } else { 0 },
                    bg: a.bg + if a.blink { 8 } else { 0 },
                    ..BLANK
                });
            }
            x += 1;
            if x >= columns {
                x = 0;
                y += 1;
            }
        }};
    }

    let mut i = 0;
    while i < body.len() {
        let b = body[i];
        i += 1;
        if b == 1 {
            if i >= body.len() {
                break;
            }
            let c = body[i];
            i += 1;
            if let Some(v) = bg_index(c) {
                a.bg = v;
            } else if let Some(v) = fg_index(c) {
                a.fg = v;
            } else {
                match c {
                    b'H' | b'h' => a.bold = true,
                    b'I' | b'i' => a.blink = true,
                    b'N' | b'n' | b'_' => a = DEFAULT_ATTR,
                    b'L' | b'l' => {
                        data.iter_mut().for_each(|c| *c = None);
                        x = 0;
                        y = 0;
                    }
                    b'>' => {
                        let fill = Block {
                            code: 32,
                            fg: a.fg + if a.bold { 8 } else { 0 },
                            bg: a.bg + if a.blink { 8 } else { 0 },
                            ..BLANK
                        };
                        for cx in x..columns {
                            let idx = y * columns + cx;
                            if idx < data.len() {
                                data[idx] = Some(fill);
                            }
                        }
                    }
                    b'<' => x = x.saturating_sub(1),
                    b'[' => x = 0,
                    b']' => y += 1,
                    b'+' => stack.push(a),
                    b'-' => a = stack.pop().unwrap_or(DEFAULT_ATTR),
                    b'A' | b'a' => put!(1),
                    b'Z' | b'z' => i = body.len(),
                    c if c >= 128 => {
                        x += usize::from(c) - 127;
                        if x >= columns {
                            x = columns - 1;
                        }
                    }
                    _ => {}
                }
            }
        } else if b == 13 {
            x = 0;
        } else if b == 10 {
            y += 1;
            x = 0;
        } else {
            put!(b);
        }
    }

    let mut last_row = 0;
    for row in 0..MAX_ROWS {
        for col in 0..columns {
            if let Some(c) = data[row * columns + col] {
                if c.code != 32 || c.bg != 0 {
                    last_row = row;
                }
            }
        }
    }

    let rows = match sauce.as_ref().and_then(|s| s.rows()) {
        Some(r) if r > 0 => r as usize,
        _ => last_row + 1,
    };
    let cells: Vec<Block> = (0..rows * columns)
        .map(|n| data.get(n).copied().flatten().unwrap_or(BLANK))
        .collect();
    let mut doc = base_document(sauce, columns, rows, cells);
    doc.palette = crate::document::PaletteKind::Ega;
    doc
}

pub fn encode(doc: &Document, options: &EncodeOptions) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let wca = |out: &mut Vec<u8>, b: u8| {
        out.push(1);
        out.push(b);
    };
    let visible = |b: &Block| b.code != 32 || b.bg != 0;
    let end_row = (0..doc.rows)
        .rev()
        .find(|&y| (0..doc.columns).any(|x| visible(&doc.data[y * doc.columns + x])))
        .unwrap_or(0);

    wca(&mut out, b'N');
    let (mut cur_fg, mut cur_bg, mut cur_bold, mut cur_blink) = (7u8, 0u8, false, false);

    for y in 0..=end_row.min(doc.rows.saturating_sub(1)) {
        let end_col = (0..doc.columns)
            .rev()
            .find(|&x| visible(&doc.data[y * doc.columns + x]));
        if let Some(end_col) = end_col {
            for x in 0..=end_col {
                let block = doc.data[y * doc.columns + x];
                let (fg, bg) = (block.fg, block.bg);
                let next_bold = fg >= 8;
                let next_blink = !doc.ice_colors && bg >= 8;
                let (nfg, nbg) = (fg % 8, bg % 8);
                if !(nfg == cur_fg
                    && nbg == cur_bg
                    && next_bold == cur_bold
                    && next_blink == cur_blink)
                {
                    if (cur_bold && !next_bold) || (cur_blink && !next_blink) {
                        wca(&mut out, b'N');
                        cur_fg = 7;
                        cur_bg = 0;
                        cur_bold = false;
                        cur_blink = false;
                    }
                    if !cur_blink && next_blink {
                        wca(&mut out, b'I');
                        cur_blink = true;
                    }
                    if !cur_bold && next_bold {
                        wca(&mut out, b'H');
                        cur_bold = true;
                    }
                    if nbg != cur_bg {
                        wca(&mut out, BG_CODES[usize::from(nbg)]);
                        cur_bg = nbg;
                    }
                    if nfg != cur_fg {
                        wca(&mut out, FG_CODES[usize::from(nfg)]);
                        cur_fg = nfg;
                    }
                }
                let code = match block.code {
                    10 => 9,
                    13 => 14,
                    26 => 16,
                    27 => 17,
                    c => c,
                };
                if code == 1 {
                    wca(&mut out, b'A');
                } else {
                    out.push(code);
                }
            }
        }
        let past_end = end_col.is_none_or(|c| c < doc.columns - 1);
        if y < end_row && past_end {
            out.extend_from_slice(b"\r\n");
        }
    }
    wca(&mut out, b'Z');
    if options.save_without_sauce {
        out
    } else {
        sauce::append_record(doc, out, RecordKind::Ansi, &options.date)
    }
}
