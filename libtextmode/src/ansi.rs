//! ANSI (`.ans`) reader.
//!
//! This is a deliberate, behaviour-for-behaviour port of the legacy JavaScript parser
//! (`app/libtextmode/ansi.js`), quirks included, so that existing art keeps loading
//! identically. The test corpus in `tests/corpus` is generated from the JavaScript
//! implementation and compared cell by cell.
//!
//! Known, intentional differences from the JS version are listed in the README.

use crate::palette::{palette_256, Rgb};
use crate::sauce::{self, Sauce};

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

const BLANK: Block = Block {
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    pub columns: usize,
    pub rows: usize,
    pub data: Vec<Block>,
    pub palette: PaletteKind,
    pub font_name: String,
    /// Distinct extended colours used, in order of first use.
    pub custom_colors: Vec<Rgb>,
    pub sauce: Option<Sauce>,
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

#[derive(Debug, Clone, Copy, Default)]
pub struct ParseOptions {
    /// Force the canvas width (what the file picker's "Columns" box does). Wins over SAUCE.
    pub columns: Option<usize>,
}

// ---------------------------------------------------------------------------
// Tokenizer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Unknown,
    Up,
    Down,
    Right,
    Left,
    Move,
    EraseDisplay,
    EraseLine,
    Sgr,
    SavePos,
    TrueColor,
    RestorePos,
}

#[derive(Debug)]
struct Sequence {
    kind: Kind,
    values: Vec<u32>,
}

#[derive(Debug)]
enum Token {
    Literal(u8),
    Sequence(Sequence),
}

fn set_defaults(values: &mut Vec<u32>, default: u32, size: usize) {
    values.resize(size, default);
}

fn tokenize(bytes: &[u8]) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut values: Vec<u32> = Vec::new();
    let mut no_value = true;
    let mut pre_escape = false;
    let mut escape = false;
    for &code in bytes {
        if escape {
            if code.is_ascii_digit() {
                if no_value {
                    values.push(0);
                    no_value = false;
                }
                let last = values.last_mut().unwrap();
                *last = last
                    .saturating_mul(10)
                    .saturating_add(u32::from(code - b'0'));
            } else if code == b':' || code == b';' {
                // Legacy quirk: an empty parameter becomes 1, not 0.
                if no_value {
                    values.push(1);
                }
                no_value = true;
            } else if (b'@'..=b'~').contains(&code) {
                let mut v = std::mem::take(&mut values);
                let kind = match code {
                    b'A' => {
                        set_defaults(&mut v, 1, 1);
                        Kind::Up
                    }
                    b'B' => {
                        set_defaults(&mut v, 1, 1);
                        Kind::Down
                    }
                    b'C' => {
                        set_defaults(&mut v, 1, 1);
                        Kind::Right
                    }
                    b'D' => {
                        set_defaults(&mut v, 1, 1);
                        Kind::Left
                    }
                    b'H' | b'f' => {
                        set_defaults(&mut v, 1, 2);
                        Kind::Move
                    }
                    b'J' => {
                        set_defaults(&mut v, 0, 1);
                        Kind::EraseDisplay
                    }
                    b'K' => {
                        set_defaults(&mut v, 0, 1);
                        Kind::EraseLine
                    }
                    b'm' => {
                        if v.is_empty() {
                            v.push(0);
                        }
                        Kind::Sgr
                    }
                    b's' => {
                        v.clear();
                        Kind::SavePos
                    }
                    b't' => Kind::TrueColor,
                    b'u' => {
                        v.clear();
                        Kind::RestorePos
                    }
                    _ => {
                        v.clear();
                        Kind::Unknown
                    }
                };
                escape = false;
                no_value = true;
                tokens.push(Token::Sequence(Sequence { kind, values: v }));
            }
            // Any other byte inside a sequence is ignored.
        } else if code == 27 && !pre_escape {
            pre_escape = true;
        } else if code == b'[' && pre_escape {
            pre_escape = false;
            escape = true;
        } else {
            // Note: an ESC not followed by '[' is dropped and the next byte is a literal.
            pre_escape = false;
            tokens.push(Token::Literal(code));
        }
    }
    tokens
}

