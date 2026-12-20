//! The Moebius² editor window. All editing behaviour lives in `moebius2-editor` (tested against
//! the legacy JavaScript); this file only turns egui input into editor calls and draws the result.
//! Layout, sizes and colours follow `app/css/document.css` and `global.css`.

// No console window behind the editor on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod animation;
mod backup;
mod chargrid;
mod colordialogs;
mod discord;
mod filebrowser;
mod filepicker;
mod font_menu;
mod fontpicker;
mod input;
mod layers;
mod menus;
mod online;
mod passwords;
mod popup;
mod prefs;
mod prefsdialog;
mod splash;
mod tiled;
mod toolbar;
mod update;

use eframe::egui::{
    self, Align, Color32, ColorImage, FontData, FontDefinitions, FontFamily, FontId, Layout, Pos2,
    Rect, RichText, Sense, Stroke, TextureHandle, TextureOptions, Vec2,
};
use libtextmode::document::{Block, Document, PaletteKind, BLANK};
use libtextmode::formats::{self, Format};
use libtextmode::json::Value;
use libtextmode::palette::Rgb;
use libtextmode::{png, render};
use moebius2_editor::{CursorMode, Editor, PointerOutcome, Session, Tool};
use std::path::Path;
use std::time::Instant;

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

/// The legacy defaults (`prefs.js`): twenty sets of twelve characters.
const DEFAULT_FKEYS: [[u8; 12]; 20] = [
    [218, 191, 192, 217, 196, 179, 195, 180, 193, 194, 32, 32],
    [201, 187, 200, 188, 205, 186, 204, 185, 202, 203, 32, 32],
    [213, 184, 212, 190, 205, 179, 198, 181, 207, 209, 32, 32],
    [214, 183, 211, 189, 196, 186, 199, 182, 208, 210, 32, 32],
    [197, 206, 216, 215, 232, 232, 155, 156, 153, 239, 32, 32],
    [176, 177, 178, 219, 223, 220, 221, 222, 254, 250, 32, 32],
    [1, 2, 3, 4, 5, 6, 240, 14, 15, 32, 32, 32],
    [24, 25, 30, 31, 16, 17, 18, 29, 20, 21, 32, 32],
    [174, 175, 242, 243, 169, 170, 253, 246, 171, 172, 32, 32],
    [227, 241, 244, 245, 234, 157, 228, 248, 251, 252, 32, 32],
    [224, 225, 226, 229, 230, 231, 235, 236, 237, 238, 32, 32],
    [128, 135, 165, 164, 152, 159, 247, 249, 173, 168, 32, 32],
    [131, 132, 133, 160, 166, 134, 142, 143, 145, 146, 32, 32],
    [136, 137, 138, 130, 144, 140, 139, 141, 161, 158, 32, 32],
    [147, 148, 149, 162, 167, 150, 129, 151, 163, 154, 32, 32],
    [47, 92, 40, 41, 123, 125, 91, 93, 96, 39, 32, 32],
    [32; 12],
    [32; 12],
    [32; 12],
    [32; 12],
];

/// Sidebar buttons: the tool, an optional second tool for the right half of the button (the
/// rectangle and ellipse icons show outline on the left and filled on the right), and the tooltip.
const TOOLS: [(Tool, Option<Tool>, &str); 9] = [
    (Tool::Select, None, "Selection"),
    (Tool::Brush, None, "Freehand"),
    (Tool::Shifter, None, "Character brush"),
    (Tool::Line, None, "Line"),
    (
        Tool::RectangleOutline,
        Some(Tool::RectangleFilled),
        "Rectangle: left outline, right filled",
    ),
    (
        Tool::EllipseOutline,
        Some(Tool::EllipseFilled),
        "Ellipse: left outline, right filled",
    ),
    (Tool::Fill, None, "Fill"),
    (Tool::Sample, None, "Sample"),
    (Tool::Font, None, "Text / TDF font"),
];

type Deferred = Box<dyn FnOnce(&mut App)>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PathKind {
    SaveAs,
    SaveWithoutSauce,
    ExportPng,
    ExportApng,
    ExportUtf8,
    ImportSelection,
    ExportSelection,
    ReferenceImage,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CharTarget {
    Fkey(usize),
    Custom,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pending {
    Quit,
    New,
    Open,
}

pub(crate) enum Dialog {
    None,
    File(PathKind, Box<filebrowser::FileBrowser>),
    Picker(Box<filepicker::FilePicker>),
    Prefs(Box<prefsdialog::PrefsDialog>),
    SelectAttribute,
    CharPick(CharTarget, Box<chargrid::CharGrid>),
    Unsaved(Pending),
    Sauce {
        title: String,
        author: String,
        group: String,
        comments: String,
    },
    CanvasSize {
        columns: usize,
        rows: usize,
    },
    About,
    Art(String, tiled::Tiled),
    Connect {
        server: String,
        nick: String,
        group: String,
        pass: String,
        remembered: passwords::Remembered,
    },
    ConfirmFill,
    Message(String),
    /// A lost or failed connection, with Retry and Cancel (as in 1.x).
    Retry(String),
}

struct App {
    ed: Editor,
    font: render::Font,
    canvas: tiled::Tiled,
    clip_tex: TextureHandle,
    fkeys: TextureHandle,
    icons: Vec<(Tool, TextureHandle)>,
    /// The split icons shown while neither of their tools is active, keyed by the outline tool.
    split_icons: Vec<(Tool, TextureHandle)>,
    picker: fontpicker::FontPicker,
    layers: layers::LayersState,
    anim: animation::AnimationState,
    pub(crate) quit: bool,
    pub(crate) show_status: bool,
    pub(crate) show_toolbar: bool,
    pub(crate) show_preview: bool,
    pub(crate) show_layers: bool,
    pub(crate) show_chat: bool,
    pub(crate) guides: [bool; 4],
    pub(crate) grid: Option<i64>,
    sample_tex: TextureHandle,
    custom_tex: TextureHandle,
    arrow_left: TextureHandle,
    arrow_right: TextureHandle,
    ctx: egui::Context,
    color_pop: colordialogs::ColorPicker,
    saved_hash: u64,
    title: String,
    ref_tex: Option<TextureHandle>,
    ref_scale: f32,
    ref_pos: Vec2,
    ref_visible: bool,
    move_ref: bool,
    pub(crate) allow_close: bool,
    prefs: prefs::Prefs,
    palette: [Color32; 16],
    hash: u64,
    zoom: f32,
    path: Option<String>,
    dialog: Dialog,
    session: Option<Session>,
    /// Server and password to remember once the server has accepted them.
    remember_pass: Option<(String, String)>,
    /// The server and password of the last connection attempt, for Retry.
    last_connect: Option<(String, String)>,
    /// The server refused the password: the disconnect that follows needs no Retry prompt.
    refused: bool,
    chat_input: String,
    chat_log: Vec<(String, String, String)>,
    start: Instant,
    input: input::PointerState,
    last_paint_ms: f32,
    fkeys_key: (u8, u8, usize, Option<Rgb>, Option<Rgb>),
    canvas_rect: Rect,
    scroll: Vec2,
    view_size: Vec2,
    pending_scroll: Option<Vec2>,
    last_minimap_scroll: Vec2,
    font_panel_h: f32,
    layers_panel_h: f32,
    last_cursor: (i64, i64),
    share_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// Pending look-up for a newer release (start screen only).
    update_rx: Option<std::sync::mpsc::Receiver<Option<update::Release>>>,
    presence: Option<discord::Presence>,
    next_backup: Instant,
    last_backup: Option<Vec<u8>>,
    scroll_with_cursor: bool,
    splash: Option<Box<splash::Splash>>,
    launch: Option<Start>,
    /// The next file chosen in the Open dialog goes to a new window.
    open_in_new: bool,
    font_above: bool,
}

/// The colour to show for the current fg or bg: a 256 / true colour when one is set.
fn ext_color(c: &moebius2_editor::Colors, fg: bool, plain: Color32) -> Color32 {
    let (rgb, idx) = if fg {
        (c.fg_rgb, c.fg_idx)
    } else {
        (c.bg_rgb, c.bg_idx)
    };
    if let Some(r) = rgb {
        Color32::from_rgb(r.r, r.g, r.b)
    } else if let Some(i) = idx {
        let r = libtextmode::palette::palette_256()[(i as usize).min(255)];
        Color32::from_rgb(r.r, r.g, r.b)
    } else {
        plain
    }
}

pub(crate) fn color_image(img: &png::Image) -> ColorImage {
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
            fonts
                .font_data
                .insert("ui".into(), FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "ui".into());
            ctx.set_fonts(fonts);
            return;
        }
    }
}

fn install_style(ctx: &egui::Context) {
    // The look is dark-only; without this a light OS theme selects egui's untouched light style
    // (dark menu text, white-on-white lists).
    ctx.set_theme(egui::ThemePreference::Dark);
    // Ctrl +/-/0 zoom the canvas (menus.rs); egui's own whole-interface zoom would fight with it.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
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
        s.text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(12.0));
        s.text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(12.0));
        s.text_styles
            .insert(egui::TextStyle::Small, FontId::proportional(11.0));
    });
}

