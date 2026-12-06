//! The 48 px bar above the canvas, laid out like the legacy `toolbar.css`: the function keys
//! for the keyboard tool, the brush mode strip for the drawing tools and the sampled cell for
//! shifter / fill / sample.

use crate::chargrid::CharGrid;
use crate::menus::Cmd;
use crate::{color_image, App, CharTarget, Dialog, DARK_MID};
use eframe::egui::{
    self, epaint, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, TextureOptions, Vec2,
};
use libtextmode::document::{Document, BLANK};
use libtextmode::render;
use moebius2_editor::{Mode, Tool};

const BAR: f32 = 48.0;
const TEXT: f32 = 10.0;

/// A rounded rectangle filled with a vertical gradient.
fn gradient(p: &egui::Painter, r: Rect, top: Color32, bot: Color32, radius: [f32; 4]) {
    // radius order: top-left, top-right, bottom-right, bottom-left
    let mut pts: Vec<Pos2> = Vec::new();
    let corner = |c: Pos2, rad: f32, a0: f32, out: &mut Vec<Pos2>| {
        if rad <= 0.0 {
            out.push(c);
            return;
        }
        for i in 0..=4 {
            let a = a0 + i as f32 * std::f32::consts::FRAC_PI_2 / 4.0;
            out.push(c + Vec2::new(a.cos(), a.sin()) * rad);
        }
    };
    use std::f32::consts::PI;
    corner(
        r.left_top() + Vec2::splat(radius[0]),
        radius[0],
        PI,
        &mut pts,
    );
    corner(
        r.right_top() + Vec2::new(-radius[1], radius[1]),
        radius[1],
        PI * 1.5,
        &mut pts,
    );
    corner(
        r.right_bottom() - Vec2::splat(radius[2]),
        radius[2],
        0.0,
        &mut pts,
    );
    corner(
        r.left_bottom() + Vec2::new(radius[3], -radius[3]),
        radius[3],
        PI * 0.5,
        &mut pts,
    );
    let lerp = |y: f32| {
        let t = ((y - r.top()) / r.height().max(1.0)).clamp(0.0, 1.0);
        let m = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t) as u8;
        let (a, b) = (top.to_array(), bot.to_array());
        Color32::from_rgba_premultiplied(m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]), m(a[3], b[3]))
    };
    let mut mesh = epaint::Mesh::default();
    let centre = r.center();
    mesh.colored_vertex(centre, lerp(centre.y));
    for q in &pts {
        mesh.colored_vertex(*q, lerp(q.y));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(epaint::Shape::mesh(mesh));
}

/// What a laid-out element does when clicked.
#[derive(Clone, Copy)]
enum Act {
    None,
    Fkey(usize),
    FkeyLabel(usize),
    Mode(Mode),
    CustomBlock,
    ColorizeFg,
    ColorizeBg,
    PrevSet,
    NextSet,
    SizeDown,
    SizeUp,
}

enum Item {
    Gap(f32),
    Text {
        s: String,
        w: f32,
        act: Act,
        right_align_in: Option<f32>,
    },
    /// A glyph of the F-key strip texture with a 1 px black border.
    Fkey(usize),
    Button {
        label: Option<String>,
        custom: bool,
        selected: bool,
        ghosted: bool,
        radius: [f32; 4],
        sides: [bool; 4], // top, right, bottom, left
        act: Act,
        w: f32,
    },
    Chooser {
        num: String,
        left: Act,
        right: Act,
    },
    /// A flat colour square (sample tool) with the 1 px black canvas border.
    Swatch(Color32, Vec2),
    SampleBlock,
}

impl App {
    fn text_w(&self, ui: &egui::Ui, s: &str) -> f32 {
        ui.painter()
            .layout_no_wrap(s.to_string(), FontId::proportional(TEXT), Color32::WHITE)
            .size()
            .x
    }