// ---------------------------------------------------------------------------
// Screen
// ---------------------------------------------------------------------------

/// ANSI colour numbers (0-7, 8-15) to BIN/IBM order. The mapping is its own inverse.
pub fn ansi_to_bin_color(c: u8) -> u8 {
    match c {
        4 => 1,
        6 => 3,
        1 => 4,
        3 => 6,
        12 => 9,
        14 => 11,
        9 => 12,
        11 => 14,
        n => n,
    }
}

struct Screen {
    columns: i64,
    data: Vec<Block>,
    rows: i64,
    x: i64,
    y: i64,
    top: i64,
    bottom: i64,
    pending_wrap: bool,
    bold: bool,
    blink: bool,
    inverse: bool,
    fg: u8,
    bg: u8,
    fg_rgb: Option<Rgb>,
    bg_rgb: Option<Rgb>,
    fg_idx: Option<u32>,
    bg_idx: Option<u32>,
    save: Option<(i64, i64)>,
    custom: Vec<Rgb>,
}

impl Screen {
    fn new(columns: usize) -> Self {
        Screen {
            columns: columns as i64,
            data: vec![BLANK; columns * 1000],
            rows: 25,
            x: 0,
            y: 0,
            top: 0,
            bottom: 24,
            pending_wrap: false,
            bold: false,
            blink: false,
            inverse: false,
            fg: 7,
            bg: 0,
            fg_rgb: None,
            bg_rgb: None,
            fg_idx: None,
            bg_idx: None,
            save: None,
            custom: Vec::new(),
        }
    }

    fn reset_attributes(&mut self) {
        self.bold = false;
        self.blink = false;
        self.inverse = false;
        self.fg = 7;
        self.bg = 0;
        self.fg_rgb = None;
        self.bg_rgb = None;
        self.fg_idx = None;
        self.bg_idx = None;
    }

    fn new_line(&mut self) {
        self.pending_wrap = false;
        self.x = 0;
        self.y += 1;
    }

    #[allow(clippy::too_many_arguments)]
    fn put(
        &mut self,
        code: u8,
        fg: u8,
        bg: u8,
        fg_rgb: Option<Rgb>,
        bg_rgb: Option<Rgb>,
        fg_idx: Option<u32>,
        bg_idx: Option<u32>,
    ) {
        if self.pending_wrap {
            self.x = 0;
            self.y += 1;
            self.pending_wrap = false;
        }
        let i = self.y * self.columns + self.x;
        // The JS version silently drops writes to a negative index (only reachable via CSI 0;0H).
        if i >= 0 {
            let i = i as usize;
            if i >= self.data.len() {
                self.data.resize(i + 1000 * self.columns as usize, BLANK);
            }
            self.data[i] = Block {
                code,
                fg: ansi_to_bin_color(fg),
                bg: ansi_to_bin_color(bg),
                fg_rgb,
                bg_rgb,
                fg_idx,
                bg_idx,
            };
        }
        self.x += 1;
        if self.x == self.columns {
            self.pending_wrap = true;
        }
        if self.y + 1 > self.rows {
            self.rows += 1;
        }
        if self.y > self.bottom {
            self.top += 1;
            self.bottom += 1;
        }
    }

    fn literal(&mut self, code: u8) {
        if self.inverse {
            self.put(
                code,
                if self.blink { self.bg + 8 } else { self.bg },
                if self.bold { self.fg + 8 } else { self.fg },
                self.bg_rgb,
                self.fg_rgb,
                self.bg_idx,
                self.fg_idx,
            );
        } else {
            self.put(
                code,
                if self.bold { self.fg + 8 } else { self.fg },
                if self.blink { self.bg + 8 } else { self.bg },
                self.fg_rgb,
                self.bg_rgb,
                self.fg_idx,
                self.bg_idx,
            );
        }
        if let Some(c) = self.fg_rgb {
            self.custom.push(c);
        }
        if let Some(c) = self.bg_rgb {
            self.custom.push(c);
        }
    }