/// A fresh editor for `doc` with the user's preferences applied, keeping colours and mode.
fn make_editor(doc: Document, prefs: &prefs::Prefs, like: Option<&Editor>) -> Editor {
    let mut ed = Editor::new(doc);
    ed.fkey_sets = prefs
        .fkeys
        .clone()
        .unwrap_or_else(|| DEFAULT_FKEYS.to_vec());
    ed.use_numpad = prefs.use_numpad;
    ed.use_shift = prefs.use_shift;
    ed.chunked_undo = prefs.chunked_undo;
    match like {
        Some(old) => {
            ed.change_fkeys(old.fkey_index);
            ed.colors = old.colors;
            ed.mode = old.mode;
        }
        None => ed.change_fkeys(prefs.default_fkeys),
    }
    ed.start_tool(Tool::Select);
    ed
}

fn load_document(path: &str) -> Result<Document, String> {
    load_document_cols(path, None)
}

fn load_document_cols(path: &str, columns: Option<usize>) -> Result<Document, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    formats::read(&bytes, Format::from_path(Path::new(path)), columns).map_err(|e| e.to_string())
}

fn doc_hash(doc: &Document) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut put = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x100000001b3);
    };
    put(doc.columns as u64);
    put(doc.rows as u64);
    put(u64::from(doc.ice_colors));
    put(u64::from(doc.use_9px_font));
    for b in doc.font_name.bytes() {
        put(u64::from(b));
    }
    for b in &doc.data {
        put(u64::from(b.code) | u64::from(b.fg) << 8 | u64::from(b.bg) << 16);
        put(b.fg_rgb.map_or(0, |c| {
            1 + (u64::from(c.r) << 8 | u64::from(c.g) << 16 | u64::from(c.b) << 24)
        }));
        put(b.bg_rgb.map_or(0, |c| {
            1 + (u64::from(c.r) << 8 | u64::from(c.g) << 16 | u64::from(c.b) << 24)
        }));
        put(u64::from(b.fg_idx.unwrap_or(u32::MAX)) << 32 | u64::from(b.bg_idx.unwrap_or(u32::MAX)));
    }
    put(u64::from(doc.palette == PaletteKind::C64));
    for t in [&doc.title, &doc.author, &doc.group, &doc.comments] {
        for b in t.bytes() {
            put(u64::from(b));
        }
        put(0x100);
    }
    h
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> App {
        let ctx = &cc.egui_ctx;
        install_fonts(ctx);
        install_style(ctx);
        let prefs = prefs::Prefs::load();
        ctx.set_zoom_factor(prefs.ui_scale);
        let cli = parse_cli();
        let arg = cli.path.clone();
        // a file that cannot be opened (bad path, damaged or unknown format) must not take the
        // program down: start with a blank document and say why
        let mut startup_error = None;
        let loaded = arg
            .as_deref()
            .and_then(|path| match load_document_cols(path, cli.columns) {
                Ok(doc) => Some(doc),
                Err(e) => {
                    startup_error = Some(format!("Could not open {path}: {e}"));
                    None
                }
            });
        let doc = loaded.unwrap_or_else(|| {
            let mut doc = Document::new(80, prefs.new_document_rows);
            doc.author = prefs.nick.clone();
            doc.group = prefs.group.clone();
            doc
        });
        let arg = arg.filter(|_| startup_error.is_none());
        let path = arg.clone();
        let splash = if arg.is_some() || cli.start.is_some() {
            None
        } else {
            Some(Box::new(splash::Splash::new(ctx, &prefs.server)))
        };
        let update_rx = (splash.is_some() && prefs.check_updates).then(|| {
            // MOEBIUS_CHECK_VERSION pretends to be another version, to see the button
            let current = std::env::var("MOEBIUS_CHECK_VERSION")
                .unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_string());
            update::check(&current, update::Channel::from_name(&prefs.update_channel))
        });
        let ed = make_editor(doc, &prefs, None);
        let font = render::Font::for_document(&ed.doc);
        let tex =
            |name: &str| ctx.load_texture(name, ColorImage::example(), TextureOptions::NEAREST);
        let icons = [
            (
                Tool::Select,
                include_bytes!("../assets/icons/select.png").as_slice(),
            ),
            (
                Tool::Brush,
                include_bytes!("../assets/icons/brush.png").as_slice(),
            ),
            (
                Tool::Shifter,
                include_bytes!("../assets/icons/shifter.png").as_slice(),
            ),
            (
                Tool::Line,
                include_bytes!("../assets/icons/line.png").as_slice(),
            ),
            (
                Tool::RectangleOutline,
                include_bytes!("../assets/icons/rectangle_outline.png").as_slice(),
            ),
            (
                Tool::RectangleFilled,
                include_bytes!("../assets/icons/rectangle_filled.png").as_slice(),
            ),
            (
                Tool::EllipseOutline,
                include_bytes!("../assets/icons/ellipse_outline.png").as_slice(),
            ),
            (
                Tool::EllipseFilled,
                include_bytes!("../assets/icons/ellipse_filled.png").as_slice(),
            ),
            (
                Tool::Fill,
                include_bytes!("../assets/icons/fill.png").as_slice(),
            ),
            (
                Tool::Sample,
                include_bytes!("../assets/icons/sample.png").as_slice(),
            ),
        ]
        .into_iter()
        .map(|(t, b)| (t, load_icon(ctx, "icon", b)))
        .collect();
        let mut guides = [false; 4];
        guides[0] = prefs.smallscale_guide;
        App {
            picker: fontpicker::FontPicker::new(&prefs.tdf_dir),
            layers: layers::LayersState::default(),
            anim: animation::AnimationState::default(),
            ctx: ctx.clone(),
            color_pop: colordialogs::ColorPicker::new(),
            saved_hash: 0,
            title: String::new(),
            ref_tex: None,
            ref_pos: Vec2::ZERO,
            ref_scale: 1.0,
            ref_visible: true,
            move_ref: false,
            allow_close: false,
            quit: false,
            show_status: true,
            show_toolbar: true,
            show_preview: true,
            show_layers: true,
            show_chat: false,
            guides,
            grid: None,
            sample_tex: tex("sample"),
            custom_tex: tex("custom"),
            arrow_left: load_icon(
                ctx,
                "arrow_left",
                include_bytes!("../assets/icons/arrow_left.png"),
            ),
            arrow_right: load_icon(
                ctx,
                "arrow_right",
                include_bytes!("../assets/icons/arrow_right.png"),
            ),
            prefs,
            ed,
            font,
            canvas: tiled::Tiled::default(),
            clip_tex: tex("clip"),
            fkeys: tex("fkeys"),
            icons,
            split_icons: vec![
                (
                    Tool::RectangleOutline,
                    load_icon(
                        ctx,
                        "rectangle",
                        include_bytes!("../assets/icons/rectangle.png"),
                    ),
                ),
                (
                    Tool::EllipseOutline,
                    load_icon(
                        ctx,
                        "ellipse",
                        include_bytes!("../assets/icons/ellipse.png"),
                    ),
                ),
            ],
            palette: [Color32::BLACK; 16],
            hash: 0,
            zoom: 1.0,
            path,
            dialog: startup_error.map_or(Dialog::None, Dialog::Message),
            splash,
            launch: cli.start,
            open_in_new: false,
            session: None,
            remember_pass: None,
            last_connect: None,
            refused: false,
            chat_input: String::new(),
            chat_log: Vec::new(),
            start: Instant::now(),
            input: input::PointerState::default(),
            last_paint_ms: 0.0,
            fkeys_key: (255, 255, usize::MAX, None, None),
            canvas_rect: Rect::ZERO,
            scroll: Vec2::ZERO,
            view_size: Vec2::ZERO,
            pending_scroll: None,
            last_minimap_scroll: Vec2::ZERO,
            font_panel_h: 80.0,
            layers_panel_h: LAYERS_PANEL,
            last_cursor: (0, 0),
            share_rx: None,
            update_rx,
            presence: None,
            next_backup: Instant::now() + std::time::Duration::from_secs(3600),
            last_backup: None,
            scroll_with_cursor: false,
            font_above: false,
        }
    }

    fn render_mode(&self) -> render::Mode {
        if self.ed.doc.ice_colors {
            render::Mode::Ice
        } else {
            render::Mode::BlinkOff
        }
    }

    /// Redraw the canvas texture when the document changed.
    fn refresh(&mut self) {
        if self.anim.stream.is_some() || self.anim.stream_dirty {
            if let Some(d) = self.anim.stream_doc(&self.ed) {
                let img = render::render(&d, &self.font, self.render_mode());
                self.canvas
                    .set(&self.ctx, "canvas", &img, TextureOptions::NEAREST);
            } else {
                // The stream ended: show the real document again.
                self.hash = 0;
            }
            self.anim.stream_dirty = false;
            if self.anim.stream.is_some() {
                return;
            }
        }
        let h = doc_hash(&self.ed.doc);
        if h != self.hash {
            self.hash = h;
            let t = Instant::now();
            self.font = render::Font::for_document(&self.ed.doc);
            let img = render::render(&self.ed.doc, &self.font, self.render_mode());
            let filter = if self.prefs.use_pixel_aliasing {
                TextureOptions::LINEAR
            } else {
                TextureOptions::NEAREST
            };
            self.canvas.set(&self.ctx, "canvas", &img, filter);
            let pal = render::display_palette(&self.ed.doc);
            for (i, c) in pal.iter().enumerate() {
                self.palette[i] = Color32::from_rgb(c.r, c.g, c.b);
            }
            self.last_paint_ms = t.elapsed().as_secs_f32() * 1000.0;
            self.fkeys_key.2 = usize::MAX;
        }
        let c = &self.ed.colors;
        let key = (c.fg, c.bg, self.ed.fkey_index, c.fg_rgb, c.bg_rgb);
        if key != self.fkeys_key {
            self.fkeys_key = key;
            let mut d = Document::new(12, 1);
            d.palette = self.ed.doc.palette;
            for (i, &code) in self.ed.fkeys.iter().enumerate() {
                d.data[i] = Block {
                    code,
                    fg: self.ed.colors.fg,
                    bg: self.ed.colors.bg,
                    fg_rgb: self.ed.colors.fg_rgb,
                    bg_rgb: self.ed.colors.bg_rgb,
                    fg_idx: self.ed.colors.fg_idx,
                    bg_idx: self.ed.colors.bg_idx,
                };
            }
            let img = render::render(&d, &self.font, render::Mode::Ice);
            self.fkeys.set(color_image(&img), TextureOptions::NEAREST);
        }
    }

    fn replace_document(&mut self, doc: Document, path: Option<String>) {
        self.session = None;
        self.show_chat = false;
        self.anim.stop();
        self.ed = make_editor(doc, &self.prefs, Some(&self.ed));
        self.path = path;
        self.hash = 0;
        self.refresh();
        self.saved_hash = self.hash;
    }

    /// Join a collaboration server with the nickname and group from the preferences.
    ///
    /// `remember`: `Some(true)` keeps the password once the server accepts it, `Some(false)`
    /// forgets any saved one, `None` (command line) leaves the saved passwords alone.
    fn connect(&mut self, server: &str, pass: &str, remember: Option<bool>) {
        self.prefs.server = server.to_string();
        self.prefs.save();
        if remember == Some(false) {
            passwords::forget(server);
        }
        self.last_connect = Some((server.to_string(), pass.to_string()));
        self.refused = false;
        let (n, g) = (self.prefs.nick.clone(), self.prefs.group.clone());
        match Session::connect(&mut self.ed, server, &n, &g, pass) {
            Ok(session) => {
                self.session = Some(session);
                self.show_chat = true;
                self.remember_pass =
                    (remember == Some(true)).then(|| (server.to_string(), pass.to_string()));
            }
            Err(e) => self.dialog = Dialog::Retry(format!("Could not connect to {server}: {e}")),
        }
    }

    fn open_picked(&mut self, path: &Path, columns: Option<usize>, temp: bool) {
        let p = path.display().to_string();
        if self.open_in_new {
            self.open_in_new = false;
            let mut cmd = std::process::Command::new(
                std::env::current_exe().unwrap_or_else(|_| "moebius2".into()),
            );
            if let Some(c) = columns {
                cmd.arg("--columns").arg(c.to_string());
            }
            if let Err(e) = cmd.arg(&p).spawn() {
                self.dialog = Dialog::Message(format!("Could not start a new window: {e}"));
            }
            return;
        }
        match load_document_cols(&p, columns) {
            Ok(doc) => {
                self.replace_document(doc, if temp { None } else { Some(p.clone()) });
                if !temp {
                    self.prefs.recent_files.retain(|f| *f != p);
                    self.prefs.recent_files.insert(0, p.clone());
                    self.prefs.recent_files.truncate(30);
                    self.prefs.last_dir = path
                        .parent()
                        .map(|d| d.display().to_string())
                        .unwrap_or_default();
                    self.prefs.save();
                }
            }
            Err(e) => self.dialog = Dialog::Message(format!("Could not open {p}: {e}")),
        }
    }

    fn open_path(&mut self, path: &str) {
        match load_document(path) {
            Ok(doc) => {
                self.replace_document(doc, Some(path.to_string()));
                self.prefs.last_dir = Path::new(path)
                    .parent()
                    .map(|d| d.display().to_string())
                    .unwrap_or_default();
                self.prefs.save();
            }
            Err(e) => self.dialog = Dialog::Message(format!("Could not open {path}: {e}")),
        }
    }

    /// Run the collaboration client for one turn and turn its notifications into chat lines.
    fn pump_network(&mut self) {
        let now = self.start.elapsed().as_millis() as u64;
        if let Some(s) = self.session.as_mut() {
            s.pump(&mut self.ed, now);
        }
        for note in self.ed.take_notes() {
            let text = |i: usize| match note.args.get(i) {
                Some(Value::Str(s)) => s.clone(),
                Some(Value::Num(n)) => n.to_string(),
                _ => String::new(),
            };
            match note.name.as_str() {
                "chat.chat" => self.chat_log.push((
                    chat_time(note.args.get(4)),
                    format!("{} <{}>", text(1), text(2)),
                    text(3),
                )),
                // On joining: the server's recent chat, then the first line of the file's comments
                // (the 1.x welcome message).
                "chat.welcome" => {
                    if let Some(Value::Arr(history)) = note.args.get(1) {
                        for h in history {
                            let field = |k: &str| h.get(k).and_then(Value::as_str).unwrap_or("");
                            self.chat_log.push((
                                chat_time(h.get("time")),
                                format!("{} <{}>", field("nick"), field("group")),
                                field("text").to_string(),
                            ));
                        }
                    }
                    if let Some(line) = text(0).lines().next().filter(|l| !l.is_empty()) {
                        self.chat_log
                            .push((String::new(), String::new(), line.to_string()));
                    }
                }
                "chat.join" => self.chat_log.push((
                    String::new(),
                    String::new(),
                    format!("{} has joined", text(1)),
                )),
                "chat.leave" => {
                    self.chat_log
                        .push((String::new(), String::new(), "Someone has left".into()))
                }
                "doc.refused" => {
                    // a saved password the server no longer accepts is stale
                    if let Some((server, _)) = self.remember_pass.take() {
                        passwords::forget(&server);
                    }
                    self.refused = true;
                    self.dialog = Dialog::Message("Incorrect password!".into());
                }
                "doc.connected" => {
                    if let Some((server, pass)) = self.remember_pass.take() {
                        passwords::save(&server, &pass);
                    }
                    self.chat_log
                        .push((String::new(), String::new(), "Connected".into()))
                }
                "doc.disconnected" => {
                    self.chat_log
                        .push((String::new(), String::new(), "Disconnected".into()));
                    // a refused password already has its own message; retrying would not help
                    if self.session.is_some()
                        && !self.refused
                        && matches!(self.dialog, Dialog::None)
                    {
                        self.dialog =
                            Dialog::Retry("You were disconnected from the server.".into());
                    }
                }
                // (a failed connection attempt gets its Retry dialog from `connect`)
                "doc.unable_to_connect" => {}
                _ => {}
            }
        }
    }

    /// 48 px sidebar: colour swatch, 2x8 palette, tool column.
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let (rect, swatch_resp) =
            ui.allocate_exact_size(Vec2::new(SIDEBAR, TOOLBAR), Sense::click());
        if swatch_resp.on_hover_text("256 / true colours").clicked() {
            self.color_pop.open = true;
        }
        let p = ui.painter();
        let (fg, bg) = (
            usize::from(self.ed.colors.fg) & 15,
            usize::from(self.ed.colors.bg) & 15,
        );
        p.rect_filled(
            Rect::from_min_size(rect.min + Vec2::new(18.0, 20.0), Vec2::splat(24.0)),
            0.0,
            ext_color(&self.ed.colors, false, self.palette[bg]),
        );
        p.rect_filled(
            Rect::from_min_size(rect.min + Vec2::new(4.0, 4.0), Vec2::splat(24.0)),
            0.0,
            ext_color(&self.ed.colors, true, self.palette[fg]),
        );
        for r in 0..8usize {
            ui.horizontal(|ui| {
                for c in 0..2usize {
                    let idx = r + c * 8;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                    ui.painter().rect_filled(rect, 0.0, self.palette[idx]);
                    if resp.clicked() {
                        self.ed.colors.fg = idx as u8;
                        self.ed.colors.fg_rgb = None;
                        self.ed.colors.fg_idx = None;
                    }
                    if resp.secondary_clicked() {
                        self.ed.colors.bg = idx as u8;
                        self.ed.colors.bg_rgb = None;
                        self.ed.colors.bg_idx = None;
                    }
                }
            });
        }
        ui.add_space(6.0);
        for (tool, alt, name) in TOOLS {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(SIDEBAR, 34.0), Sense::click());
            if self.ed.tool == Some(tool) || (alt.is_some() && self.ed.tool == alt) {
                ui.painter()
                    .rect_filled(rect, 0.0, Color32::from_black_alpha(160));
            } else if resp.hovered() {
                ui.painter()
                    .rect_filled(rect, 0.0, Color32::from_white_alpha(20));
            }
            // Rectangle and ellipse show the split icon until one of their halves is chosen.
            let active = self.ed.tool == Some(tool) || (alt.is_some() && self.ed.tool == alt);
            let texture = if alt.is_some() && !active {
                self.split_icons.iter().find(|(t, _)| *t == tool)
            } else {
                let which = if alt.is_some() && self.ed.tool == alt {
                    alt.unwrap_or(tool)
                } else {
                    tool
                };
                self.icons.iter().find(|(t, _)| *t == which)
            };
            if let Some((_, tex)) = texture {
                let icon = Rect::from_center_size(rect.center(), Vec2::splat(24.0));
                ui.painter().image(
                    tex.id(),
                    icon,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Aa",
                    FontId::proportional(17.0),
                    if self.ed.tool == Some(tool) {
                        Color32::WHITE
                    } else {
                        TEXT
                    },
                );
            }
            let right_half = resp
                .interact_pointer_pos()
                .is_some_and(|p| p.x > rect.center().x);
            if resp.on_hover_text(name).clicked() {
                self.move_ref = false;
                self.ed.start_tool(match alt {
                    Some(filled) if right_half => filled,
                    _ => tool,
                });
            }
        }
        self.move_reference_button(ui);
    }

    fn move_reference_button(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        let enabled = self.ref_tex.is_some();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(SIDEBAR, 34.0), Sense::click());
        if self.move_ref {
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(160));
        } else if resp.hovered() && enabled {
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_white_alpha(20));
        }
        // the legacy move_reference.svg: four arrows pointing away from the centre
        let colour = if enabled { Color32::WHITE } else { TEXT_DIM };
        let k = 26.0 / 24.0;
        let at = |x: f32, y: f32| rect.center() + Vec2::new(x - 12.0, y - 12.0) * k;
        let painter = ui.painter();
        for (head, stem) in [
            (
                [(12.0, 3.0), (9.0, 7.0), (15.0, 7.0)],
                [(11.0, 7.0), (13.0, 11.0)],
            ),
            (
                [(12.0, 21.0), (9.0, 17.0), (15.0, 17.0)],
                [(11.0, 13.0), (13.0, 17.0)],
            ),
            (
                [(3.0, 12.0), (7.0, 9.0), (7.0, 15.0)],
                [(7.0, 11.0), (11.0, 13.0)],
            ),
            (
                [(21.0, 12.0), (17.0, 9.0), (17.0, 15.0)],
                [(13.0, 11.0), (17.0, 13.0)],
            ),
        ] {
            painter.add(egui::Shape::convex_polygon(
                head.iter().map(|&(x, y)| at(x, y)).collect(),
                colour,
                Stroke::NONE,
            ));
            painter.rect_filled(
                Rect::from_two_pos(at(stem[0].0, stem[0].1), at(stem[1].0, stem[1].1)),
                0.0,
                colour,
            );
        }
        if resp.on_hover_text("Move reference image").clicked() && enabled {
            self.move_ref = !self.move_ref;
        }
    }

    fn block_color(&self, b: &Block, fg: bool) -> Color32 {
        let (rgb, idx, plain) = if fg {
            (b.fg_rgb, b.fg_idx, b.fg)
        } else {
            (b.bg_rgb, b.bg_idx, b.bg)
        };
        if let Some(c) = rgb {
            Color32::from_rgb(c.r, c.g, c.b)
        } else if let Some(i) = idx {
            let c = libtextmode::palette::palette_256()[(i as usize).min(255)];
            Color32::from_rgb(c.r, c.g, c.b)
        } else {
            self.palette[usize::from(plain) & 15]
        }
    }

    /// The TDF font panel shown in the right column while the Font tool is active.
    fn font_panel(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        let (handle, hresp) = ui.allocate_exact_size(Vec2::new(w, 6.0), Sense::drag());
        if hresp.hovered() || hresp.dragged() {
            ui.painter()
                .rect_filled(handle, 0.0, Color32::from_black_alpha(77));
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        if hresp.dragged() {
            self.font_panel_h = (self.font_panel_h - hresp.drag_delta().y).clamp(60.0, 400.0);
        }
        let body = ui.available_rect_before_wrap();
        ui.painter()
            .hline(body.x_range(), body.top(), Stroke::new(1.0, DARK_BORDER));
        let head = ui.allocate_response(Vec2::new(w, 28.0), Sense::click());
        ui.painter().text(
            head.rect.left_center() + Vec2::new(10.0, 0.0),
            egui::Align2::LEFT_CENTER,
            "TDF Fonts",
            FontId::proportional(12.0),
            TEXT,
        );
        ui.painter().hline(
            head.rect.x_range(),
            head.rect.bottom(),
            Stroke::new(1.0, Color32::from_white_alpha(18)),
        );
        if head
            .on_hover_text("Click to move above/below Layers")
            .clicked()
        {
            self.font_above = !self.font_above;
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.vertical(|ui| {
                let name = self
                    .picker
                    .current_name()
                    .unwrap_or("No font selected")
                    .to_string();
                ui.label(RichText::new(name).size(11.0).color(TEXT));
                ui.add_space(7.0);
                if ui
                    .add_sized(
                        [w - 20.0, 24.0],
                        egui::Button::new(RichText::new("Choose Font…").size(11.0)),
                    )
                    .clicked()
                {
                    self.picker.open = true;
                }
                if !self.picker.is_color_font() {
                    ui.add_space(7.0);
                    ui.horizontal(|ui| {
                        let c = self.ed.colors;
                        let fg = ext_color(&c, true, self.palette[usize::from(c.fg) & 15]);
                        let bg = ext_color(&c, false, self.palette[usize::from(c.bg) & 15]);
                        for (label, colour) in [("FG", fg), ("BG", bg)] {
                            ui.label(RichText::new(label).size(11.0).color(TEXT_DIM));
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                            ui.painter().rect_filled(r, 0.0, colour);
                            ui.painter().rect_stroke(
                                r,
                                0.0,
                                Stroke::new(1.0, Color32::BLACK),
                                egui::StrokeKind::Outside,
                            );
                            ui.add_space(6.0);
                        }
                    });
                }
            });
        });
    }

    /// Minimap of the whole canvas; click or drag in it to scroll the main view.
    fn right_panel(&mut self, ui: &mut egui::Ui) {
        let aspect = (self.ed.doc.rows * self.font.height) as f32
            / (self.ed.doc.columns.max(1) * self.font.width) as f32;
        let font_on = self.ed.tool == Some(Tool::Font);
        let font_h = if font_on {
            self.font_panel_h + 6.0
        } else {
            0.0
        };
        let layers_h = if self.show_layers {
            self.layers_panel_h + 6.0
        } else {
            0.0
        };
        let panel = font_h + layers_h;
        let max_h = (ui.available_height() - panel - 10.0).max(40.0);
        // The image always fills the panel's width; tall documents scroll inside the panel.
        egui::ScrollArea::vertical()
            .id_salt("minimap")
            .max_height(max_h)
            .scroll_source(
                egui::scroll_area::ScrollSource::MOUSE_WHEEL
                    | egui::scroll_area::ScrollSource::SCROLL_BAR,
            )
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let w = ui.available_width();
                let shown_size = Vec2::new(w, (w * aspect).max(1.0));
                let (shown, resp) = ui.allocate_exact_size(shown_size, Sense::click_and_drag());
                self.canvas.paint(ui.painter(), shown);
                let img = Vec2::new(
                    self.ed.doc.columns as f32 * self.font.width as f32 * self.zoom,
                    self.ed.doc.rows as f32 * self.font.height as f32 * self.zoom,
                );
                let to_mini = Vec2::new(
                    shown.width() / img.x.max(1.0),
                    shown.height() / img.y.max(1.0),
                );
                let dragging = resp.is_pointer_button_down_on() || resp.clicked();
                if let Some(p) = resp.interact_pointer_pos().filter(|_| dragging) {
                    let centre = (p - shown.min) / to_mini;
                    let max = (img - self.view_size).max(Vec2::ZERO);
                    let offset = (centre - self.view_size / 2.0).clamp(Vec2::ZERO, max);
                    self.pending_scroll = Some(offset);
                    self.scroll = offset;
                    ui.ctx().request_repaint();
                }
                let vp = Rect::from_min_size(
                    shown.min + self.scroll * to_mini,
                    (self.view_size * to_mini).min(shown.size()),
                );
                ui.painter().rect_stroke(
                    vp,
                    0.0,
                    Stroke::new(1.0, Color32::from_white_alpha(160)),
                    egui::StrokeKind::Inside,
                );
                // keep the viewport frame in sight when the main view scrolls
                if !dragging && self.scroll != self.last_minimap_scroll {
                    ui.scroll_to_rect(vp, None);
                }
                self.last_minimap_scroll = self.scroll;
            });
        if panel == 0.0 {
            return;
        }
        // the font and layers panels are anchored to the bottom of the column
        let gap = ui.available_height() - panel;
        if gap > 0.0 {
            ui.add_space(gap);
        }
        for font_first in [self.font_above, !self.font_above] {
            if font_first && font_on {
                let (w, h) = (ui.available_width(), font_h);
                ui.allocate_ui(Vec2::new(w, h), |ui| self.font_panel(ui));
            } else if !font_first && self.show_layers {
                let w = ui.available_width();
                ui.allocate_ui(Vec2::new(w, self.layers_panel_h + 6.0), |ui| {
                    // drag the top edge to resize, like the font panel
                    let (handle, resp) = ui.allocate_exact_size(Vec2::new(w, 6.0), Sense::drag());
                    if resp.hovered() || resp.dragged() {
                        ui.painter()
                            .rect_filled(handle, 0.0, Color32::from_black_alpha(77));
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                    }
                    if resp.dragged() {
                        self.layers_panel_h =
                            (self.layers_panel_h - resp.drag_delta().y).clamp(100.0, 600.0);
                    }
                    layers::show(ui, &mut self.ed, &mut self.layers);
                });
            }
        }
    }

    fn chat(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_top(|ui| {
            ui.allocate_ui(Vec2::new(150.0, ui.available_height()), |ui| {
                ui.add_space(4.0);
                if let Some(c) = self.ed.collab.as_ref() {
                    for u in c.users.values() {
                        ui.horizontal(|ui| {
                            let online = if u.status == 0 {
                                Color32::from_rgb(60, 190, 90)
                            } else {
                                Color32::from_gray(120)
                            };
                            ui.label(RichText::new("●").color(online).size(9.0));
                            ui.label(format!(
                                "{} <{}>",
                                u.nick.clone().unwrap_or_default(),
                                u.group.clone().unwrap_or_default()
                            ));
                        });
                    }
                }
            });
            ui.separator();
            ui.vertical(|ui| {
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .max_height(ui.available_height() - 28.0)
                    .show(ui, |ui| {
                        for (t, who, msg) in &self.chat_log {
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
                    });
                let resp = ui.add_enabled(
                    self.ed.collab.is_some(),
                    egui::TextEdit::singleline(&mut self.chat_input)
                        .desired_width(f32::INFINITY)
                        .hint_text("Send a message"),
                );
                if resp.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && !self.chat_input.is_empty()
                {
                    if let Some(c) = self.ed.collab.as_mut() {
                        c.chat(&self.chat_input);
                    }
                    self.chat_input.clear();
                    resp.request_focus();
                }
            });
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let dim = |s: String| RichText::new(s).size(11.0).color(TEXT_DIM);
        let onoff = |v: bool| if v { "On" } else { "Off" };
        let (nine, ice, ext, base16) = (
            self.ed.doc.use_9px_font,
            self.ed.doc.ice_colors,
            self.ed.doc.has_extended_colors(),
            self.ed.doc.xterm_base16,
        );
        let mut toggles = [false; 4];
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            for (i, (name, v)) in [
                ("Letter Spacing", nine),
                ("iCE Colors", ice),
                ("256 Colors", ext),
                ("Legacy", base16),
            ]
            .into_iter()
            .enumerate()
            {
                let r = ui.add(
                    egui::Label::new(dim(format!("{name} {}", onoff(v)))).sense(Sense::click()),
                );
                if r.clicked() {
                    toggles[i] = true;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(dim(if self.ed.insert_mode {
                    "Ins".into()
                } else if self.ed.overwrite_mode {
                    "Over".into()
                } else {
                    String::new()
                }));
                let pos = if self.ed.cursor.hidden {
                    format!("Ln {}, Col {}", self.ed.mouse.y + 1, self.ed.mouse.x + 1)
                } else {
                    format!("Ln {}, Col {}", self.ed.cursor.y + 1, self.ed.cursor.x + 1)
                };
                ui.label(dim(pos));
                ui.label(dim(self.ed.doc.font_name.clone()));
            });
        });
        // The dimensions sit in the middle of the bar.
        let (c, r) = (self.ed.doc.columns, self.ed.doc.rows);
        ui.painter().text(
            ui.max_rect().center(),
            egui::Align2::CENTER_CENTER,
            format!(
                "{c} Column{} × {r} Row{}",
                if c == 1 { "" } else { "s" },
                if r == 1 { "" } else { "s" }
            ),
            FontId::proportional(11.0),
            TEXT_DIM,
        );
        if toggles[0] {
            self.run(menus::Cmd::Use9px);
        }
        if toggles[1] {
            self.run(menus::Cmd::IceColors);
        }
        if toggles[2] {
            self.run(menus::Cmd::ExtendedColors);
        }
        if toggles[3] {
            self.run(menus::Cmd::XtermBase16);
        }
    }

    /// Share Online results, hourly backups and Discord presence.
    fn background(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.share_rx {
            match rx.try_recv() {
                Ok(Ok(url)) => {
                    ctx.open_url(egui::OpenUrl::new_tab(url));
                    self.share_rx = None;
                }
                Ok(Err(e)) => {
                    self.dialog = Dialog::Message(format!("Could not share online: {e}"));
                    self.share_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(200))
                }
                Err(_) => self.share_rx = None,
            }
        }
        if self.prefs.discord != self.presence.is_some() {
            self.presence = self.prefs.discord.then(discord::start);
        }
        if Instant::now() >= self.next_backup {
            self.next_backup = Instant::now() + std::time::Duration::from_secs(3600);
            if self.prefs.use_backup && !self.prefs.backup_folder.is_empty() {
                self.hourly_backup();
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(30));
    }

    /// Write a timestamped copy of the document; identical copies are not kept.
    fn hourly_backup(&mut self) {
        let session = self
            .session
            .as_ref()
            .map(|_| self.ed.collab.as_ref().is_some_and(|c| c.connected));
        let Some(file) = backup::source_file(
            session,
            self.prefs.backup_sessions,
            self.ed.doc.animation.is_some(),
            &self.prefs.server,
            self.path.as_deref(),
        ) else {
            return;
        };
        let format = Format::from_path(Path::new(&file));
        let options = libtextmode::document::EncodeOptions {
            date: formats::today(),
            ..Default::default()
        };
        let Ok(bytes) = formats::write(&self.ed.doc, format, &options) else {
            return;
        };
        if self.last_backup.as_deref() == Some(bytes.as_slice()) {
            return;
        }
        let target = backup::filename(&self.prefs.backup_folder, &file);
        if std::fs::write(target, &bytes).is_ok() {
            self.last_backup = Some(bytes);
        }
    }

    /// Keep the text cursor in view after it moves (legacy `scroll_to_cursor`), or, with Scroll
    /// Document With Cursor on, move the view by as much as the cursor moved.
    fn follow_cursor(&mut self, cell: (f32, f32)) {
        let cur = (self.ed.cursor.x, self.ed.cursor.y);
        let moved = (cur.0 - self.last_cursor.0, cur.1 - self.last_cursor.1);
        let previous = std::mem::replace(&mut self.last_cursor, cur);
        let typing = self.ed.tool == Some(Tool::Select)
            && self.ed.cursor.mode == CursorMode::Editing
            && !self.ctx.input(|i| i.pointer.any_down());
        if previous == cur || !typing || self.view_size == Vec2::ZERO {
            return;
        }
        let (cw, ch) = cell;
        let margin = self.prefs.scroll_margin as f32;
        let mut offset = self.scroll;
        if self.scroll_with_cursor {
            offset += Vec2::new(moved.0 as f32 * cw, moved.1 as f32 * ch);
        } else {
            let (left, top) = (cur.0 as f32 * cw, cur.1 as f32 * ch);
            if offset.y + ch * margin > top {
                offset.y = top - ch * margin;
            } else {
                let bottom = ch * (cur.1 as f32 + margin + 1.0) + 1.0;
                if offset.y + self.view_size.y < bottom {
                    offset.y = bottom - self.view_size.y;
                }
            }
            if offset.x + cw * margin > left {
                offset.x = left - cw * margin;
            } else {
                let right = cw * (cur.0 as f32 + margin + 1.0) + 1.0;
                if offset.x + self.view_size.x - 2.0 < right {
                    offset.x = right - self.view_size.x + 2.0;
                }
            }
        }
        offset = offset.max(Vec2::ZERO);
        if offset != self.scroll {
            self.pending_scroll = Some(offset);
        }
    }

    /// The canvas: draw the texture, feed pointer input to the editor, draw cursor and previews.
    fn canvas_area(&mut self, ui: &mut egui::Ui) -> Rect {
        let (cw, ch) = (self.font.width as f32, self.font.height as f32);
        let z = self.zoom;
        let size = Vec2::new(
            self.ed.doc.columns as f32 * cw,
            self.ed.doc.rows as f32 * ch,
        ) * z;
        let mut area = egui::ScrollArea::both().auto_shrink([false, false]);
        if self.prefs.hide_scrollbars {
            area = area.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        }
        let bar = if self.prefs.hide_scrollbars {
            0.0
        } else {
            14.0
        };
        self.follow_cursor((cw * z, ch * z));
        if let Some(offset) = self.pending_scroll.take() {
            area = area.scroll_offset(offset);
        }
        let out = area.show(ui, |ui| {
            // Centre the canvas when it is narrower than the view.
            let avail = ui.available_width();
            let (outer, _) =
                ui.allocate_exact_size(Vec2::new(size.x.max(avail), size.y), Sense::hover());
            let pad = ((avail - size.x) / 2.0).max(0.0);
            let rect = Rect::from_min_size(outer.min + Vec2::new(pad, 0.0), size);
            self.canvas_rect = rect;
            self.canvas.paint(ui.painter(), rect);
            ui.painter().rect_stroke(
                rect,
                0.0,
                Stroke::new(1.0, Color32::from_white_alpha(60)),
                egui::StrokeKind::Outside,
            );
            if let (Some(tex), true) = (&self.ref_tex, self.ref_visible) {
                let r = Rect::from_min_size(
                    rect.min + self.ref_pos,
                    tex.resolution_vec2() * self.zoom * self.ref_scale,
                );
                ui.painter().with_clip_rect(rect).image(
                    tex.id(),
                    r,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::from_white_alpha(102),
                );
            }
            self.ed.view.left = f64::from(rect.min.x);
            self.ed.view.top = f64::from(rect.min.y);
            self.ed.view.font_width = f64::from(cw);
            self.ed.view.font_height = f64::from(ch);
            self.ed.view.zoom = f64::from(z);
            self.ed.view.rows_in_view = (ui.clip_rect().height() / (ch * z)).floor() as i64;
            let usable =
                self.dialog_is_none() && !self.picker.open && !ui.ctx().egui_wants_keyboard_input();
            // The scroll bars sit along the right and bottom edges of the viewport; clicks
            // there belong to them, not to the drawing tools.
            let clip = ui.clip_rect();
            let drawable = clip
                .with_max_x(clip.max.x - bar)
                .with_max_y(clip.max.y - bar);
            let pointer_in_view = ui
                .input(|i| i.pointer.latest_pos())
                .is_some_and(|p| drawable.contains(p));
            let under_window = ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| {
                ui.ctx()
                    .layer_id_at(p)
                    .is_some_and(|l| l.order != egui::Order::Background)
            });
            let over = pointer_in_view
                && !under_window
                && self.dialog_is_none()
                && !self.picker.open
                && !self.color_pop.open;
            let moving = self.move_ref && self.ref_tex.is_some();
            if moving && over {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                let d = ui.input(|i| {
                    if i.pointer.primary_down() {
                        i.pointer.delta()
                    } else {
                        Vec2::ZERO
                    }
                });
                self.ref_pos += d;
            }
            let outcome = self.input.pointer(ui.ctx(), &mut self.ed, over && !moving);
            match outcome {
                Some(PointerOutcome::ActualSize) => self.zoom = 1.0,
                Some(PointerOutcome::ConfirmFill) => self.dialog = Dialog::ConfirmFill,
                _ => {}
            }
            if usable {
                input::keyboard(ui.ctx(), &mut self.ed);
            }
            self.paint_overlays(ui, rect);
            if over && !moving {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            // Ctrl + wheel zooms anywhere over the view, including the blank space beside the canvas.
            if pointer_in_view && !under_window {
                let scroll = ui.input(|i| i.zoom_delta());
                if scroll != 1.0 {
                    let old = self.zoom;
                    self.zoom = (self.zoom * scroll).clamp(0.25, 8.0);
                    // keep the point under the pointer where it is
                    if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
                        let doc_point = (p - rect.min) / old;
                        self.pending_scroll =
                            Some((self.scroll + doc_point * (self.zoom - old)).max(Vec2::ZERO));
                    }
                }
            }
        });
        self.scroll = out.state.clamped_offset();
        self.view_size = out.inner_rect.size();
        out.inner_rect
    }

    fn dialog_is_none(&self) -> bool {
        matches!(self.dialog, Dialog::None)
    }

    fn cell_rect(&self, origin: Pos2, x: i64, y: i64, w: i64, h: i64) -> Rect {
        let (cw, ch) = (
            self.font.width as f32 * self.zoom,
            self.font.height as f32 * self.zoom,
        );
        Rect::from_min_size(
            origin + Vec2::new(x as f32 * cw, y as f32 * ch),
            Vec2::new(w as f32 * cw, h as f32 * ch),
        )
    }

    fn paint_overlays(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let white = Stroke::new(1.0, Color32::from_white_alpha(200));
        let guide = Stroke::new(1.0, Color32::from_rgba_unmultiplied(80, 200, 255, 140));
        for (on, (c, r)) in self
            .guides
            .iter()
            .zip([(80, 25), (80, 40), (80, 50), (44, 22)])
        {
            if *on {
                let g = self.cell_rect(rect.min, 0, 0, c, r);
                painter.rect_stroke(g, 0.0, guide, egui::StrokeKind::Inside);
            }
        }
        if let Some(n) = self.grid {
            let faint = Stroke::new(1.0, Color32::from_white_alpha(28));
            let (cols, rows) = (self.ed.doc.columns as i64, self.ed.doc.rows as i64);
            let mut x = n;
            while x < cols {
                let r = self.cell_rect(rect.min, x, 0, 0, rows);
                painter.line_segment([r.left_top(), r.left_bottom()], faint);
                x += n;
            }
            let mut y = n / 2;
            while y < rows {
                let r = self.cell_rect(rect.min, 0, y, cols, 0);
                painter.line_segment([r.left_top(), r.right_top()], faint);
                y += n / 2;
            }
        }
        if self.ed.tool == Some(Tool::Font) && self.ed.font_tool.font.is_some() {
            // where the next TDF character will be stamped (the legacy flashing cursor)
            let ft = &self.ed.font_tool;
            if ft.x >= 0 && ft.y >= 0 {
                let r = self.cell_rect(rect.min, ft.x, ft.y, 1, 1);
                let on = (self.start.elapsed().as_millis() / 400).is_multiple_of(2);
                if on {
                    painter.rect_filled(r, 0.0, Color32::from_white_alpha(150));
                }
                painter.rect_stroke(
                    r,
                    0.0,
                    Stroke::new(2.0, Color32::WHITE),
                    egui::StrokeKind::Inside,
                );
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        let cur = &self.ed.cursor;
        if !cur.hidden {
            match cur.mode {
                CursorMode::Editing => {
                    let r = self.cell_rect(rect.min, cur.x, cur.y, 1, 1);
                    if self.prefs.use_flashing_cursor {
                        let on = (self.start.elapsed().as_millis() / 400).is_multiple_of(2);
                        if on {
                            painter.rect_filled(r, 0.0, Color32::from_white_alpha(150));
                        }
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(200));
                    }
                    painter.rect_stroke(
                        r,
                        0.0,
                        Stroke::new(2.0, Color32::from_rgb(255, 255, 255)),
                        egui::StrokeKind::Inside,
                    );
                }
                CursorMode::Selection => {
                    let s = cur.selection;
                    let (x0, x1) = (s.sx.min(cur.x), s.sx.max(cur.x));
                    let (y0, y1) = (s.sy.min(cur.y), s.sy.max(cur.y));
                    let r = self.cell_rect(rect.min, x0, y0, x1 - x0 + 1, y1 - y0 + 1);
                    painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(120, 160, 255, 50));
                    painter.rect_stroke(r, 0.0, white, egui::StrokeKind::Inside);
                }
                CursorMode::Operation => {
                    if let Some(op) = cur.operation.as_ref() {
                        let mut d = Document::new(op.columns, op.rows);
                        d.palette = self.ed.doc.palette;
                        for (i, b) in op.data.iter().enumerate() {
                            d.data[i] = b.unwrap_or(Block {
                                code: 32,
                                fg: 7,
                                bg: 0,
                                ..BLANK
                            });
                        }
                        let img = render::render(&d, &self.font, render::Mode::Ice);
                        self.clip_tex
                            .set(color_image(&img), TextureOptions::NEAREST);
                        let r = self.cell_rect(
                            rect.min,
                            cur.x,
                            cur.y,
                            op.columns as i64,
                            op.rows as i64,
                        );
                        painter.image(
                            self.clip_tex.id(),
                            r,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::from_white_alpha(170),
                        );
                        painter.rect_stroke(r, 0.0, white, egui::StrokeKind::Outside);
                    }
                }
            }
        }
        if let Some(p) = self.ed.shape_preview() {
            let col = self.palette[usize::from(p.color) & 15];
            let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 153);
            let (cw, ch) = (
                self.font.width as f32 * self.zoom,
                self.font.height as f32 * self.zoom,
            );
            let unit = if p.half_block { ch / 2.0 } else { ch };
            for q in &p.rects {
                let r = Rect::from_min_size(
                    rect.min + Vec2::new(q.x as f32 * cw, q.y as f32 * unit),
                    Vec2::new(q.w as f32 * cw, q.h as f32 * unit),
                );
                painter.rect_filled(r, 0.0, fill);
            }
        }
        // other users' cursors
        if let Some(c) = self.ed.collab.as_ref() {
            for u in c.users.values() {
                if let Some(rc) = u.cursor.as_ref() {
                    let r = self.cell_rect(rect.min, rc.x, rc.y, 1, 1);
                    painter.rect_stroke(
                        r,
                        0.0,
                        Stroke::new(2.0, Color32::from_rgb(255, 170, 60)),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
    }

    /// The start screen fills the (small, fixed-size) window until a choice is made.
    fn splash_ui(&mut self, root: &mut egui::Ui, ctx: &egui::Context) {
        if let Some(rx) = &self.update_rx {
            match rx.try_recv() {
                Ok(found) => {
                    if let (Some(s), Some(r)) = (self.splash.as_mut(), found) {
                        s.update = Some(r);
                    }
                    self.update_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(250))
                }
                Err(_) => self.update_rx = None,
            }
        }
        let choice = self.splash.as_mut().and_then(|s| s.show(root));
        match choice {
            Some(splash::Choice::Settings) => self.run(menus::Cmd::Preferences),
            Some(c) => {
                // the main window is a new process, so the window manager tiles it like any other
                let mut cmd = std::process::Command::new(
                    std::env::current_exe().unwrap_or_else(|_| "moebius2".into()),
                );
                match c {
                    splash::Choice::Connect {
                        server,
                        pass,
                        remember,
                    } => {
                        cmd.arg("--connect")
                            .arg(server)
                            .env("MOEBIUS_PASS", pass)
                            .env("MOEBIUS_REMEMBER", if remember { "1" } else { "0" });
                    }
                    splash::Choice::Open => {
                        cmd.arg("--start-open");
                    }
                    _ => {
                        cmd.arg("--start-new");
                    }
                }
                match cmd.spawn() {
                    Ok(_) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(e) => {
                        self.dialog = Dialog::Message(format!("Could not start the editor: {e}"))
                    }
                }
            }
            None => {}
        }
        self.dialogs(ctx);
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let mut action: Option<Deferred> = None;
        let mut close = false;
        match &mut self.dialog {
            Dialog::None => return,
            Dialog::File(kind, browser) => {
                let kind = *kind;
                match browser.show(ctx) {
                    Some(filebrowser::Outcome::Chosen(p)) => {
                        let p = p.display().to_string();
                        action = Some(Box::new(move |a| a.handle_path(kind, &p)));
                        close = true;
                    }
                    Some(filebrowser::Outcome::Cancelled) => close = true,
                    None => {}
                }
            }
            Dialog::Picker(p) => match p.show(ctx) {
                Some(filepicker::Outcome::Open {
                    path,
                    columns,
                    temp,
                }) => {
                    action = Some(Box::new(move |a| a.open_picked(&path, columns, temp)));
                    close = true;
                }
                Some(filepicker::Outcome::Cancel) => close = true,
                None => {}
            },
            Dialog::Prefs(dlg) => match dlg.show(ctx) {
                Some(prefsdialog::Result::Save(p)) => {
                    action = Some(Box::new(move |a| a.apply_prefs(*p)));
                    close = true;
                }
                Some(prefsdialog::Result::Cancel) => close = true,
                None => {}
            },
            Dialog::CharPick(target, grid) => {
                let target = *target;
                if popup::show(
                    ctx,
                    "charpick",
                    "Choose character",
                    Vec2::new(280.0, 580.0),
                    false,
                    true,
                    |ui| {
                        if let Some(code) = grid.show(ui, 2.0) {
                            action = Some(Box::new(move |a| a.apply_char(target, code)));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    },
                ) {
                    close = true;
                }
            }
            Dialog::SelectAttribute => {
                if colordialogs::select_attribute(ctx, &mut self.ed, &self.palette) {
                    close = true;
                }
            }
            Dialog::Unsaved(pending) => {
                let pending = *pending;
                if popup::show(
                    ctx,
                    "unsaved",
                    "Unsaved changes",
                    Vec2::new(440.0, 110.0),
                    false,
                    true,
                    |ui| {
                        ui.label("The document has changes that have not been saved.");
                        ui.horizontal(|ui| {
                            if ui.button("Save").clicked() {
                                action = Some(Box::new(move |a| a.save_then(pending)));
                                close = true;
                            }
                            if ui.button("Discard").clicked() {
                                action = Some(Box::new(move |a| a.proceed(pending)));
                                close = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    },
                ) {
                    close = true;
                }
            }
            Dialog::Sauce {
                title,
                author,
                group,
                comments,
            } => {
                let mut go = false;
                if popup::show(
                    ctx,
                    "sauce",
                    "Edit SAUCE Info",
                    Vec2::new(430.0, 235.0),
                    false,
                    true,
                    |ui| {
                        egui::Grid::new("sauce").num_columns(2).show(ui, |ui| {
                            ui.label("Title");
                            ui.add(
                                egui::TextEdit::singleline(title)
                                    .char_limit(35)
                                    .desired_width(320.0),
                            );
                            ui.end_row();
                            ui.label("Author");
                            ui.add(
                                egui::TextEdit::singleline(author)
                                    .char_limit(20)
                                    .desired_width(320.0),
                            );
                            ui.end_row();
                            ui.label("Group");
                            ui.add(
                                egui::TextEdit::singleline(group)
                                    .char_limit(20)
                                    .desired_width(320.0),
                            );
                            ui.end_row();
                            ui.label("Comments");
                            ui.add(
                                egui::TextEdit::multiline(comments)
                                    .desired_rows(4)
                                    .desired_width(320.0),
                            );
                            ui.end_row();
                        });
                        ui.horizontal(|ui| {
                            if ui.button("OK").clicked() {
                                go = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    },
                ) {
                    close = true;
                }
                if go {
                    let (t, a_, g, c) = (
                        title.clone(),
                        author.clone(),
                        group.clone(),
                        comments.clone(),
                    );
                    action = Some(Box::new(move |a| a.ed.set_sauce(&t, &a_, &g, &c)));
                    close = true;
                }
            }
            Dialog::CanvasSize { columns, rows } => {
                let mut go = false;
                if popup::show(
                    ctx,
                    "canvas",
                    "Set Canvas Size",
                    Vec2::new(260.0, 120.0),
                    false,
                    true,
                    |ui| {
                        egui::Grid::new("canvas").num_columns(2).show(ui, |ui| {
                            ui.label("Columns");
                            ui.add(egui::DragValue::new(columns).range(1..=1000));
                            ui.end_row();
                            ui.label("Rows");
                            ui.add(egui::DragValue::new(rows).range(1..=100000));
                            ui.end_row();
                        });
                        ui.horizontal(|ui| {
                            if ui.button("OK").clicked() {
                                go = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    },
                ) {
                    close = true;
                }
                if go {
                    let (c, r) = (*columns, *rows);
                    action = Some(Box::new(move |a| a.ed.resize(c, r)));
                    close = true;
                }
            }
            Dialog::About => {
                let icon = about_icon(ctx);
                let version = format!("Version {}", env!("CARGO_PKG_VERSION"));
                if popup::show(
                    ctx,
                    "about",
                    "About Moebius²",
                    Vec2::new(300.0, 250.0),
                    false,
                    true,
                    |ui| {
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            close = true;
                        }
                        ui.vertical_centered(|ui| {
                            ui.add_space(6.0);
                            ui.image((icon.id(), Vec2::splat(80.0)));
                            ui.add_space(8.0);
                            ui.label(RichText::new("Moebius²").size(15.0).strong());
                            ui.add_space(4.0);
                            ui.label(RichText::new(version.as_str()).size(11.0));
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(
                                    "Copyright 2022 Andy Herbert and 2026 Christian Sacks",
                                )
                                .size(11.0),
                            );
                        });
                    },
                ) {
                    close = true;
                }
            }
            Dialog::Art(title, art) => {
                if popup::show(
                    ctx,
                    "art",
                    title.as_str(),
                    Vec2::new(art.size().x + 16.0, (art.size().y + 60.0).min(460.0)),
                    false,
                    true,
                    |ui| {
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            close = true;
                        }
                        egui::ScrollArea::vertical()
                            .max_height(ui.available_height() - 36.0)
                            .show(ui, |ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(art.size(), egui::Sense::hover());
                                art.paint(ui.painter(), r);
                            });
                        if ui.button("OK").clicked() {
                            close = true;
                        }
                    },
                ) {
                    close = true;
                }
            }
            Dialog::Connect {
                server,
                nick,
                group,
                pass,
                remembered,
            } => {
                let mut go = false;
                remembered.sync(server, pass);
                if popup::show(
                    ctx,
                    "connect",
                    "Connect to Server",
                    Vec2::new(340.0, 214.0),
                    false,
                    true,
                    |ui| {
                        egui::Grid::new("connect").num_columns(2).show(ui, |ui| {
                            for (label, value, secret) in [
                                ("Server", &mut *server, false),
                                ("Nickname", &mut *nick, false),
                                ("Group", &mut *group, false),
                                ("Password", &mut *pass, true),
                            ] {
                                ui.label(label);
                                ui.add(egui::TextEdit::singleline(value).password(secret));
                                ui.end_row();
                            }
                        });
                        ui.checkbox(&mut remembered.remember, "Remember password")
                            .on_hover_text(
                                "Stored unencrypted on this computer, readable only by you",
                            );
                        ui.horizontal(|ui| {
                            if ui.button("Connect").clicked() {
                                go = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    },
                ) {
                    close = true;
                }
                if go {
                    let (s, n, g, p) = (server.clone(), nick.clone(), group.clone(), pass.clone());
                    let r = remembered.remember;
                    action = Some(Box::new(move |a| {
                        a.prefs.nick = n.clone();
                        a.prefs.group = g.clone();
                        a.connect(&s, &p, Some(r));
                    }));
                    close = true;
                }
            }
            Dialog::ConfirmFill => {
                if popup::show(
                    ctx,
                    "fill",
                    "Fill",
                    Vec2::new(420.0, 100.0),
                    false,
                    true,
                    |ui| {
                        ui.label("Filling changes the shared drawing for everyone. Continue?");
                        ui.horizontal(|ui| {
                            if ui.button("Fill").clicked() {
                                action = Some(Box::new(|a| a.ed.confirm_fill()));
                                close = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    },
                ) {
                    close = true;
                }
            }
            Dialog::Retry(text) => {
                let mut retry = false;
                if popup::show(
                    ctx,
                    "retry",
                    "Connect to Server",
                    Vec2::new(380.0, 110.0),
                    false,
                    true,
                    |ui| {
                        ui.label(text.as_str());
                        ui.label("Retrying loads the server's current canvas.");
                        ui.horizontal(|ui| {
                            if ui.button("Retry").clicked() {
                                retry = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            close = true;
                        }
                    },
                ) {
                    close = true;
                }
                if retry {
                    close = true;
                    action = Some(Box::new(|a| {
                        if let Some((s, p)) = a.last_connect.clone() {
                            a.connect(&s, &p, None);
                        }
                    }));
                }
            }
            Dialog::Message(text) => {
                if popup::show(
                    ctx,
                    "message",
                    "Moebius²",
                    Vec2::new(380.0, 100.0),
                    false,
                    true,
                    |ui| {
                        ui.label(text.as_str());
                        if ui.button("OK").clicked() {
                            close = true;
                        }
                    },
                ) {
                    close = true;
                }
            }
        }
        if close {
            self.dialog = Dialog::None;
            popup::reset(ctx);
        }
        if let Some(f) = action {
            f(self);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        if self.splash.is_some() {
            self.splash_ui(root, &ctx);
            return;
        }
        if let Some(start) = self.launch.take() {
            match start {
                Start::New => {}
                Start::Open => self.proceed(Pending::Open),
                Start::Connect {
                    server,
                    pass,
                    remember,
                } => self.connect(&server, &pass, remember),
            }
        }
        if (ctx.zoom_factor() - self.prefs.ui_scale).abs() > 1e-3 {
            ctx.set_zoom_factor(self.prefs.ui_scale);
        }
        if std::mem::take(&mut self.ed.want_select_attribute) && matches!(self.dialog, Dialog::None)
        {
            self.dialog = Dialog::SelectAttribute;
        }
        self.pump_network();
        self.background(&ctx);
        if let Some(wait) = self.anim.tick(&mut self.ed) {
            ctx.request_repaint_after(wait);
        }
        self.refresh();
        if self.saved_hash == 0 {
            // a fresh document starts out clean
            self.saved_hash = self.hash;
        }
        self.run_shortcuts(&ctx);
        self.handle_close(&ctx);
        self.update_title(&ctx);
        let flat = |c: Color32| {
            egui::Frame::new()
                .fill(c)
                .stroke(Stroke::new(1.0, DARK_BORDER))
        };
        egui::Panel::top("menu")
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(34, 36, 42))
                    .inner_margin(2.0),
            )
            .show(root, |ui| self.menu_bar(ui));
        if self.show_status {
            egui::Panel::bottom("status")
                .exact_size(STATUSBAR)
                .frame(flat(DARK_MID))
                .show(root, |ui| self.status_bar(ui));
        }
        if self.show_chat {
            egui::Panel::bottom("chat")
                .resizable(true)
                .default_size(110.0)
                .size_range(60.0..=400.0)
                .frame(flat(DARK_MID).inner_margin(4.0))
                .show(root, |ui| self.chat(ui));
        }
        egui::Panel::left("sidebar")
            .exact_size(SIDEBAR)
            .resizable(false)
            .frame(flat(DARK_MID).inner_margin(0.0))
            .show(root, |ui| self.sidebar(ui));
        if self.show_preview {
            egui::Panel::right("right")
                .exact_size(PREVIEW)
                .resizable(false)
                .frame(flat(DARK_MID).inner_margin(6.0))
                .show(root, |ui| self.right_panel(ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(DARK_VIEW))
            .show(root, |ui| {
                if self.ed.doc.animation.is_some() {
                    egui::Panel::bottom("anim")
                        .resizable(true)
                        .default_size(110.0)
                        .frame(egui::Frame::new().fill(DARK_MID).inner_margin(4.0))
                        .show(ui, |ui| animation::show(ui, &mut self.ed, &mut self.anim));
                }
                if self.show_toolbar {
                    egui::Panel::top("fkeys")
                        .exact_size(TOOLBAR)
                        .frame(egui::Frame::new())
                        .show(ui, |ui| self.toolbar(ui));
                }
                self.canvas_area(ui);
            });
        self.color_pop.show(&ctx, &mut self.ed);
        if let Some(dir) = self.picker.show(&ctx, &mut self.ed) {
            self.prefs.tdf_dir = dir;
            self.prefs.save();
        }
        if self.ed.tool == Some(Tool::Font) {
            let c = self.ed.colors;
            self.ed.set_font_colors(c.fg, c.bg, c.fg_rgb, c.bg_rgb);
        } else {
            self.picker.open = false;
        }
        self.dialogs(&ctx);
        if self.session.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        self.ed.flush_deferred();
    }
}

/// The local time of day to show in front of a chat line. The server stamps its history with its
/// clock (epoch milliseconds); a live line carries none, or only the client's own run time, so it
/// gets the time it arrived.
fn chat_time(sent: Option<&Value>) -> String {
    let when = match sent {
        Some(Value::Num(ms)) if *ms > 1.0e11 => chrono::DateTime::from_timestamp_millis(*ms as i64)
            .map(|d| d.with_timezone(&chrono::Local)),
        _ => None,
    };
    when.unwrap_or_else(chrono::Local::now)
        .format("%H:%M")
        .to_string()
}

enum Start {
    New,
    Open,
    Connect {
        server: String,
        pass: String,
        remember: Option<bool>,
    },
}

struct Cli {
    path: Option<String>,
    start: Option<Start>,
    columns: Option<usize>,
}

/// `moebius2 [file]`, or the options the start screen passes to the main window it launches.
fn parse_cli() -> Cli {
    let mut cli = Cli {
        path: None,
        start: None,
        columns: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--start-new" => cli.start = Some(Start::New),
            "--columns" => cli.columns = args.next().and_then(|v| v.parse().ok()),
            "--start-open" => cli.start = Some(Start::Open),
            "--connect" => {
                cli.start = Some(Start::Connect {
                    server: args.next().unwrap_or_default(),
                    pass: std::env::var("MOEBIUS_PASS").unwrap_or_default(),
                    remember: match std::env::var("MOEBIUS_REMEMBER").as_deref() {
                        Ok("1") => Some(true),
                        Ok("0") => Some(false),
                        _ => None,
                    },
                })
            }
            _ if cli.path.is_none() => cli.path = Some(a),
            _ => {}
        }
    }
    cli
}

/// The window / taskbar icon.
/// The application icon as a texture, loaded once.
#[allow(deprecated)]
fn about_icon(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::new("about_icon");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let img = png::decode(include_bytes!("../assets/icon_256.png")).expect("icon");
    let t = ctx.load_texture(
        "about_icon",
        egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.rgba),
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

fn window_icon() -> egui::IconData {
    let img = png::decode(include_bytes!("../assets/icon_256.png")).expect("icon");
    egui::IconData {
        rgba: img.rgba,
        width: img.width as u32,
        height: img.height as u32,
    }
}

fn main() -> eframe::Result {
    // without a file argument the window starts as the small fixed-size start screen
    let cli = parse_cli();
    let viewport = if cli.path.is_none() && cli.start.is_none() {
        egui::ViewportBuilder::default()
            .with_inner_size(splash::SIZE)
            .with_resizable(false)
            .with_maximize_button(false)
    } else {
        egui::ViewportBuilder::default()
            .with_inner_size([1500.0, 900.0])
            .with_maximized(true)
    };
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_title("Moebius²")
            .with_app_id("moebius2")
            .with_icon(window_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Moebius²",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

#[cfg(test)]
mod chat_time_tests {
    use super::*;

    fn is_clock(s: &str) -> bool {
        let b = s.as_bytes();
        b.len() == 5 && b[2] == b':' && [0, 1, 3, 4].iter().all(|&i| b[i].is_ascii_digit())
    }

    #[test]
    fn every_kind_of_stamp_shows_as_a_time_of_day() {
        // history from the server (epoch milliseconds), a live line with no time, and a
        // line carrying only the client's own run time
        assert!(is_clock(&chat_time(Some(&Value::Num(1.7e12)))));
        assert!(is_clock(&chat_time(None)));
        assert!(is_clock(&chat_time(Some(&Value::Num(60780.0)))));
    }
}
