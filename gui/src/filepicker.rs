//! The Open dialog, laid out like the legacy `file_picker`: shortcut sidebar, breadcrumb and file
//! list, an ANSI preview panel, `.zip` browsing and the 16colo.rs pack library.

use crate::popup;
use crate::{DARK_BORDER, DARK_VIEW};
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, TextureHandle,
    TextureOptions, Vec2,
};
use libtextmode::document::Document;
use libtextmode::formats::{self, Format};
use libtextmode::json::{self, Value};
use libtextmode::render;
use libtextmode::zip::Archive;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

pub const SUPPORTED: [&str; 10] = [
    "ans", "xb", "bin", "diz", "asc", "txt", "nfo", "msg", "mob", "icy",
];
const NO_PREVIEW: [&str; 2] = ["txt", "nfo"];
const MAX_PREVIEW_BYTES: u64 = 512 * 1024;
const COLO_API: &str = "https://api.sixteencolors.net/v0";

pub enum Outcome {
    Cancel,
    /// Open this file. `temp` means it was extracted from a zip (do not remember it as the path).
    Open {
        path: PathBuf,
        columns: Option<usize>,
        temp: bool,
    },
}

#[derive(Clone)]
struct Entry {
    name: String,
    display: Option<String>,
    is_dir: bool,
    is_zip: bool,
    size: u64,
    full: PathBuf,
}

enum Nav {
    Fs,
    Zip {
        archive: Arc<Archive>,
        /// The local `.zip` file, or `None` for a downloaded 16colo.rs pack.
        source: Option<PathBuf>,
        subdir: String,
        year: Option<String>,
        pack: Option<String>,
    },
    ColoRoot,
    ColoYear(String),
}

#[derive(Clone)]
enum Go {
    Dir(PathBuf),
    ZipSub(String),
    ColoRoot,
    ColoYear(String),
}

enum Msg {
    Years(u64, Result<Vec<(String, u64)>, String>),
    Packs(u64, String, Result<Vec<String>, String>),
    Pack(u64, String, String, Result<Vec<u8>, String>),
}

struct Preview {
    tex: TextureHandle,
    info: Vec<String>,
}

pub struct FilePicker {
    dir: PathBuf,
    nav: Nav,
    entries: Vec<Entry>,
    selected: Option<usize>,
    filename: String,
    columns_text: String,
    message: Option<String>,
    preview: Option<Preview>,
    preview_note: String,
    recent_dirs: Vec<PathBuf>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    generation: u64,
    scroll_to_selected: bool,
    last_columns: Option<usize>,
    ctx: egui::Context,
}

fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1_048_576 {
        format!("{:.1} kB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    }
}

fn ext_of(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Small-caps heading in a dialog sidebar (shared with the folder / Save As browser).
pub(crate) fn heading(ui: &mut egui::Ui, t: &str) {
    ui.add_space(8.0);
    ui.label(
        RichText::new(t.to_uppercase())
            .size(10.0)
            .strong()
            .color(Color32::from_white_alpha(90)),
    );
}

/// One clickable sidebar row; true when clicked.
pub(crate) fn item(ui: &mut egui::Ui, label: &str, active: bool, tip: Option<String>) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
    if active {
        ui.painter().rect_filled(
            rect,
            3.0,
            Color32::from_rgba_unmultiplied(100, 140, 255, 64),
        );
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 3.0, Color32::from_white_alpha(20));
    }
    ui.painter().with_clip_rect(rect).text(
        Pos2::new(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        if active {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(190)
        },
    );
    if let Some(t) = tip {
        resp.clone().on_hover_text(t);
    }
    resp.clicked()
}

pub(crate) fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map_or_else(|| PathBuf::from("."), PathBuf::from)
}

