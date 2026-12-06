//! The animation panel (legacy `animation_panel.js`): frame transport, per-frame settings,
//! frame cards you can drag to reorder, and flip playback.

use eframe::egui::{self, Color32, RichText, Sense, Stroke, Vec2};
use moebius2_editor::Editor;
use std::time::{Duration, Instant};

const REVEALS: [(&str, &str); 10] = [
    ("inchworm", "Inchworm"),
    ("instant", "Instant"),
    ("wipe_down", "Wipe Down"),
    ("wipe_up", "Wipe Up"),
    ("wipe_left", "Wipe Left"),
    ("wipe_right", "Wipe Right"),
    ("diagonal", "Diagonal"),
    ("starburst", "Starburst"),
    ("scramble", "Scramble"),
    ("checkerboard", "Checkerboard"),
];

pub struct Stream {
    bytes: Vec<u8>,
    pos: usize,
    next_at: Instant,
}

pub struct AnimationState {
    pub playing: bool,
    next_at: Option<Instant>,
    drag: Option<usize>,
    pub stream: Option<Stream>,
    /// Bytes shown per 16 ms tick while streaming.
    pub speed: usize,
    /// The stream moved since the canvas was last drawn.
    pub stream_dirty: bool,
}

impl Default for AnimationState {
    fn default() -> AnimationState {
        AnimationState {
            playing: false,
            next_at: None,
            drag: None,
            stream: None,
            speed: 80,
            stream_dirty: false,
        }
    }
}

const SPEEDS: [(usize, &str); 6] = [
    (4, "2400 baud"),
    (12, "9600 baud"),
    (80, "Slow"),
    (200, "Medium"),
    (600, "Fast"),
    (5000, "Max"),
];

fn delay_of(ed: &Editor, idx: usize) -> u64 {
    let Some(a) = ed.doc.animation.as_ref() else {
        return 100;
    };
    let d = a.frames.get(idx).map_or(0.0, |f| f.delay_ms);
    if d > 0.0 {
        d.round() as u64
    } else {
        (1000.0 / a.fps.max(1.0)).round() as u64
    }
}

impl AnimationState {
    pub fn start(&mut self, ed: &Editor) {
        self.playing = true;
        self.next_at = Some(Instant::now() + Duration::from_millis(delay_of(ed, ed.current_frame)));
    }

    pub fn stop(&mut self) {
        self.playing = false;
        self.next_at = None;
        self.stop_stream();
    }

    pub fn start_stream(&mut self, ed: &Editor) {
        if self.stream.is_some() {
            return;
        }
        if let Some(bytes) = libtextmode::ansimation::generate_stream(&ed.doc) {
            if !bytes.is_empty() {
                self.stream = Some(Stream {
                    bytes,
                    pos: 0,
                    next_at: Instant::now(),
                });
                self.stream_dirty = true;
            }
        }
    }

    pub fn stop_stream(&mut self) {
        if self.stream.take().is_some() {
            self.stream_dirty = true;
        }
    }

    pub fn progress(&self) -> f32 {
        self.stream
            .as_ref()
            .map_or(0.0, |s| s.pos as f32 / s.bytes.len().max(1) as f32)
    }

    /// The document as the stream has drawn it so far.
    pub fn stream_doc(&self, ed: &Editor) -> Option<libtextmode::document::Document> {
        let s = self.stream.as_ref()?;
        let mut end = s.pos.min(s.bytes.len());
        // Do not cut inside an escape sequence.
        if let Some(esc) = s.bytes[..end].iter().rposition(|&b| b == 0x1b) {
            let done = s.bytes[esc + 1..end]
                .iter()
                .skip(1)
                .any(|b| (0x40..=0x7e).contains(b));
            if !done {
                end = esc;
            }
        }
        let opts = libtextmode::ansi::ParseOptions {
            columns: Some(ed.doc.columns),
        };
        let mut d = libtextmode::ansi::parse(&s.bytes[..end], &opts);
        let want = ed.doc.columns * ed.doc.rows;
        d.data.resize(want, libtextmode::document::BLANK);
        d.columns = ed.doc.columns;
        d.rows = ed.doc.rows;
        d.palette = ed.doc.palette;
        d.font_name = ed.doc.font_name.clone();
        d.use_9px_font = ed.doc.use_9px_font;
        d.ice_colors = ed.doc.ice_colors;
        Some(d)
    }

