//! Layer blending, ported from `blend.js`.

use crate::document::Block;
use crate::palette::{palette_256, Rgb};

pub const NORMAL: &str = "normal";

fn block_rgb(
    pal: &[Rgb; 256],
    index16: u8,
    idx: Option<u32>,
    rgb: Option<Rgb>,
    ext: bool,
    fallback: Rgb,
) -> Rgb {
    if ext {
        if let Some(c) = rgb {
            return c;
        }
        if let Some(i) = idx {
            if let Some(c) = pal.get(i as usize) {
                return *c;
            }
        }
    }
    pal.get(usize::from(index16)).copied().unwrap_or(fallback)
}

/// `Math.round` for the non-negative values used here.
fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn lerp(a: u8, b: f64, t: f64) -> u8 {
    round(f64::from(a) + (b - f64::from(a)) * t).clamp(0.0, 255.0) as u8
}

fn blend_channel(top: u8, bot: u8, mode: &str) -> f64 {
    let (t, b) = (f64::from(top), f64::from(bot));
    match mode {
        "multiply" => round(t * b / 255.0),
        "screen" => 255.0 - round((255.0 - t) * (255.0 - b) / 255.0),
        "overlay" => {
            if bot < 128 {
                round(2.0 * t * b / 255.0)
            } else {
                255.0 - round(2.0 * (255.0 - t) * (255.0 - b) / 255.0)
            }
        }
        _ => t,
    }
}

fn blend_rgb(top: Rgb, bot: Rgb, opacity: f64, mode: &str) -> Rgb {
    Rgb {
        r: lerp(bot.r, blend_channel(top.r, bot.r, mode), opacity),
        g: lerp(bot.g, blend_channel(top.g, bot.g, mode), opacity),
        b: lerp(bot.b, blend_channel(top.b, bot.b, mode), opacity),
    }
}

fn nearest(pal: &[Rgb], rgb: Rgb) -> usize {
    let (mut best, mut best_d) = (0, i64::MAX);
    for (i, p) in pal.iter().enumerate() {
        let d = (i64::from(rgb.r) - i64::from(p.r)).pow(2)
            + (i64::from(rgb.g) - i64::from(p.g)).pow(2)
            + (i64::from(rgb.b) - i64::from(p.b)).pow(2);
        if d < best_d {
            best_d = d;
            best = i;
        }
    }
    best
}

/// Composite `top` over `bot` (either may be an empty cell).
pub fn composite_block(
    top: Option<Block>,
    bot: Option<Block>,
    opacity: f64,
    mode: &str,
    extended: bool,
) -> Option<Block> {
    let (Some(top), Some(bot)) = (top, bot) else {
        return top.or(bot);
    };
    if opacity >= 1.0 && mode == NORMAL {
        return Some(top);
    }
    let pal = palette_256();
    let code = if opacity >= 0.5 { top.code } else { bot.code };
    let white = Rgb {
        r: 170,
        g: 170,
        b: 170,
    };
    let black = Rgb { r: 0, g: 0, b: 0 };
    let top_fg = block_rgb(&pal, top.fg, top.fg_idx, top.fg_rgb, extended, white);
    let top_bg = block_rgb(&pal, top.bg, top.bg_idx, top.bg_rgb, extended, black);
    let bot_fg = block_rgb(&pal, bot.fg, bot.fg_idx, bot.fg_rgb, extended, white);
    let bot_bg = block_rgb(&pal, bot.bg, bot.bg_idx, bot.bg_rgb, extended, black);
    let fg = blend_rgb(top_fg, bot_fg, opacity, mode);
    let bg = blend_rgb(top_bg, bot_bg, opacity, mode);
    let mut out = Block {
        code,
        fg: nearest(&pal[..16], fg) as u8,
        bg: nearest(&pal[..16], bg) as u8,
        fg_rgb: None,
        bg_rgb: None,
        fg_idx: None,
        bg_idx: None,
    };
    if extended {
        out.fg_rgb = Some(fg);
        out.bg_rgb = Some(bg);
        out.fg_idx = Some(nearest(&pal, fg) as u32);
        out.bg_idx = Some(nearest(&pal, bg) as u32);
    }
    Some(out)
}
