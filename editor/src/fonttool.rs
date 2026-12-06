//! The Font tool: types TheDraw font glyphs onto the canvas, with backspace and new line.

use crate::ops::Clip;
use crate::tools::Pt;
use crate::{Editor, Tool};
use libtextmode::palette::Rgb;
use libtextmode::tdf::{font_char_to_blocks, TdfFont};

#[derive(Debug, Clone, Copy)]
struct Stamped {
    x: i64,
    y: i64,
    columns: i64,
    rows: i64,
}

#[derive(Debug, Clone)]
pub struct FontTool {
    pub font: Option<TdfFont>,
    pub x: i64,
    pub y: i64,
    line_origin_x: i64,
    line_height: i64,
    fg: u8,
    bg: u8,
    fg_rgb: Option<Rgb>,
    bg_rgb: Option<Rgb>,
    history: Vec<Stamped>,
}

impl Default for FontTool {
    fn default() -> FontTool {
        FontTool {
            font: None,
            x: 0,
            y: 0,
            line_origin_x: 0,
            line_height: 0,
            fg: 7,
            bg: 0,
            fg_rgb: None,
            bg_rgb: None,
            history: Vec::new(),
        }
    }
}

impl FontTool {
    pub(crate) fn reset_history(&mut self) {
        self.history.clear();
    }
}

impl Editor {
    /// Choose the font glyphs are taken from (clears the backspace history).
    pub fn set_font(&mut self, font: Option<TdfFont>) {
        self.font_tool.font = font;
        self.font_tool.history.clear();
    }

    /// Colours used for outline and block fonts (colour fonts bring their own).
    pub fn set_font_colors(&mut self, fg: u8, bg: u8, fg_rgb: Option<Rgb>, bg_rgb: Option<Rgb>) {
        let f = &mut self.font_tool;
        f.fg = fg;
        f.bg = bg;
        f.fg_rgb = fg_rgb;
        f.bg_rgb = bg_rgb;
    }

    fn font_enabled(&self) -> bool {
        self.tool == Some(Tool::Font)
    }

    pub(crate) fn font_mouse_down(&mut self, p: Pt, legal: bool) {
        if !legal {
            return;
        }
        let f = &mut self.font_tool;
        f.x = p.x;
        f.y = p.y;
        f.line_origin_x = p.x;
        f.line_height = 0;
        f.history.clear();
    }

    pub fn font_stamp_char(&mut self, code: u8) {
        if !self.font_enabled() {
            return;
        }
        let Some(font) = self.font_tool.font.clone() else {
            return;
        };
        let spacing = if font.spacing == 0 {
            1
        } else {
            i64::from(font.spacing)
        };
        let Some(rows) = font.chars.get(&code) else {
            self.font_tool.x += spacing + 1;
            return;
        };
        let width = rows.iter().map(Vec::len).max().unwrap_or(0) as i64;
        let height = rows.len() as i64;
        if self.font_tool.x + width > self.doc.columns as i64 {
            self.font_tool.x = self.font_tool.line_origin_x;
            self.font_tool.y += height;
        }
        if self.font_tool.y + height > self.doc.rows as i64 {
            return;
        }
        let f = &self.font_tool;
        let stamp = font_char_to_blocks(
            rows,
            rows.len() as u8,
            f.fg,
            f.bg,
            font.kind == 2,
            f.fg_rgb,
            f.bg_rgb,
        );
        let clip = Clip {
            columns: stamp.columns,
            rows: stamp.rows,
            data: stamp.data,
            transparent: false,
            underneath: false,
            is_move: false,
        };
        let (x, y) = (self.font_tool.x, self.font_tool.y);
        self.place(&clip, x, y, false);
        let f = &mut self.font_tool;
        f.history.push(Stamped {
            x,
            y,
            columns: width,
            rows: height,
        });
        f.x += width + spacing;
        f.line_height = f.line_height.max(height);
    }

    pub fn font_backspace(&mut self) {
        if !self.font_enabled() {
            return;
        }
        let Some(last) = self.font_tool.history.pop() else {
            return;
        };
        self.erase(
            last.x,
            last.y,
            last.x + last.columns - 1,
            last.y + last.rows - 1,
        );
        self.font_tool.x = last.x;
        self.font_tool.y = last.y;
    }

    pub fn font_new_line(&mut self) {
        if !self.font_enabled() {
            return;
        }
        let f = &mut self.font_tool;
        f.x = f.line_origin_x;
        f.y += if f.line_height == 0 { 8 } else { f.line_height };
        f.line_height = 0;
        f.history.clear();
    }

    // ---- keyboard events as the keyboard delivers them (every interested tool sees them) ----

    /// A printable key: typed at the text cursor, or stamped as a glyph with the Font tool.
    pub fn key_typed_event(&mut self, code: u8) {
        self.key_typed(code);
        self.font_stamp_char(code);
    }

    pub fn backspace_event(&mut self) {
        self.backspace();
        self.font_backspace();
    }

    pub fn new_line_event(&mut self) {
        self.new_line();
        self.font_new_line();
    }
}