    /// Advance the playback; returns how long until the next change, if playing.
    pub fn tick(&mut self, ed: &mut Editor) -> Option<Duration> {
        if let Some(s) = self.stream.as_mut() {
            let now = Instant::now();
            if now >= s.next_at {
                s.pos = (s.pos + self.speed).min(s.bytes.len());
                s.next_at = now + Duration::from_millis(16);
                self.stream_dirty = true;
                if s.pos >= s.bytes.len() {
                    self.stop_stream();
                    return None;
                }
            }
            return Some(Duration::from_millis(16));
        }
        if !self.playing {
            return None;
        }
        let n = ed.frame_count();
        if n == 0 {
            self.stop();
            return None;
        }
        let now = Instant::now();
        if self.next_at.is_some_and(|t| now >= t) {
            let next = (ed.current_frame + 1) % n;
            ed.goto_frame(next as i64);
            self.next_at = Some(now + Duration::from_millis(delay_of(ed, ed.current_frame)));
        }
        self.next_at
            .map(|t| t.saturating_duration_since(Instant::now()))
    }
}

fn is_break(ed: &Editor, idx: usize) -> bool {
    use libtextmode::json::Value;
    ed.doc
        .animation
        .as_ref()
        .and_then(|a| a.frames.get(idx))
        .is_none_or(|f| !matches!(f.scene_break, Some(Value::Bool(false))))
}