    fn item_w(&self, it: &Item) -> f32 {
        match it {
            Item::Gap(w) => *w,
            Item::Text { w, .. } => *w,
            Item::Fkey(_) => 18.0,
            Item::Button { w, .. } => *w,
            Item::Chooser { .. } => 90.0,
            Item::Swatch(_, s) => s.x + 2.0,
            Item::SampleBlock => self.font.width as f32 * 2.0 + 2.0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn button_item(
        &self,
        ui: &egui::Ui,
        label: &str,
        selected: bool,
        ghosted: bool,
        radius: [f32; 4],
        sides: [bool; 4],
        act: Act,
    ) -> Item {
        let w = self.text_w(ui, label) + 24.0 + 2.0;
        Item::Button {
            label: Some(label.to_string()),
            custom: false,
            selected,
            ghosted,
            radius,
            sides,
            act,
            w,
        }
    }

    fn text_item(&self, ui: &egui::Ui, s: &str, act: Act) -> Item {
        Item::Text {
            w: self.text_w(ui, s),
            s: s.to_string(),
            act,
            right_align_in: None,
        }
    }

    fn layout_items(&self, ui: &egui::Ui) -> Vec<Item> {
        let mut v = Vec::new();
        match self.ed.tool {
            Some(Tool::Select) | None => {
                for i in 0..12 {
                    v.push(self.text_item(ui, &format!("F{}", i + 1), Act::FkeyLabel(i)));
                    v.push(self.text_item(ui, ": ", Act::None));
                    v.push(Item::Fkey(i));
                    v.push(Item::Gap(3.0));
                }
                v.push(Item::Chooser {
                    num: (self.ed.fkey_index + 1).to_string(),
                    left: Act::PrevSet,
                    right: Act::NextSet,
                });
            }
            Some(Tool::Shifter | Tool::Fill | Tool::Sample) => {
                let b = self
                    .ed
                    .at(self.ed.mouse.x, self.ed.mouse.y)
                    .unwrap_or(BLANK);
                let (fg, bg) = (self.block_color(&b, true), self.block_color(&b, false));
                let value = |ui: &egui::Ui, me: &App, s: String, w: f32| {
                    let _ = me;
                    let _ = ui;
                    Item::Text {
                        w,
                        s,
                        act: Act::None,
                        right_align_in: Some(w),
                    }
                };
                v.push(self.text_item(ui, "Code: ", Act::None));
                v.push(value(ui, self, b.code.to_string(), 16.0));
                v.push(Item::SampleBlock);
                v.push(self.text_item(ui, " Foreground: ", Act::None));
                v.push(value(ui, self, b.fg.to_string(), 8.0));
                v.push(Item::Swatch(fg, Vec2::new(16.0, 32.0)));
                v.push(self.text_item(ui, " Background: ", Act::None));
                v.push(value(ui, self, b.bg.to_string(), 8.0));
                v.push(Item::Swatch(bg, Vec2::new(16.0, 32.0)));
            }
            Some(Tool::Font) => {}
            Some(_) => {
                let m = self.ed.mode;
                let r = |tl: f32, tr: f32, br: f32, bl: f32| [tl, tr, br, bl];
                v.push(self.button_item(
                    ui,
                    "Half Block",
                    m == Mode::HalfBlock,
                    false,
                    r(4.0, 0.0, 0.0, 4.0),
                    [true, false, true, true],
                    Act::Mode(Mode::HalfBlock),
                ));
                v.push(Item::Button {
                    label: None,
                    custom: true,
                    selected: m == Mode::CustomBlock,
                    ghosted: false,
                    radius: [0.0; 4],
                    sides: [true, false, true, false],
                    act: Act::CustomBlock,
                    w: 24.0 + self.font.width as f32 + 2.0 + 2.0,
                });
                v.push(self.button_item(
                    ui,
                    "Shading",
                    m == Mode::ShadingBlock,
                    false,
                    [0.0; 4],
                    [true, false, true, false],
                    Act::Mode(Mode::ShadingBlock),
                ));
                v.push(self.button_item(
                    ui,
                    "Replace",
                    m == Mode::ReplaceColor,
                    false,
                    [0.0; 4],
                    [true, false, true, false],
                    Act::Mode(Mode::ReplaceColor),
                ));
                v.push(self.button_item(
                    ui,
                    "Blink",
                    m == Mode::Blink,
                    false,
                    [0.0; 4],
                    [true, false, true, false],
                    Act::Mode(Mode::Blink),
                ));
                let colorize = m == Mode::Colorize;
                v.push(self.button_item(
                    ui,
                    "Colorize",
                    colorize,
                    false,
                    r(0.0, 4.0, 4.0, 0.0),
                    [true, true, true, false],
                    Act::Mode(Mode::Colorize),
                ));
                v.push(Item::Gap(8.0));
                v.push(self.button_item(
                    ui,
                    "fg.",
                    self.ed.colorize_fg,
                    !colorize,
                    r(4.0, 0.0, 0.0, 4.0),
                    [true, false, true, true],
                    Act::ColorizeFg,
                ));
                v.push(self.button_item(
                    ui,
                    "bg.",
                    self.ed.colorize_bg,
                    !colorize,
                    r(0.0, 4.0, 4.0, 0.0),
                    [true, true, true, false],
                    Act::ColorizeBg,
                ));
                v.push(Item::Gap(8.0));
                v.push(Item::Chooser {
                    num: self.ed.brush_size.to_string(),
                    left: Act::SizeDown,
                    right: Act::SizeUp,
                });
            }
        }
        v
    }

    fn do_act(&mut self, act: Act, ui: &egui::Ui) {
        match act {
            Act::None => {}
            Act::Fkey(i) => self.ed.f_key_pressed(i),
            Act::FkeyLabel(i) => self.open_char_picker(ui.ctx(), CharTarget::Fkey(i)),
            Act::Mode(m) => self.ed.mode = m,
            Act::CustomBlock => {
                if self.ed.mode == Mode::CustomBlock {
                    self.open_char_picker(ui.ctx(), CharTarget::Custom);
                } else {
                    self.ed.mode = Mode::CustomBlock;
                }
            }
            Act::ColorizeFg => {
                self.ed.colorize_fg = !self.ed.colorize_fg;
                self.ed.mode = Mode::Colorize;
            }
            Act::ColorizeBg => {
                self.ed.colorize_bg = !self.ed.colorize_bg;
                self.ed.mode = Mode::Colorize;
            }
            Act::PrevSet => self.run(Cmd::PrevCharSet),
            Act::NextSet => self.run(Cmd::NextCharSet),
            Act::SizeDown => self.run(Cmd::BrushSmaller),
            Act::SizeUp => self.run(Cmd::BrushBigger),
        }
    }

    fn open_char_picker(&mut self, ctx: &egui::Context, target: CharTarget) {
        let d = &self.ed.doc;
        let grid = CharGrid::new(ctx, &d.font_name, d.use_9px_font, d.palette);
        self.dialog = Dialog::CharPick(target, Box::new(grid));
    }

    pub(crate) fn apply_char(&mut self, target: CharTarget, code: u8) {
        match target {
            CharTarget::Custom => {
                self.ed.custom_block_index = code;
                self.ed.mode = Mode::CustomBlock;
            }
            CharTarget::Fkey(i) => {
                let idx = self.ed.fkey_index;
                if let Some(set) = self.ed.fkey_sets.get_mut(idx) {
                    set[i] = code;
                }
                self.ed.change_fkeys(idx);
                self.prefs.fkeys = Some(self.ed.fkey_sets.clone());
                self.prefs.save();
                self.fkeys_key.2 = usize::MAX;
            }
        }
    }

    pub(crate) fn toolbar(&mut self, ui: &mut egui::Ui) {
        if self.ed.tool == Some(Tool::Font) {
            ui.painter().rect_filled(ui.max_rect(), 0.0, DARK_MID);
            return;
        }
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, DARK_MID);
        // The custom block preview and the sample block are re-rendered when they change.
        self.refresh_toolbar_textures();
        let items = self.layout_items(ui);
        let total: f32 = items.iter().map(|i| self.item_w(i)).sum();
        let mut x = (full.center().x - total / 2.0).max(full.left());
        let mut clicked: Option<Act> = None;
        let (gw, gh) = (self.font.width as f32, self.font.height as f32);
        for it in &items {
            let w = self.item_w(it);
            let cy = full.top() + BAR / 2.0;
            match it {
                Item::Gap(_) => {}
                Item::Text {
                    s,
                    act,
                    right_align_in,
                    ..
                } => {
                    let rect = Rect::from_min_size(Pos2::new(x, full.top()), Vec2::new(w, BAR));
                    let resp = ui.interact(
                        rect,
                        ui.make_persistent_id(("t", x as i32)),
                        if matches!(act, Act::None) {
                            Sense::hover()
                        } else {
                            Sense::click()
                        },
                    );
                    let hot = !matches!(act, Act::None);
                    let alpha = if hot && resp.hovered() {
                        153
                    } else if hot {
                        51
                    } else {
                        77
                    };
                    let color = Color32::from_white_alpha(alpha);
                    let (pos, align) = if right_align_in.is_some() {
                        (Pos2::new(rect.right(), cy), Align2::RIGHT_CENTER)
                    } else {
                        (Pos2::new(rect.left(), cy), Align2::LEFT_CENTER)
                    };
                    let galley =
                        ui.painter()
                            .text(pos, align, s, FontId::proportional(TEXT), color);
                    if hot {
                        // "F1" is drawn underlined (a 1 px bottom border) in the legacy toolbar.
                        let y = galley.bottom() + 1.0;
                        ui.painter().line_segment(
                            [Pos2::new(galley.left(), y), Pos2::new(galley.right(), y)],
                            Stroke::new(1.0, color),
                        );
                    }
                    if resp.clicked() {
                        clicked = Some(*act);
                    }
                }
                Item::Fkey(i) => {
                    let rect =
                        Rect::from_center_size(Pos2::new(x + 9.0, cy), Vec2::new(18.0, 34.0));
                    let resp = ui.interact(rect, ui.make_persistent_id(("f", *i)), Sense::click());
                    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
                    let inner = rect.shrink(1.0);
                    let u0 = *i as f32 / 12.0;
                    ui.painter().image(
                        self.fkeys.id(),
                        inner,
                        Rect::from_min_max(Pos2::new(u0, 0.0), Pos2::new(u0 + 1.0 / 12.0, 1.0)),
                        Color32::WHITE,
                    );
                    if resp.clicked() {
                        clicked = Some(Act::Fkey(*i));
                    }
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                }
                Item::Button {
                    label,
                    custom,
                    selected,
                    ghosted,
                    radius,
                    sides,
                    act,
                    ..
                } => {
                    let rect =
                        Rect::from_min_size(Pos2::new(x, full.top() + 8.0), Vec2::new(w, 32.0));
                    let resp =
                        ui.interact(rect, ui.make_persistent_id(("b", x as i32)), Sense::click());
                    let fade = if *ghosted { 0.4 } else { 1.0 };
                    let mul = |c: Color32| c.gamma_multiply(fade);
                    let (top, bot) = if *selected {
                        (
                            Color32::from_rgba_unmultiplied(96, 108, 136, 153),
                            Color32::from_rgba_unmultiplied(83, 96, 127, 153),
                        )
                    } else {
                        (Color32::from_rgb(34, 37, 43), Color32::from_rgb(30, 31, 35))
                    };
                    gradient(ui.painter(), rect, mul(top), mul(bot), *radius);
                    let border = mul(if *selected {
                        Color32::from_white_alpha(102)
                    } else {
                        Color32::from_black_alpha(153)
                    });
                    let st = Stroke::new(1.0, border);
                    let p = ui.painter();
                    if sides[0] {
                        p.line_segment([rect.left_top(), rect.right_top()], st);
                    }
                    if sides[2] {
                        p.line_segment([rect.left_bottom(), rect.right_bottom()], st);
                    }
                    if sides[3] {
                        p.line_segment([rect.left_top(), rect.left_bottom()], st);
                    }
                    if sides[1] {
                        p.line_segment([rect.right_top(), rect.right_bottom()], st);
                    }
                    let text_col = mul(Color32::from_white_alpha(if *selected { 204 } else { 77 }));
                    if let Some(l) = label {
                        p.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            l,
                            FontId::proportional(TEXT),
                            text_col,
                        );
                    }
                    if *custom {
                        let c =
                            Rect::from_center_size(rect.center(), Vec2::new(gw + 2.0, gh + 2.0));
                        p.rect_filled(c, 0.0, Color32::BLACK);
                        p.image(
                            self.custom_tex.id(),
                            c.shrink(1.0),
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE.gamma_multiply(fade),
                        );
                    }
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        clicked = Some(*act);
                    }
                }
                Item::Chooser { num, left, right } => {
                    for (k, act) in [(0.0, *left), (60.0, *right)] {
                        let rect =
                            Rect::from_min_size(Pos2::new(x + k, full.top()), Vec2::new(30.0, BAR));
                        let resp = ui.interact(
                            rect,
                            ui.make_persistent_id(("c", x as i32, k as i32)),
                            Sense::click(),
                        );
                        let tex = if k > 0.0 {
                            &self.arrow_right
                        } else {
                            &self.arrow_left
                        };
                        let icon = Rect::from_center_size(rect.center(), Vec2::new(15.0, 24.0));
                        ui.painter().image(
                            tex.id(),
                            icon,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE.gamma_multiply(0.7),
                        );
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            clicked = Some(act);
                        }
                    }
                    ui.painter().text(
                        Pos2::new(x + 45.0, cy),
                        Align2::CENTER_CENTER,
                        num,
                        FontId::proportional(20.0),
                        Color32::from_white_alpha(77),
                    );
                }
                Item::Swatch(c, size) => {
                    let rect = Rect::from_center_size(
                        Pos2::new(x + (size.x + 2.0) / 2.0, cy),
                        *size + Vec2::splat(2.0),
                    );
                    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
                    ui.painter().rect_filled(rect.shrink(1.0), 0.0, *c);
                }
                Item::SampleBlock => {
                    let size = Vec2::new(gw * 2.0, gh * 2.0);
                    let rect = Rect::from_center_size(
                        Pos2::new(x + (size.x + 2.0) / 2.0, cy),
                        size + Vec2::splat(2.0),
                    );
                    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
                    ui.painter().image(
                        self.sample_tex.id(),
                        rect.shrink(1.0),
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            }
            x += w;
        }
        if let Some(a) = clicked {
            self.do_act(a, ui);
        }
    }

