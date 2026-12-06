//! A look-and-feel mock-up of the Moebius2 editor window, to judge how egui feels next to the
//! Electron client. Layout, sizes and colours follow `app/css/document.css` and `global.css`.
//! Drawing is deliberately minimal (brush paints one character per cell) so the canvas can be
//! judged for speed and feel; nothing here is the real editor.

use eframe::egui::{
    self, Align, Color32, ColorImage, FontData, FontDefinitions, FontFamily, FontId, Layout, Pos2,
    Rect, RichText, Sense, Stroke, TextureHandle, TextureOptions, Vec2,
};
use libtextmode::document::{Block, Document};
use libtextmode::formats::{self, Format};
use libtextmode::{png, render};
use std::path::Path;

// ---- colours from the app's CSS ----
const DARK_MID: Color32 = Color32::from_rgb(41, 44, 51); // --dark-mid-color
const DARK_BORDER: Color32 = Color32::from_rgb(30, 31, 35); // --dark-border-color
const DARK_VIEW: Color32 = Color32::from_rgb(34, 37, 43); // --dark-view-color
const TEXT: Color32 = Color32::from_rgb(204, 204, 204); // #ccc
const TEXT_DIM: Color32 = Color32::from_rgb(170, 170, 170);

const SIDEBAR: f32 = 48.0;
const TOOLBAR: f32 = 48.0;
const STATUSBAR: f32 = 22.0;
const PREVIEW: f32 = 300.0;
const LAYERS_PANEL: f32 = 250.0;

const SAMPLE: &[u8] = include_bytes!("../assets/sample.ans");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Select,
    Brush,
    Shifter,
    Line,
    Rectangle,
    Shading,
    Fill,
    Sample,
    Text,
    Move,
}

const TOOLS: [(Tool, &str); 10] = [
    (Tool::Select, "Selection"),
    (Tool::Brush, "Freehand"),
    (Tool::Shifter, "Character brush"),
    (Tool::Line, "Line"),
    (Tool::Rectangle, "Rectangle"),
    (Tool::Shading, "Shading brush"),
    (Tool::Fill, "Fill"),
    (Tool::Sample, "Sample"),
    (Tool::Text, "Text / TDF"),
    (Tool::Move, "Move"),
];

struct App {
    doc: Document,
    font: render::Font,
    canvas: TextureHandle,
    fkeys: TextureHandle,
    icons: Vec<(Tool, TextureHandle)>,
    dirty: bool,
    tool: Tool,
    fg: u8,
    bg: u8,
    fkey_set: usize,
    fkey_char: usize,
    zoom: f32,
    hover: Option<(usize, usize)>,
    palette: [Color32; 16],
    chat_input: String,
    blend: usize,
    opacity: f32,
    last_paint_ms: f32,
}

fn color_image(img: &png::Image) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.rgba)
}

fn load_icon(ctx: &egui::Context, name: &str, bytes: &[u8]) -> TextureHandle {
    let img = png::decode(bytes).expect("icon");
    ctx.load_texture(name, color_image(&img), TextureOptions::LINEAR)
}

/// Roboto is in the app's CSS font stack; use it when it is installed, otherwise egui's default.
fn install_fonts(ctx: &egui::Context) {
    let candidates = [
        "/usr/share/fonts/TTF/Roboto-Regular.ttf",
        "/usr/share/fonts/truetype/roboto/Roboto-Regular.ttf",
        "/usr/share/fonts/roboto/Roboto-Regular.ttf",
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = FontDefinitions::default();
            fonts.font_data.insert("ui".into(), FontData::from_owned(bytes).into());
            fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "ui".into());
            ctx.set_fonts(fonts);
            return;
        }
    }
}