pub fn show(ui: &mut egui::Ui, ed: &mut Editor, st: &mut AnimationState) {
    let n = ed.frame_count();
    if n == 0 {
        return;
    }
    let cur = ed.current_frame.min(n - 1);
    let idle = !st.playing && st.stream.is_none();
    ui.horizontal_wrapped(|ui| {
        let btn = |ui: &mut egui::Ui, glyph: &str, tip: &str, enabled: bool| {
            ui.add_enabled(enabled, egui::Button::new(glyph))
                .on_hover_text(tip)
                .clicked()
        };
        if btn(ui, "⏮", "First frame", idle) {
            ed.goto_frame(0);
        }
        if btn(ui, "◀", "Previous frame", idle) {
            ed.goto_frame(cur.saturating_sub(1) as i64);
        }
        if btn(
            ui,
            if st.playing { "⏸" } else { "▶" },
            "Play frames (flip)",
            true,
        ) {
            if st.playing {
                st.stop();
            } else {
                st.start(ed);
            }
        }
        let streaming = st.stream.is_some();
        if btn(
            ui,
            if streaming { "⏸" } else { "▶~" },
            "Play as ANSImation (streaming)",
            !st.playing,
        ) {
            if streaming {
                st.stop_stream();
            } else {
                st.start_stream(ed);
            }
        }
        if btn(ui, "▶|", "Next frame", idle) {
            ed.goto_frame((cur + 1).min(n - 1) as i64);
        }
        if btn(ui, "⏭", "Last frame", idle) {
            ed.goto_frame(n as i64 - 1);
        }
        ui.label(format!("Frame {} / {}", cur + 1, n));
        let fps = ed.doc.animation.as_ref().map_or(8.0, |a| a.fps);
        let mut fps_v = fps;
        ui.label("FPS");
        if ui
            .add(
                egui::DragValue::new(&mut fps_v)
                    .range(1.0..=60.0)
                    .speed(0.2),
            )
            .changed()
        {
            ed.set_animation_fps(fps_v);
        }
        let (delay, reveal) = ed
            .doc
            .animation
            .as_ref()
            .and_then(|a| a.frames.get(cur))
            .map_or((0.0, String::new()), |f| (f.delay_ms, f.reveal.clone()));
        let mut delay_v = delay;
        ui.label("Delay");
        if ui
            .add_enabled(
                idle,
                egui::DragValue::new(&mut delay_v)
                    .range(0.0..=60000.0)
                    .speed(10.0)
                    .suffix(" ms"),
            )
            .changed()
        {
            ed.set_frame_delay(cur as i64, delay_v);
        }
        let current = if reveal.is_empty() {
            "inchworm"
        } else {
            reveal.as_str()
        };
        let shown = REVEALS
            .iter()
            .find(|(k, _)| *k == current)
            .map_or("Inchworm", |(_, n)| *n);
        ui.label("Reveal");
        egui::ComboBox::from_id_salt("reveal")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (key, name) in REVEALS {
                    if ui.selectable_label(current == key, name).clicked() && idle {
                        ed.set_frame_reveal(cur as i64, key);
                    }
                }
            });
        ui.label("Speed");
        let speed_name = SPEEDS
            .iter()
            .find(|(v, _)| *v == st.speed)
            .map_or("Custom", |(_, n)| *n);
        egui::ComboBox::from_id_salt("speed")
            .selected_text(speed_name)
            .show_ui(ui, |ui| {
                for (v, n) in SPEEDS {
                    ui.selectable_value(&mut st.speed, v, n);
                }
            });
        if st.stream.is_some() {
            ui.add(egui::ProgressBar::new(st.progress()).desired_width(120.0));
        }
        let mut sb = is_break(ed, cur);
        if ui
            .add_enabled(
                idle && cur != 0,
                egui::Checkbox::new(&mut sb, "Scene Break"),
            )
            .changed()
        {
            ed.set_scene_break(cur as i64, sb);
        }
        if btn(ui, "+ Clone", "Clone current frame (sub-frame)", idle) {
            ed.clone_frame(cur as i64);
        }
        if btn(ui, "+ Sub", "Add blank sub-frame", idle) {
            ed.add_blank_frame(cur as i64, false);
        }
        if btn(
            ui,
            "+ Scene",
            "Add blank scene (new scene break frame)",
            idle,
        ) {
            ed.add_blank_frame(cur as i64, true);
        }
        if btn(ui, "✕ Del", "Delete current frame", idle && n > 1) {
            ed.delete_frame(cur as i64);
        }
    });
    // frame cards
    let mut cards: Vec<egui::Rect> = Vec::new();
    egui::ScrollArea::horizontal()
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for i in 0..n {
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(64.0, 40.0), Sense::click_and_drag());
                    cards.push(rect);
                    let active = i == cur;
                    let brk = is_break(ed, i);
                    ui.painter().rect_filled(
                        rect,
                        3.0,
                        if active {
                            Color32::from_white_alpha(40)
                        } else {
                            Color32::from_white_alpha(14)
                        },
                    );
                    let border = if brk {
                        Color32::from_rgb(96, 130, 200)
                    } else {
                        Color32::from_white_alpha(50)
                    };
                    ui.painter().rect_stroke(
                        rect,
                        3.0,
                        Stroke::new(if active { 2.0 } else { 1.0 }, border),
                        egui::StrokeKind::Inside,
                    );
                    let (d, r) = ed
                        .doc
                        .animation
                        .as_ref()
                        .and_then(|a| a.frames.get(i))
                        .map_or((0.0, String::new()), |f| (f.delay_ms, f.reveal.clone()));
                    ui.painter().text(
                        rect.center() - Vec2::new(0.0, 7.0),
                        egui::Align2::CENTER_CENTER,
                        (i + 1).to_string(),
                        egui::FontId::proportional(13.0),
                        Color32::WHITE,
                    );
                    let sub = if d > 0.0 {
                        format!("{d}ms")
                    } else if r.is_empty() {
                        "inchworm".into()
                    } else {
                        r
                    };
                    ui.painter().text(
                        rect.center() + Vec2::new(0.0, 9.0),
                        egui::Align2::CENTER_CENTER,
                        sub,
                        egui::FontId::proportional(9.0),
                        Color32::from_gray(150),
                    );
                    resp.clone().on_hover_text(if brk {
                        "Scene break — drag to reorder"
                    } else {
                        "Sub-frame — drag to reorder"
                    });
                    if resp.clicked() && idle {
                        ed.goto_frame(i as i64);
                    }
                    if resp.drag_started() && idle {
                        st.drag = Some(i);
                    }
                }
            });
        });
    if let Some(from) = st.drag {
        if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            let gap = cards
                .iter()
                .position(|r| p.x < r.center().x)
                .unwrap_or(cards.len());
            if let Some(r) = cards.get(gap).or(cards.last()) {
                let x = if gap >= cards.len() {
                    r.right()
                } else {
                    r.left()
                };
                ui.painter().line_segment(
                    [egui::pos2(x, r.top()), egui::pos2(x, r.bottom())],
                    Stroke::new(2.0, Color32::from_rgb(96, 130, 200)),
                );
            }
            if ui.input(|i| i.pointer.any_released()) {
                if gap != from && gap != from + 1 {
                    ed.move_frame(from as i64, gap as i64);
                }
                st.drag = None;
            }
        } else {
            st.drag = None;
        }
    }
    let _ = RichText::new("");
}