    fn up(&mut self, v: i64) {
        self.y = (self.y - v).max(self.top);
    }
    fn down(&mut self, v: i64) {
        self.y = (self.y + v).min(self.bottom);
    }
    fn right(&mut self, v: i64) {
        self.x = (self.x + v).min(self.columns - 1);
    }
    fn left(&mut self, v: i64) {
        self.x = (self.x - v).max(0);
    }
    fn move_to(&mut self, x: i64, y: i64) {
        self.x = x - 1;
        self.y = y - 1 + self.top;
    }

    fn unique_custom_colors(&self) -> Vec<Rgb> {
        let mut unique: Vec<Rgb> = Vec::new();
        for &c in &self.custom {
            if !unique.contains(&c) {
                unique.push(c);
            }
        }
        unique
    }
}

fn clamp_u8(v: u32) -> u8 {
    v.min(255) as u8
}

fn apply_sgr(screen: &mut Screen, vals: &[u32], pal256: &[Rgb; 256]) {
    let mut vi = 0;
    while vi < vals.len() {
        let value = vals[vi];
        let next = vals.get(vi + 1).copied();
        if value == 38 && next == Some(5) && vi + 2 < vals.len() {
            let idx = vals[vi + 2];
            screen.fg_idx = Some(idx);
            screen.fg_rgb = pal256.get(idx as usize).copied();
            vi += 2;
        } else if value == 48 && next == Some(5) && vi + 2 < vals.len() {
            let idx = vals[vi + 2];
            screen.bg_idx = Some(idx);
            screen.bg_rgb = pal256.get(idx as usize).copied();
            vi += 2;
        } else if value == 38 && next == Some(2) && vi + 4 < vals.len() {
            screen.fg_rgb = Some(Rgb {
                r: clamp_u8(vals[vi + 2]),
                g: clamp_u8(vals[vi + 3]),
                b: clamp_u8(vals[vi + 4]),
            });
            screen.fg_idx = None;
            vi += 4;
        } else if value == 48 && next == Some(2) && vi + 4 < vals.len() {
            screen.bg_rgb = Some(Rgb {
                r: clamp_u8(vals[vi + 2]),
                g: clamp_u8(vals[vi + 3]),
                b: clamp_u8(vals[vi + 4]),
            });
            screen.bg_idx = None;
            vi += 4;
        } else if (30..=37).contains(&value) {
            screen.fg = (value - 30) as u8;
            screen.fg_rgb = None;
            screen.fg_idx = None;
        } else if (40..=47).contains(&value) {
            screen.bg = (value - 40) as u8;
            screen.bg_rgb = None;
            screen.bg_idx = None;
        } else {
            match value {
                0 => screen.reset_attributes(),
                1 => {
                    screen.bold = true;
                    screen.fg_rgb = None;
                    screen.fg_idx = None;
                }
                5 => screen.blink = true,
                7 => screen.inverse = true,
                // 22 is "bold off"; the legacy code also uses it for BLINK_OFF_ALT.
                22 => screen.bold = false,
                21 => screen.blink = false,
                27 => screen.inverse = false,
                _ => {}
            }
        }
        vi += 1;
    }
}

// ---------------------------------------------------------------------------
// Column detection (files without a SAUCE width)
// ---------------------------------------------------------------------------