/// Write one file taken from a zip so it can be opened. The folder is private to this user and
/// process (not a fixed, shared name in the temp folder, where another local user could plant a
/// symlink), and the name from the archive must be a single plain file name.
fn extract_to_private_dir(name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    if name.is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\', ':', '\0'])
        || Path::new(name).components().count() != 1
    {
        return Err(format!("refusing to extract {name:?}"));
    }
    static DIR: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();
    let dir = DIR
        .get_or_init(|| {
            // `create` fails if anything (a folder, a file, a symlink) already has the name, so
            // the folder we end up with was made by us, with owner-only permissions.
            #[cfg(unix)]
            let builder = {
                use std::os::unix::fs::DirBuilderExt;
                let mut b = std::fs::DirBuilder::new();
                b.mode(0o700);
                b
            };
            #[cfg(not(unix))]
            let builder = std::fs::DirBuilder::new();
            let base = std::env::temp_dir();
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos());
            let mut last = String::new();
            for n in 0..64u32 {
                let d = base.join(format!(
                    "moebius_extract_{}_{:08x}",
                    std::process::id(),
                    stamp.wrapping_add(n.wrapping_mul(0x9E37_79B9))
                ));
                match builder.create(&d) {
                    Ok(()) => return Ok(d),
                    Err(e) => last = e.to_string(),
                }
            }
            Err(format!("could not make a temporary folder: {last}"))
        })
        .clone()?;
    let target = dir.join(name);
    // never write through a link left in the folder
    if std::fs::symlink_metadata(&target).is_ok() {
        std::fs::remove_file(&target).map_err(|e| e.to_string())?;
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    use std::io::Write;
    opts.open(&target)
        .and_then(|mut f| f.write_all(bytes))
        .map_err(|e| e.to_string())?;
    Ok(target)
}

fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let mut resp = ureq::get(url).call().map_err(|e| e.to_string())?;
    resp.body_mut()
        .with_config()
        .limit(256 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

fn fetch_json(url: &str) -> Result<Value, String> {
    let bytes = fetch(url)?;
    json::parse(&String::from_utf8_lossy(&bytes))
}

impl FilePicker {
    pub fn new(ctx: &egui::Context, start: &str, recent_files: &[String]) -> FilePicker {
        let (tx, rx) = channel();
        let mut seen: Vec<PathBuf> = Vec::new();
        for f in recent_files.iter().take(15) {
            if let Some(d) = Path::new(f).parent() {
                let d = d.to_path_buf();
                if !seen.contains(&d) && d.is_dir() {
                    seen.push(d);
                }
            }
        }
        let mut p = FilePicker {
            dir: home(),
            nav: Nav::Fs,
            entries: Vec::new(),
            selected: None,
            filename: String::new(),
            columns_text: String::new(),
            message: None,
            preview: None,
            preview_note: String::new(),
            recent_dirs: seen,
            tx,
            rx,
            generation: 0,
            scroll_to_selected: false,
            last_columns: None,
            ctx: ctx.clone(),
        };
        let start = PathBuf::from(start);
        p.navigate_to(if start.is_dir() { start } else { home() });
        p
    }

    fn columns(&self) -> Option<usize> {
        self.columns_text
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=1000).contains(n))
    }

    fn reset_selection(&mut self) {
        self.selected = None;
        self.filename.clear();
        self.preview = None;
        self.preview_note.clear();
    }

    // ---- navigation -------------------------------------------------------------------

    fn list_dir(dir: &Path) -> Vec<Entry> {
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(dir) else {
            return out;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let full = e.path();
            let Ok(meta) = std::fs::metadata(&full) else {
                continue;
            };
            let ext = ext_of(&name);
            if meta.is_dir() {
                out.push(Entry {
                    name,
                    display: None,
                    is_dir: true,
                    is_zip: false,
                    size: 0,
                    full,
                });
            } else if SUPPORTED.contains(&ext.as_str()) {
                out.push(Entry {
                    name,
                    display: None,
                    is_dir: false,
                    is_zip: false,
                    size: meta.len(),
                    full,
                });
            } else if ext == "zip" {
                out.push(Entry {
                    name,
                    display: None,
                    is_dir: false,
                    is_zip: true,
                    size: meta.len(),
                    full,
                });
            }
        }
        out.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        out
    }

    fn navigate_to(&mut self, dir: PathBuf) {
        if std::fs::read_dir(&dir).is_err() {
            return;
        }
        self.generation += 1;
        self.nav = Nav::Fs;
        self.dir = dir;
        self.message = None;
        self.reset_selection();
        self.entries = Self::list_dir(&self.dir);
    }

    fn list_zip(archive: &Archive, subdir: &str) -> Vec<Entry> {
        let mut dirs: Vec<String> = Vec::new();
        let mut files: Vec<Entry> = Vec::new();
        for e in &archive.entries {
            let Some(rest) = e.name.strip_prefix(subdir) else {
                continue;
            };
            if rest.is_empty() {
                continue;
            }
            let first = rest.split('/').next().unwrap_or("");
            if first.is_empty() || first.starts_with('.') || first == "__MACOSX" {
                continue;
            }
            if rest.contains('/') {
                if !dirs.iter().any(|d| d == first) {
                    dirs.push(first.to_string());
                }
            } else if SUPPORTED.contains(&ext_of(first).as_str()) {
                files.push(Entry {
                    name: first.to_string(),
                    display: None,
                    is_dir: false,
                    is_zip: false,
                    size: e.size as u64,
                    full: PathBuf::new(),
                });
            }
        }
        dirs.sort_by_key(|d| d.to_lowercase());
        files.sort_by_key(|f| f.name.to_lowercase());
        dirs.into_iter()
            .map(|name| Entry {
                name,
                display: None,
                is_dir: true,
                is_zip: false,
                size: 0,
                full: PathBuf::new(),
            })
            .chain(files)
            .collect()
    }

    fn enter_zip(
        &mut self,
        archive: Arc<Archive>,
        source: Option<PathBuf>,
        year: Option<String>,
        pack: Option<String>,
    ) {
        self.entries = Self::list_zip(&archive, "");
        self.nav = Nav::Zip {
            archive,
            source,
            subdir: String::new(),
            year,
            pack,
        };
        self.message = None;
        self.reset_selection();
    }

    fn enter_zip_subdir(&mut self, subdir: String) {
        if let Nav::Zip {
            archive,
            subdir: cur,
            ..
        } = &mut self.nav
        {
            self.entries = Self::list_zip(archive, &subdir);
            *cur = subdir;
        }
        self.reset_selection();
    }

    fn open_local_zip(&mut self, path: PathBuf) {
        let result = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(Archive::new);
        match result {
            Ok(a) => self.enter_zip(Arc::new(a), Some(path), None, None),
            Err(e) => self.message = Some(format!("Could not open zip: {e}")),
        }
    }

    fn colo_root(&mut self) {
        self.generation += 1;
        self.nav = Nav::ColoRoot;
        self.entries.clear();
        self.reset_selection();
        self.message = Some("Loading…".into());
        let (tx, g, ctx) = (self.tx.clone(), self.generation, self.ctx.clone());
        std::thread::spawn(move || {
            let r = fetch_json(&format!("{COLO_API}/year?rows=0")).map(|v| {
                v.as_array()
                    .unwrap_or(&[])
                    .iter()
                    .map(|y| {
                        let year = match y.get("year") {
                            Some(Value::Num(n)) => format!("{}", *n as i64),
                            Some(Value::Str(s)) => s.clone(),
                            _ => String::new(),
                        };
                        (
                            year,
                            y.get("packs").and_then(Value::as_f64).unwrap_or(0.0) as u64,
                        )
                    })
                    .collect()
            });
            let _ = tx.send(Msg::Years(g, r));
            ctx.request_repaint();
        });
    }

    fn colo_year(&mut self, year: String) {
        self.generation += 1;
        self.nav = Nav::ColoYear(year.clone());
        self.entries.clear();
        self.reset_selection();
        self.message = Some("Loading…".into());
        let (tx, g, ctx) = (self.tx.clone(), self.generation, self.ctx.clone());
        std::thread::spawn(move || {
            let r = fetch_json(&format!("{COLO_API}/year/{year}?rows=0")).map(|v| {
                v.as_array()
                    .unwrap_or(&[])
                    .iter()
                    .filter_map(|p| p.get("name").and_then(Value::as_str).map(str::to_string))
                    .collect()
            });
            let _ = tx.send(Msg::Packs(g, year, r));
            ctx.request_repaint();
        });
    }

    fn colo_pack(&mut self, year: String, pack: String) {
        self.generation += 1;
        self.message = Some(format!("Downloading {pack}…"));
        let (tx, g, ctx) = (self.tx.clone(), self.generation, self.ctx.clone());
        std::thread::spawn(move || {
            let r = (|| {
                let details = fetch_json(&format!("{COLO_API}/pack/{pack}?rows=0"))?;
                let loc = details
                    .get("pack_file_location")
                    .and_then(Value::as_str)
                    .ok_or("no download URL in API response")?
                    .to_string();
                let url = if loc.starts_with("http") {
                    loc
                } else {
                    format!("https://16colo.rs{loc}")
                };
                fetch(&url)
            })();
            let _ = tx.send(Msg::Pack(g, year, pack, r));
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Years(g, r) if g == self.generation => match r {
                    Ok(mut years) => {
                        years.sort_by(|a, b| b.0.cmp(&a.0));
                        self.entries = years
                            .into_iter()
                            .map(|(y, n)| Entry {
                                display: Some(format!(
                                    "{y}  ({n} pack{})",
                                    if n == 1 { "" } else { "s" }
                                )),
                                name: y,
                                is_dir: true,
                                is_zip: false,
                                size: 0,
                                full: PathBuf::new(),
                            })
                            .collect();
                        self.message = None;
                    }
                    Err(e) => self.message = Some(format!("Could not load 16colo.rs: {e}")),
                },
                Msg::Packs(g, year, r) if g == self.generation => match r {
                    Ok(mut packs) => {
                        packs.sort_by_key(|p| p.to_lowercase());
                        self.entries = packs
                            .into_iter()
                            .map(|name| Entry {
                                name,
                                display: None,
                                is_dir: true,
                                is_zip: false,
                                size: 0,
                                full: PathBuf::new(),
                            })
                            .collect();
                        self.message = None;
                    }
                    Err(e) => self.message = Some(format!("Could not load year {year}: {e}")),
                },
                Msg::Pack(g, year, pack, r) if g == self.generation => {
                    match r.and_then(Archive::new) {
                        Ok(a) => self.enter_zip(Arc::new(a), None, Some(year), Some(pack)),
                        Err(e) => self.message = Some(format!("Could not load pack: {e}")),
                    }
                }
                _ => {}
            }
        }
    }

    fn go(&mut self, g: Go) {
        match g {
            Go::Dir(d) => self.navigate_to(d),
            Go::ZipSub(s) => self.enter_zip_subdir(s),
            Go::ColoRoot => self.colo_root(),
            Go::ColoYear(y) => self.colo_year(y),
        }
    }

    fn go_up(&mut self) {
        let target = match &self.nav {
            Nav::Zip {
                subdir,
                source,
                year,
                ..
            } => {
                if subdir.is_empty() {
                    match (source, year) {
                        (Some(s), _) => s.parent().map(|p| Go::Dir(p.to_path_buf())),
                        (None, Some(y)) => Some(Go::ColoYear(y.clone())),
                        _ => None,
                    }
                } else {
                    let trimmed = subdir.trim_end_matches('/');
                    let parent = trimmed
                        .rfind('/')
                        .map_or(String::new(), |i| trimmed[..=i].to_string());
                    Some(Go::ZipSub(parent))
                }
            }
            Nav::ColoRoot => Some(Go::Dir(self.dir.clone())),
            Nav::ColoYear(_) => Some(Go::ColoRoot),
            Nav::Fs => self.dir.parent().map(|p| Go::Dir(p.to_path_buf())),
        };
        if let Some(t) = target {
            self.go(t);
        }
    }

    // ---- selection and preview --------------------------------------------------------

    fn select(&mut self, index: usize) {
        self.selected = Some(index);
        let Some(entry) = self.entries.get(index).cloned() else {
            return;
        };
        self.filename = entry.name.clone();
        self.preview = None;
        self.preview_note.clear();
        if entry.is_dir || entry.is_zip || matches!(self.nav, Nav::ColoRoot | Nav::ColoYear(_)) {
            return;
        }
        if entry.size > MAX_PREVIEW_BYTES || NO_PREVIEW.contains(&ext_of(&entry.name).as_str()) {
            self.preview_note = "No preview available".into();
            return;
        }
        let bytes = match &self.nav {
            Nav::Zip {
                archive, subdir, ..
            } => archive.read(&format!("{subdir}{}", entry.name)).ok(),
            _ => std::fs::read(&entry.full).ok(),
        };
        match bytes.and_then(|b| self.render_preview(&entry.name, &b)) {
            Some(p) => self.preview = Some(p),
            None => self.preview_note = "Could not render preview".into(),
        }
    }

    fn render_preview(&self, name: &str, bytes: &[u8]) -> Option<Preview> {
        let doc: Document =
            formats::read(bytes, Format::from_path(Path::new(name)), self.columns()).ok()?;
        let font = render::Font::for_document(&doc);
        let mode = if doc.ice_colors {
            render::Mode::Ice
        } else {
            render::Mode::BlinkOff
        };
        let img = render::render(&doc, &font, mode);
        // Fit within the panel (about 270 x 380) without enlarging, averaging when shrinking.
        let scale = (266.0 / img.width as f32)
            .min(380.0 / img.height as f32)
            .min(1.0);
        let (dw, dh) = (
            ((img.width as f32 * scale) as usize).max(1),
            ((img.height as f32 * scale) as usize).max(1),
        );
        let mut out = vec![0u8; dw * dh * 4];
        for y in 0..dh {
            let (y0, y1) = (
                y * img.height / dh,
                ((y + 1) * img.height / dh).max(y * img.height / dh + 1),
            );
            for x in 0..dw {
                let (x0, x1) = (
                    x * img.width / dw,
                    ((x + 1) * img.width / dw).max(x * img.width / dw + 1),
                );
                let mut sum = [0u32; 4];
                let mut n = 0u32;
                for yy in y0..y1.min(img.height) {
                    for xx in x0..x1.min(img.width) {
                        let i = (yy * img.width + xx) * 4;
                        for c in 0..4 {
                            sum[c] += u32::from(img.rgba[i + c]);
                        }
                        n += 1;
                    }
                }
                let o = (y * dw + x) * 4;
                for c in 0..4 {
                    out[o + c] = (sum[c] / n.max(1)) as u8;
                }
            }
        }
        let ci = egui::ColorImage::from_rgba_unmultiplied([dw, dh], &out);
        let tex = self
            .ctx
            .load_texture("picker_preview", ci, TextureOptions::LINEAR);
        let color_mode = if doc.extended_colors != Some(false) {
            if doc
                .data
                .iter()
                .any(|b| b.fg_rgb.is_some() || b.bg_rgb.is_some())
            {
                "True color"
            } else {
                "256 colors"
            }
        } else {
            "16 colors"
        };
        Some(Preview {
            tex,
            info: vec![
                Path::new(name)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
                format!("{} × {} • {}", doc.columns, doc.rows, color_mode),
                format_size(bytes.len() as u64),
            ],
        })
    }

    fn activate(&mut self, index: usize) -> Option<Outcome> {
        let entry = self.entries.get(index)?.clone();
        match &self.nav {
            Nav::ColoRoot => self.colo_year(entry.name),
            Nav::ColoYear(y) => {
                let y = y.clone();
                self.colo_pack(y, entry.name);
            }
            Nav::Zip {
                archive, subdir, ..
            } => {
                if entry.is_dir {
                    let s = format!("{subdir}{}/", entry.name);
                    self.enter_zip_subdir(s);
                } else {
                    let bytes = archive.read(&format!("{subdir}{}", entry.name));
                    match bytes.and_then(|b| extract_to_private_dir(&entry.name, &b)) {
                        Ok(target) => {
                            return Some(Outcome::Open {
                                path: target,
                                columns: self.columns(),
                                temp: true,
                            });
                        }
                        Err(e) => self.message = Some(format!("Could not extract: {e}")),
                    }
                }
            }
            Nav::Fs => {
                if entry.is_dir {
                    self.navigate_to(entry.full);
                } else if entry.is_zip {
                    self.open_local_zip(entry.full);
                } else {
                    return Some(Outcome::Open {
                        path: entry.full,
                        columns: self.columns(),
                        temp: false,
                    });
                }
            }
        }
        None
    }

    fn confirm(&mut self) -> Option<Outcome> {
        if let Some(i) = self.selected {
            return self.activate(i);
        }
        if !matches!(self.nav, Nav::Fs) {
            return None;
        }
        let typed = self.filename.trim();
        if typed.is_empty() {
            return None;
        }
        let mut full = PathBuf::from(typed);
        if full.is_relative() {
            full = self.dir.join(full);
        }
        if full.is_dir() {
            self.navigate_to(full);
        } else if full.is_file() && SUPPORTED.contains(&ext_of(&full.to_string_lossy()).as_str()) {
            return Some(Outcome::Open {
                path: full,
                columns: self.columns(),
                temp: false,
            });
        }
        None
    }

    // ---- drawing ----------------------------------------------------------------------

    fn crumbs(&self) -> Vec<(String, Option<Go>)> {
        let mut v: Vec<(String, Option<Go>)> = Vec::new();
        let fs_path = |v: &mut Vec<(String, Option<Go>)>, dir: &Path, last_current: bool| {
            let mut built = PathBuf::new();
            let comps: Vec<_> = dir.components().collect();
            for (i, c) in comps.iter().enumerate() {
                built.push(c.as_os_str());
                let label = match c {
                    std::path::Component::RootDir => "/".to_string(),
                    other => other.as_os_str().to_string_lossy().to_string(),
                };
                let current = last_current && i + 1 == comps.len();
                v.push((
                    label,
                    if current {
                        None
                    } else {
                        Some(Go::Dir(built.clone()))
                    },
                ));
            }
        };
        match &self.nav {
            Nav::Fs => fs_path(&mut v, &self.dir, true),
            Nav::ColoRoot => v.push(("16colo.rs".into(), None)),
            Nav::ColoYear(y) => {
                v.push(("16colo.rs".into(), Some(Go::ColoRoot)));
                v.push((y.clone(), None));
            }
            Nav::Zip {
                source,
                subdir,
                year,
                pack,
                ..
            } => {
                match (source, year) {
                    (Some(s), _) => {
                        if let Some(d) = s.parent() {
                            fs_path(&mut v, d, false);
                        }
                        let name = s
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default();
                        v.push((
                            name,
                            if subdir.is_empty() {
                                None
                            } else {
                                Some(Go::ZipSub(String::new()))
                            },
                        ));
                    }
                    (None, Some(y)) => {
                        v.push(("16colo.rs".into(), Some(Go::ColoRoot)));
                        v.push((y.clone(), Some(Go::ColoYear(y.clone()))));
                        let name = pack.clone().unwrap_or_else(|| "pack".into());
                        v.push((
                            name,
                            if subdir.is_empty() {
                                None
                            } else {
                                Some(Go::ZipSub(String::new()))
                            },
                        ));
                    }
                    _ => {}
                }
                let parts: Vec<&str> = subdir
                    .trim_end_matches('/')
                    .split('/')
                    .filter(|p| !p.is_empty())
                    .collect();
                let mut built = String::new();
                for (i, p) in parts.iter().enumerate() {
                    built.push_str(p);
                    built.push('/');
                    v.push((
                        p.to_string(),
                        if i + 1 < parts.len() {
                            Some(Go::ZipSub(built.clone()))
                        } else {
                            None
                        },
                    ));
                }
            }
        }
        v
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let mut go: Option<Go> = None;
        let in_colo = matches!(self.nav, Nav::ColoRoot | Nav::ColoYear(_))
            || matches!(&self.nav, Nav::Zip { year: Some(_), .. });
        let current = if matches!(self.nav, Nav::Fs) {
            Some(self.dir.clone())
        } else {
            None
        };
        if cfg!(windows) {
            heading(ui, "Drives");
            for letter in b'A'..=b'Z' {
                let root = PathBuf::from(format!("{}:\\", letter as char));
                if std::fs::read_dir(&root).is_ok()
                    && item(ui, &format!("{}:", letter as char), false, None)
                {
                    go = Some(Go::Dir(root));
                }
            }
        }
        heading(ui, "Bookmarks");
        let h = home();
        for (label, p) in [
            ("Home", h.clone()),
            ("Desktop", h.join("Desktop")),
            ("Downloads", h.join("Downloads")),
            ("Documents", h.join("Documents")),
            ("Pictures", h.join("Pictures")),
        ] {
            if p.is_dir() && item(ui, label, current.as_ref() == Some(&p), None) {
                go = Some(Go::Dir(p));
            }
        }
        heading(ui, "Recent");
        if self.recent_dirs.is_empty() {
            ui.label(
                RichText::new("None")
                    .italics()
                    .size(12.0)
                    .color(Color32::from_white_alpha(70)),
            );
        }
        for d in self.recent_dirs.clone() {
            let name = d.file_name().map_or_else(
                || d.display().to_string(),
                |n| n.to_string_lossy().to_string(),
            );
            if item(
                ui,
                &name,
                current.as_ref() == Some(&d),
                Some(d.display().to_string()),
            ) {
                go = Some(Go::Dir(d));
            }
        }
        heading(ui, "Online");
        if item(ui, "16colo.rs", in_colo, None) {
            go = Some(Go::ColoRoot);
        }
        if let Some(g) = go {
            self.go(g);
        }
    }

    fn list(&mut self, ui: &mut egui::Ui) -> Option<Outcome> {
        let mut out = None;
        let mut go: Option<Go> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let crumbs = self.crumbs();
            for (i, (label, target)) in crumbs.iter().enumerate() {
                if i > 0 {
                    ui.label(
                        RichText::new("›")
                            .size(11.0)
                            .color(Color32::from_white_alpha(64)),
                    );
                }
                match target {
                    Some(t) => {
                        if ui
                            .add(
                                egui::Label::new(
                                    RichText::new(label)
                                        .size(11.0)
                                        .color(Color32::from_white_alpha(166)),
                                )
                                .sense(Sense::click()),
                            )
                            .clicked()
                        {
                            go = Some(t.clone());
                        }
                    }
                    None => {
                        ui.label(
                            RichText::new(label)
                                .size(11.0)
                                .color(Color32::from_white_alpha(230)),
                        );
                    }
                }
            }
        });
        ui.separator();
        // keyboard
        let typing = ui.ctx().egui_wants_keyboard_input();
        let (down, up, enter, back) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Backspace),
            )
        });
        if !typing {
            if down
                && self
                    .selected
                    .map_or(!self.entries.is_empty(), |s| s + 1 < self.entries.len())
            {
                self.select(self.selected.map_or(0, |s| s + 1));
                self.scroll_to_selected = true;
            }
            if up && self.selected.is_some_and(|s| s > 0) {
                self.select(self.selected.unwrap_or(1) - 1);
                self.scroll_to_selected = true;
            }
            if enter {
                if let Some(s) = self.selected {
                    out = self.activate(s);
                }
            }
            if back {
                self.go_up();
            }
        }
        let height = ui.available_height();
        egui::ScrollArea::vertical()
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(m) = &self.message {
                    ui.label(
                        RichText::new(m)
                            .size(12.0)
                            .color(Color32::from_white_alpha(90)),
                    );
                } else if self.entries.is_empty() {
                    ui.label(
                        RichText::new("No supported files in this folder")
                            .size(12.0)
                            .color(Color32::from_white_alpha(90)),
                    );
                }
                let colo = matches!(self.nav, Nav::ColoRoot | Nav::ColoYear(_));
                let mut clicked = None;
                let mut dbl = None;
                for (i, e) in self.entries.iter().enumerate() {
                    let (rect, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
                    let selected = self.selected == Some(i);
                    if selected {
                        let a = if resp.hovered() { 97 } else { 71 };
                        ui.painter().rect_filled(
                            rect,
                            3.0,
                            Color32::from_rgba_unmultiplied(100, 140, 255, a),
                        );
                        if self.scroll_to_selected {
                            resp.scroll_to_me(None);
                        }
                    } else if resp.hovered() {
                        ui.painter()
                            .rect_filled(rect, 3.0, Color32::from_white_alpha(15));
                    }
                    let icon = if e.is_dir {
                        "📁"
                    } else if e.is_zip {
                        "🗜"
                    } else {
                        "📄"
                    };
                    let p = ui.painter();
                    p.text(
                        Pos2::new(rect.left() + 10.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        icon,
                        FontId::proportional(12.0),
                        Color32::from_white_alpha(200),
                    );
                    let name_col = Color32::from_white_alpha(if e.is_dir { 153 } else { 224 });
                    p.text(
                        Pos2::new(rect.left() + 32.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        e.display.as_deref().unwrap_or(&e.name),
                        FontId::proportional(12.0),
                        name_col,
                    );
                    if !e.is_dir && !colo {
                        p.text(
                            Pos2::new(rect.right() - 10.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            format_size(e.size),
                            FontId::proportional(11.0),
                            Color32::from_white_alpha(90),
                        );
                    }
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                    if resp.double_clicked() {
                        dbl = Some(i);
                    }
                }
                if let Some(i) = clicked {
                    self.select(i);
                }
                if let Some(i) = dbl {
                    out = self.activate(i);
                }
            });
        self.scroll_to_selected = false;
        if let Some(g) = go {
            self.go(g);
        }
        out
    }

    fn preview_panel(&self, ui: &mut egui::Ui) {
        let avail = ui.available_size();
        let wrap = Vec2::new(avail.x, (avail.y - 70.0).max(40.0));
        let (rect, _) = ui.allocate_exact_size(wrap, Sense::hover());
        if let Some(p) = &self.preview {
            let size = p.tex.resolution_vec2();
            let r = Rect::from_center_size(rect.center(), size);
            ui.painter().image(
                p.tex.id(),
                r,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        ui.add_space(6.0);
        if let Some(p) = &self.preview {
            ui.label(
                RichText::new(&p.info[0])
                    .size(12.0)
                    .color(Color32::from_white_alpha(230)),
            );
            for line in &p.info[1..] {
                ui.label(
                    RichText::new(line)
                        .size(11.0)
                        .color(Color32::from_white_alpha(100)),
                );
            }
        } else if !self.preview_note.is_empty() {
            ui.label(
                RichText::new(&self.preview_note)
                    .size(11.0)
                    .color(Color32::from_white_alpha(100)),
            );
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<Outcome> {
        self.poll();
        let mut result = None;
        if popup::show(
            ctx,
            "openfiles",
            "Open Files",
            Vec2::new(940.0, 560.0),
            false,
            false,
            |ui| {
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    result = Some(Outcome::Cancel);
                }
                let full = ui.available_rect_before_wrap();
                let body =
                    Rect::from_min_size(full.min, Vec2::new(full.width(), full.height() - 46.0));
                let (side_w, prev_w) = (160.0, 280.0);
                let side = Rect::from_min_size(body.min, Vec2::new(side_w, body.height()));
                let prev = Rect::from_min_max(
                    Pos2::new(body.right() - prev_w, body.top()),
                    body.right_bottom(),
                );
                let center = Rect::from_min_max(
                    Pos2::new(side.right(), body.top()),
                    Pos2::new(prev.left(), body.bottom()),
                );
                ui.painter().rect_filled(side, 0.0, DARK_VIEW);
                ui.painter()
                    .vline(side.right(), body.y_range(), Stroke::new(1.0, DARK_BORDER));
                ui.painter()
                    .vline(prev.left(), body.y_range(), Stroke::new(1.0, DARK_BORDER));
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(side.shrink2(Vec2::new(4.0, 0.0))),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("side")
                            .show(ui, |ui| self.sidebar(ui));
                    },
                );
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(center.shrink2(Vec2::new(6.0, 4.0))),
                    |ui| {
                        if let Some(o) = self.list(ui) {
                            result = Some(o);
                        }
                    },
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(prev.shrink(6.0)), |ui| {
                    self.preview_panel(ui)
                });
                // footer
                let foot = Rect::from_min_max(
                    Pos2::new(full.left(), body.bottom() + 6.0),
                    full.right_bottom(),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(foot), |ui| {
                    ui.horizontal(|ui| {
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut self.filename)
                                .hint_text("Filename")
                                .desired_width(420.0),
                        );
                        if r.changed() {
                            self.selected = None;
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            result = self.confirm();
                        }
                        ui.label("Columns");
                        let c = ui.add(
                            egui::TextEdit::singleline(&mut self.columns_text)
                                .hint_text("auto")
                                .desired_width(50.0),
                        );
                        c.on_hover_text(
                            "Override the canvas width when opening ANSI files. Leave empty to auto-detect (SAUCE, then heuristics).",
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let can = self.selected.is_some() || !self.filename.trim().is_empty();
                            if ui.add_enabled(can, egui::Button::new("Open")).clicked() {
                                result = self.confirm();
                            }
                            if ui.button("Cancel").clicked() {
                                result = Some(Outcome::Cancel);
                            }
                        });
                    });
                });
            },
        ) {
            result = Some(Outcome::Cancel);
        }
        // changing the width override re-renders the preview
        let cols = self.columns();
        if cols != self.last_columns {
            self.last_columns = cols;
            if let Some(i) = self.selected {
                self.select(i);
            }
        }
        result
    }
}