fn install_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = DARK_MID;
    v.window_fill = Color32::from_rgb(30, 32, 40); // #1e2028 as in the font picker dialog
    v.extreme_bg_color = DARK_VIEW;
    v.faint_bg_color = Color32::from_white_alpha(8);
    v.override_text_color = Some(TEXT);
    v.window_stroke = Stroke::new(1.0, Color32::from_white_alpha(38));
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, DARK_BORDER);
    v.widgets.inactive.bg_fill = Color32::from_white_alpha(25);
    v.widgets.inactive.weak_bg_fill = Color32::from_white_alpha(25);
    v.widgets.hovered.bg_fill = Color32::from_white_alpha(46);
    v.widgets.hovered.weak_bg_fill = Color32::from_white_alpha(46);
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(96, 130, 200, 90);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(6.0, 4.0);
        s.spacing.button_padding = Vec2::new(8.0, 3.0);
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(12.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(12.0));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(11.0));
    });
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> App {
        let ctx = &cc.egui_ctx;
        install_fonts(ctx);
        install_style(ctx);
        let doc = match std::env::args().nth(1) {
            Some(path) => {
                let bytes = std::fs::read(&path).expect("cannot read file");
                formats::read(&bytes, Format::from_path(Path::new(&path)), None).expect("cannot open file")
            }
            None => formats::read(SAMPLE, Format::Ansi, None).expect("sample"),
        };
        let font = render::Font::for_document(&doc);
        let canvas = ctx.load_texture("canvas", ColorImage::example(), TextureOptions::NEAREST);
        let fkeys = ctx.load_texture("fkeys", ColorImage::example(), TextureOptions::NEAREST);
        let icons = [
            (Tool::Select, "select"),
            (Tool::Brush, "brush"),
            (Tool::Shifter, "shifter"),
            (Tool::Line, "line"),
            (Tool::Rectangle, "rectangle"),
            (Tool::Fill, "fill"),
            (Tool::Sample, "sample"),
        ]
        .into_iter()
        .map(|(t, n)| {
            let bytes: &[u8] = match n {
                "select" => include_bytes!("../assets/icons/select.png"),
                "brush" => include_bytes!("../assets/icons/brush.png"),
                "shifter" => include_bytes!("../assets/icons/shifter.png"),
                "line" => include_bytes!("../assets/icons/line.png"),
                "rectangle" => include_bytes!("../assets/icons/rectangle.png"),
                "fill" => include_bytes!("../assets/icons/fill.png"),
                _ => include_bytes!("../assets/icons/sample.png"),
            };
            (t, load_icon(ctx, n, bytes))
        })
        .collect();
        let pal = render::display_palette(&doc);
        let mut palette = [Color32::BLACK; 16];
        for (i, c) in pal.iter().enumerate() {
            palette[i] = Color32::from_rgb(c.r, c.g, c.b);
        }
        let mut app = App {
            doc,
            font,
            canvas,
            fkeys,
            icons,
            dirty: true,
            tool: Tool::Select,
            fg: 7,
            bg: 0,
            fkey_set: 6,
            fkey_char: 0,
            zoom: 1.25,
            hover: None,
            palette,
            chat_input: String::new(),
            blend: 0,
            opacity: 100.0,
            last_paint_ms: 0.0,
        };
        app.refresh_fkeys();
        app
    }

    fn mode(&self) -> render::Mode {
        if self.doc.ice_colors {
            render::Mode::Ice
        } else {
            render::Mode::BlinkOff
        }
    }

    fn refresh_canvas(&mut self) {
        let t = std::time::Instant::now();
        let img = render::render(&self.doc, &self.font, self.mode());
        self.canvas.set(color_image(&img), TextureOptions::NEAREST);
        self.last_paint_ms = t.elapsed().as_secs_f32() * 1000.0;
        self.dirty = false;
    }

    const FKEY_CHARS: [u8; 12] = [176, 177, 178, 219, 223, 220, 221, 222, 254, 250, 32, 32];

    fn refresh_fkeys(&mut self) {
        let mut d = Document::new(12, 1);
        for (i, &code) in Self::FKEY_CHARS.iter().enumerate() {
            d.data[i] = Block { code, fg: self.fg, bg: self.bg, ..d.data[i] };
        }
        let img = render::render(&d, &self.font, render::Mode::Ice);
        self.fkeys.set(color_image(&img), TextureOptions::NEAREST);
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                let _ = ui.button("New");
                let _ = ui.button("Open…");
                let _ = ui.button("Save");
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                let _ = ui.button("Undo");
                let _ = ui.button("Redo");
                ui.separator();
                let _ = ui.button("Cut");
                let _ = ui.button("Copy");
                let _ = ui.button("Paste");
            });
            ui.menu_button("Selection", |ui| {
                let _ = ui.button("Select All");
                let _ = ui.button("Flip Horizontal");
            });
            ui.menu_button("Colors", |ui| {
                let _ = ui.button("Next Foreground Color");
                let _ = ui.button("Previous Foreground Color");
            });
            ui.menu_button("View", |ui| {
                if ui.button("Zoom In").clicked() {
                    self.zoom = (self.zoom * 1.25).min(8.0);
                }
                if ui.button("Zoom Out").clicked() {
                    self.zoom = (self.zoom / 1.25).max(0.25);
                }
                if ui.button("Actual Size").clicked() {
                    self.zoom = 1.0;
                }
            });
            ui.menu_button("Layer", |ui| {
                let _ = ui.button("New Layer");
            });
            ui.menu_button("Font", |ui| {
                let _ = ui.button("IBM VGA");
            });
            ui.menu_button("Network", |ui| {
                let _ = ui.button("Connect to Server…");
            });
            ui.menu_button("Debug", |ui| {
                let _ = ui.button("Toggle Developer Tools");
            });
            ui.menu_button("Help", |ui| {
                let _ = ui.button("About Moebius²");
            });
        });
    }

    /// 48 px sidebar: colour swatch, 2x8 palette, tool column.
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        // foreground / background swatch (the top-left corner of the window)
        let (rect, _) = ui.allocate_exact_size(Vec2::new(SIDEBAR, TOOLBAR), Sense::hover());
        let p = ui.painter();
        p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(10.0, 12.0), Vec2::splat(24.0)).translate(Vec2::new(8.0, 8.0)), 0.0, self.palette[usize::from(self.bg)]);
        p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(4.0, 4.0), Vec2::splat(24.0)), 0.0, self.palette[usize::from(self.fg)]);
        // palette: two columns, row r holds colour r and r+8
        for r in 0..8usize {
            ui.horizontal(|ui| {
                for c in 0..2usize {
                    let idx = r + c * 8;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                    ui.painter().rect_filled(rect, 0.0, self.palette[idx]);
                    if resp.clicked() {
                        self.fg = idx as u8;
                        self.refresh_fkeys();
                    }
                    if resp.secondary_clicked() {
                        self.bg = idx as u8;
                        self.refresh_fkeys();
                    }
                }
            });
        }
        ui.add_space(6.0);
        for (tool, name) in TOOLS {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(SIDEBAR, 36.0), Sense::click());
            if self.tool == tool {
                ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(160));
            } else if resp.hovered() {
                ui.painter().rect_filled(rect, 0.0, Color32::from_white_alpha(20));
            }
            let icon = Rect::from_center_size(rect.center(), Vec2::splat(24.0));
            if let Some((_, tex)) = self.icons.iter().find(|(t, _)| *t == tool) {
                ui.painter().image(tex.id(), icon, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            } else {
                match tool {
                    Tool::Text => {
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Aa", FontId::proportional(17.0), TEXT);
                    }
                    Tool::Shading => {
                        ui.painter().circle_stroke(icon.center(), 10.0, Stroke::new(2.0, TEXT));
                        ui.painter().circle_filled(icon.center() + Vec2::new(-3.0, 0.0), 7.0, TEXT);
                    }
                    _ => {
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "✥", FontId::proportional(18.0), Color32::from_gray(110));
                    }
                }
            }
            if resp.on_hover_text(name).clicked() {
                self.tool = tool;
            }
        }
    }

    /// F-key strip: "F1:" label with the character it draws, then the character-set switcher.
    fn fkey_bar(&mut self, ui: &mut egui::Ui) {
        ui.painter().rect_filled(ui.max_rect(), 0.0, DARK_MID);
        ui.horizontal_centered(|ui| {
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 4.0;
            for i in 0..12usize {
                ui.label(RichText::new(format!("F{}:", i + 1)).size(11.0).color(Color32::from_gray(110)));
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(16.0, 32.0), Sense::click());
                let u0 = i as f32 / 12.0;
                ui.painter().image(self.fkeys.id(), rect, Rect::from_min_max(Pos2::new(u0, 0.0), Pos2::new(u0 + 1.0 / 12.0, 1.0)), Color32::WHITE);
                if self.fkey_char == i {
                    ui.painter().rect_stroke(rect.expand(1.0), 0.0, Stroke::new(1.0, Color32::from_white_alpha(90)), egui::StrokeKind::Outside);
                }
                if resp.clicked() {
                    self.fkey_char = i;
                }
                ui.add_space(6.0);
            }
            if ui.small_button("◀").clicked() {
                self.fkey_set = self.fkey_set.saturating_sub(1);
            }
            ui.label(RichText::new(self.fkey_set.to_string()).size(18.0).color(Color32::from_gray(150)));
            if ui.small_button("▶").clicked() {
                self.fkey_set += 1;
            }
        });
    }

    fn right_panel(&mut self, ui: &mut egui::Ui, view: Rect) {
        // preview / minimap
        let aspect = self.doc.rows as f32 / self.doc.columns.max(1) as f32;
        let w = ui.available_width();
        let h = (w * aspect).min(ui.available_height() - LAYERS_PANEL - 10.0).max(40.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
        ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
        let shown = Rect::from_min_size(rect.min, Vec2::new((h / aspect).min(w), h));
        ui.painter().image(self.canvas.id(), shown, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        let img_w = self.doc.columns as f32 * self.font.width as f32 * self.zoom;
        let img_h = self.doc.rows as f32 * self.font.height as f32 * self.zoom;
        let vp = Rect::from_min_size(
            shown.min + Vec2::new(0.0, 0.0),
            Vec2::new((view.width() / img_w).min(1.0) * shown.width(), (view.height() / img_h).min(1.0) * shown.height()),
        );
        ui.painter().rect_stroke(vp, 0.0, Stroke::new(1.0, Color32::from_white_alpha(160)), egui::StrokeKind::Inside);

        // layers panel anchored to the bottom
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.set_height(LAYERS_PANEL);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Layers").strong().size(11.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for glyph in ["×", "⊞", "⊕", "▼", "▲", "+"] {
                        let _ = ui.small_button(glyph);
                    }
                });
            });
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("blend").selected_text(["Normal", "Multiply", "Screen", "Overlay"][self.blend]).show_ui(ui, |ui| {
                    for (i, n) in ["Normal", "Multiply", "Screen", "Overlay"].iter().enumerate() {
                        ui.selectable_value(&mut self.blend, i, *n);
                    }
                });
                ui.add(egui::Slider::new(&mut self.opacity, 0.0..=100.0).show_value(false));
                ui.label(format!("{:.0} %", self.opacity));
            });
            ui.separator();
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                let mut shown = true;
                ui.horizontal(|ui| {
                    ui.checkbox(&mut shown, "");
                    ui.label("Background");
                });
            });
        });
    }

    fn chat(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_top(|ui| {
            ui.allocate_ui(Vec2::new(150.0, ui.available_height()), |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("●").color(Color32::from_rgb(60, 190, 90)).size(9.0));
                    ui.label("MeaTLoTioN <grAvY>");
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.vertical_centered(|ui| ui.label(RichText::new("Sun Dec 06 2026").color(TEXT_DIM)));
                for (t, who, msg) in [("", "", "MeaTLoTioN has joined"), ("10:20", "MeaTLoTioN <grAvY>", "Sending a message"), ("10:22", "MeaTLoTioN <grAvY>", "hi back")] {
                    ui.horizontal(|ui| {
                        if who.is_empty() {
                            ui.label(RichText::new(msg).color(TEXT_DIM));
                        } else {
                            ui.label(RichText::new(t).color(Color32::from_gray(90)));
                            ui.label(RichText::new(who).color(TEXT_DIM));
                            ui.label(RichText::new(msg).color(Color32::WHITE));
                        }
                    });
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.chat_input).desired_width(f32::INFINITY).hint_text("Send a message"));
                });
            });
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            let dim = |s: &str| RichText::new(s.to_string()).size(11.0).color(TEXT_DIM);
            ui.label(dim("Letter Spacing Off"));
            ui.label(dim(if self.doc.ice_colors { "iCE Colors On" } else { "iCE Colors Off" }));
            ui.label(dim(if self.doc.has_extended_colors() { "256 Colors On" } else { "256 Colors Off" }));
            ui.label(dim("Legacy Off"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let pos = self.hover.map_or("Ln 1, Col 1".to_string(), |(x, y)| format!("Ln {}, Col {}", y + 1, x + 1));
                ui.label(dim(&pos));
                ui.add_space(24.0);
                ui.label(dim(&self.doc.font_name.clone()));
                ui.add_space(120.0);
                ui.label(dim(&format!("{} Columns × {} Rows   (canvas repaint {:.2} ms)", self.doc.columns, self.doc.rows, self.last_paint_ms)));
            });
        });
    }

    fn canvas_area(&mut self, ui: &mut egui::Ui) -> Rect {
        let (cw, ch) = (self.font.width as f32, self.font.height as f32);
        let size = Vec2::new(self.doc.columns as f32 * cw, self.doc.rows as f32 * ch) * self.zoom;
        let out = egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
            ui.painter().image(self.canvas.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_white_alpha(60)), egui::StrokeKind::Outside);
            self.hover = None;
            if let Some(pos) = resp.hover_pos().or(resp.interact_pointer_pos()) {
                let cell = ((pos - rect.min) / (Vec2::new(cw, ch) * self.zoom)).floor();
                let (x, y) = (cell.x as isize, cell.y as isize);
                if x >= 0 && y >= 0 && (x as usize) < self.doc.columns && (y as usize) < self.doc.rows {
                    let (x, y) = (x as usize, y as usize);
                    self.hover = Some((x, y));
                    let c = Rect::from_min_size(rect.min + Vec2::new(x as f32 * cw, y as f32 * ch) * self.zoom, Vec2::new(cw, ch) * self.zoom);
                    ui.painter().rect_stroke(c, 0.0, Stroke::new(1.0, Color32::from_white_alpha(120)), egui::StrokeKind::Inside);
                    let painting = resp.dragged_by(egui::PointerButton::Primary) || resp.clicked();
                    if painting && matches!(self.tool, Tool::Brush | Tool::Shifter | Tool::Shading) {
                        let code = Self::FKEY_CHARS[self.fkey_char];
                        self.doc.data[y * self.doc.columns + x] = Block { code, fg: self.fg, bg: self.bg, ..self.doc.data[0] };
                        self.dirty = true;
                    }
                }
            }
            if resp.hovered() {
                let scroll = ui.input(|i| i.zoom_delta());
                if scroll != 1.0 {
                    self.zoom = (self.zoom * scroll).clamp(0.25, 8.0);
                }
            }
        });
        out.inner_rect
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        if self.dirty {
            self.refresh_canvas();
        }
        let flat = |c: Color32| egui::Frame::new().fill(c).stroke(Stroke::new(1.0, DARK_BORDER));
        egui::Panel::top("menu").frame(egui::Frame::new().fill(Color32::from_rgb(34, 36, 42)).inner_margin(2.0)).show(root, |ui| self.menu_bar(ui));
        egui::Panel::bottom("status").exact_size(STATUSBAR).frame(flat(DARK_MID)).show(root, |ui| self.status_bar(ui));
        egui::Panel::bottom("chat").resizable(true).default_size(130.0).size_range(60.0..=400.0).frame(flat(DARK_MID).inner_margin(4.0)).show(root, |ui| self.chat(ui));
        egui::Panel::left("sidebar").exact_size(SIDEBAR).resizable(false).frame(flat(DARK_MID).inner_margin(0.0)).show(root, |ui| self.sidebar(ui));
        let screen = ctx.content_rect();
        egui::Panel::right("right").exact_size(PREVIEW).resizable(false).frame(flat(DARK_MID).inner_margin(6.0)).show(root, |ui| {
            let view = Rect::from_min_size(screen.min, Vec2::new(screen.width() - SIDEBAR - PREVIEW, screen.height() - 200.0));
            self.right_panel(ui, view);
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(DARK_VIEW)).show(root, |ui| {
            egui::Panel::top("fkeys").exact_size(TOOLBAR).frame(egui::Frame::new()).show(ui, |ui| self.fkey_bar(ui));
            self.canvas_area(ui);
        });
        if self.dirty {
            ctx.request_repaint();
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1500.0, 900.0]).with_title("Moebius² (egui mock-up)"),
        ..Default::default()
    };
    eframe::run_native("Moebius² (egui mock-up)", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