/// Guess the canvas width of an ANSI file that has no SAUCE record. Returns 0 if unsure.
pub fn detect_columns(bytes: &[u8]) -> usize {
    let (mut max_line, mut cur_line, mut total) = (0usize, 0usize, 0usize);
    let mut has_newlines = false;
    let mut uses_cursor_moves = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == 26 {
            break; // SUB before SAUCE
        }
        if b == 27 && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            i += 2;
            while i < bytes.len() && (0x20..=0x3f).contains(&bytes[i]) {
                i += 1;
            }
            if i < bytes.len() && b"ABCDEFGHJfsu".contains(&bytes[i]) {
                uses_cursor_moves = true;
            }
            i += 1;
            continue;
        }
        if b == 10 {
            has_newlines = true;
            max_line = max_line.max(cur_line);
            cur_line = 0;
        } else if b == 13 {
            // Record the row before resetting, otherwise CRLF rows measure 0.
            max_line = max_line.max(cur_line);
            cur_line = 0;
        } else {
            cur_line += 1;
            total += 1;
        }
        i += 1;
    }
    if !has_newlines {
        max_line = max_line.max(cur_line);
    }

    if has_newlines && max_line > 80 {
        return max_line;
    }
    // Plain 40-79 column files: trust the widest line.
    if has_newlines && !uses_cursor_moves && (40..80).contains(&max_line) {
        return max_line;
    }
    // Pure auto-wrap: try standard widths, then fall back to a "roundest factor" score.
    if !has_newlines && total > 0 {
        for w in [80, 132, 160, 40] {
            if total % w == 0 {
                return w;
            }
        }
        let (mut best, mut best_score) = (0usize, -1i32);
        for c in 80..=total.min(2000) {
            if total % c != 0 {
                continue;
            }
            let score = if c % 100 == 0 {
                100
            } else if c % 80 == 0 {
                80
            } else if c % 40 == 0 {
                40
            } else if c % 20 == 0 {
                20
            } else if c % 10 == 0 {
                10
            } else if c % 5 == 0 {
                5
            } else {
                1
            };
            if score > best_score || (score == best_score && c < best) {
                best = c;
                best_score = score;
            }
        }
        return best;
    }
    0
}

// ---------------------------------------------------------------------------
// Parse
// ---------------------------------------------------------------------------

/// Parse the bytes of an `.ans` file (with or without a SAUCE record).
pub fn parse(bytes: &[u8], options: &ParseOptions) -> Document {
    let sauce = sauce::read(bytes);
    let filesize = match &sauce {
        Some(s) => (s.file_size as usize).min(bytes.len()),
        None => bytes.len(),
    };
    let body = &bytes[..filesize];

    let mut columns = options.columns.filter(|&c| c > 0).unwrap_or(0);
    if columns == 0 {
        columns = sauce.as_ref().map(|s| s.columns() as usize).unwrap_or(0);
    }
    if columns == 0 {
        columns = detect_columns(body);
    }
    if columns == 0 {
        columns = 80;
    }

    let pal256 = palette_256();
    let mut screen = Screen::new(columns);
    for token in tokenize(body) {
        match token {
            Token::Literal(10) => screen.new_line(),
            Token::Literal(13) => {}
            Token::Literal(code) => screen.literal(code),
            Token::Sequence(seq) => {
                let v = &seq.values;
                match seq.kind {
                    Kind::Up => screen.up(i64::from(v[0])),
                    Kind::Down => screen.down(i64::from(v[0])),
                    Kind::Right => screen.right(i64::from(v[0])),
                    Kind::Left => screen.left(i64::from(v[0])),
                    Kind::Move => screen.move_to(i64::from(v[1]), i64::from(v[0])),
                    // Erase sequences are parsed but ignored, exactly like the JS version.
                    Kind::EraseDisplay | Kind::EraseLine | Kind::Unknown => {}
                    Kind::Sgr => apply_sgr(&mut screen, v, &pal256),
                    Kind::SavePos => screen.save = Some((screen.x, screen.y)),
                    Kind::RestorePos => {
                        if let Some((x, y)) = screen.save {
                            screen.x = x;
                            screen.y = y;
                        }
                    }
                    Kind::TrueColor => {
                        if v.len() >= 4 {
                            let rgb = Rgb {
                                r: clamp_u8(v[1]),
                                g: clamp_u8(v[2]),
                                b: clamp_u8(v[3]),
                            };
                            match v[0] {
                                0 => screen.bg_rgb = Some(rgb),
                                1 => screen.fg_rgb = Some(rgb),
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
    }

    // A SAUCE height (when present and non-zero) wins over what was drawn.
    let sauce_rows = sauce
        .as_ref()
        .and_then(|s| s.rows())
        .filter(|&r| r > 0)
        .map(|r| r as usize);
    let rows = sauce_rows.unwrap_or(screen.rows as usize);
    let cells = rows * columns;
    let mut data = std::mem::take(&mut screen.data);
    data.resize(cells, BLANK);
    data.truncate(cells);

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
        custom_colors: screen.unique_custom_colors(),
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
        sauce,
    }
}