    fn refresh_toolbar_textures(&mut self) {
        let mut d = Document::new(1, 1);
        d.palette = self.ed.doc.palette;
        d.font_name = self.ed.doc.font_name.clone();
        d.use_9px_font = self.ed.doc.use_9px_font;
        match self.ed.tool {
            Some(Tool::Shifter | Tool::Fill | Tool::Sample) => {
                let b = self
                    .ed
                    .at(self.ed.mouse.x, self.ed.mouse.y)
                    .unwrap_or(BLANK);
                d.data[0] = b;
                let img = render::render(&d, &self.font, self.render_mode());
                self.sample_tex
                    .set(color_image(&img), TextureOptions::NEAREST);
            }
            Some(Tool::Select | Tool::Font) | None => {}
            Some(_) => {
                let c = self.ed.colors;
                d.data[0] = libtextmode::document::Block {
                    code: self.ed.custom_block_index,
                    fg: c.fg,
                    bg: c.bg,
                    fg_rgb: c.fg_rgb,
                    bg_rgb: c.bg_rgb,
                    fg_idx: c.fg_idx,
                    bg_idx: c.bg_idx,
                };
                let img = render::render(&d, &self.font, render::Mode::Ice);
                self.custom_tex
                    .set(color_image(&img), TextureOptions::NEAREST);
            }
        }
    }
}
