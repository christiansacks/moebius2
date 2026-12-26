//! Collaboration client: the state and message handling of the legacy `Connection` class, without
//! any networking. The caller moves text frames between a WebSocket and
//! [`Editor::collab_receive`] / [`Collab::sent`], and calls [`Editor::collab_tick`] as time passes.

use crate::cursor::{CursorMode, Selection};
use crate::ops::Clip;
use crate::Editor;
use libtextmode::document::{Block, Document, BLANK};
use libtextmode::edit::uncompress_cells;
use libtextmode::json::{self, Value};
use libtextmode::layers::{make_layer, Animation, Frame, Layer};
use libtextmode::palette::{has_ansi_palette, has_c64_palette, Rgb};
use std::collections::BTreeMap;

pub mod action {
    pub const CONNECTED: i64 = 0;
    pub const REFUSED: i64 = 1;
    pub const JOIN: i64 = 2;
    pub const LEAVE: i64 = 3;
    pub const CURSOR: i64 = 4;
    pub const SELECTION: i64 = 5;
    pub const OPERATION: i64 = 7;
    pub const HIDE_CURSOR: i64 = 8;
    pub const DRAW: i64 = 9;
    pub const CHAT: i64 = 10;
    pub const STATUS: i64 = 11;
    pub const SAUCE: i64 = 12;
    pub const ICE_COLORS: i64 = 13;
    pub const USE_9PX_FONT: i64 = 14;
    pub const CHANGE_FONT: i64 = 15;
    pub const SET_CANVAS_SIZE: i64 = 16;
    pub const PASTE_AS_SELECTION: i64 = 17;
    pub const ROTATE: i64 = 18;
    pub const FLIP_X: i64 = 19;
    pub const FLIP_Y: i64 = 20;
    pub const SET_BG: i64 = 21;
    pub const FRAME_DRAW: i64 = 22;
    pub const FRAME_ADD: i64 = 23;
    pub const FRAME_DELETE: i64 = 24;
    pub const FRAME_MOVE: i64 = 25;
    pub const FRAME_META: i64 = 26;
    pub const FRAME_CLONE: i64 = 27;
}

pub const STATUS_ACTIVE: i64 = 0;
pub const STATUS_IDLE: i64 = 1;
pub const STATUS_AWAY: i64 = 2;

const IDLE_AFTER_MS: u64 = 60 * 1000;
/// Largest canvas accepted from a server (the server's own limit): 16M cells.
const MAX_WIRE_CELLS: usize = 1 << 24;
const AWAY_AFTER_IDLE_MS: u64 = 4 * 60 * 1000;

/// Something the interface should react to: a chat panel update (`chat.*`) or a document
/// notification (`doc.*`). Arguments are JSON values, `null` for missing ones.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub name: String,
    pub args: Vec<Value>,
}

fn note(name: &str, args: Vec<Value>) -> Note {
    Note {
        name: name.to_string(),
        args,
    }
}

/// Another user's cursor as drawn on the canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteCursor {
    pub mode: CursorMode,
    pub x: i64,
    pub y: i64,
    pub hidden: bool,
    pub selection: Selection,
    pub operation: Option<Clip>,
}

impl RemoteCursor {
    fn new() -> RemoteCursor {
        RemoteCursor {
            mode: CursorMode::Editing,
            x: 0,
            y: 0,
            hidden: true,
            selection: Selection {
                sx: 0,
                sy: 0,
                dx: 0,
                dy: 0,
            },
            operation: None,
        }
    }

    fn move_to(&mut self, x: i64, y: i64) {
        self.hidden = false;
        self.x = x;
        self.y = y;
        if self.mode == CursorMode::Selection {
            self.selection.dx = x;
            self.selection.dy = y;
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct User {
    pub nick: Option<String>,
    pub group: Option<String>,
    pub status: i64,
    pub cursor: Option<RemoteCursor>,
    pub last_row: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct Collab {
    pub nick: String,
    pub group: String,
    pub connected: bool,
    pub ready: bool,
    pub id: i64,
    pub status: i64,
    pub animation_server: bool,
    pub users: BTreeMap<i64, User>,
    queued: Vec<Value>,
    /// Notifications for the interface, oldest first.
    pub notes: Vec<Note>,
    deferred: Vec<Note>,
    /// Text frames waiting to be sent to the server, oldest first.
    pub sent: Vec<String>,
    now_ms: u64,
    idle_at: Option<u64>,
    away_at: Option<u64>,
}

fn num(v: f64) -> Value {
    Value::Num(v)
}

fn int(v: i64) -> Value {
    Value::Num(v as f64)
}

fn obj(items: Vec<(&str, Value)>) -> Value {
    Value::Obj(items.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn text_or_null(s: &Option<String>) -> Value {
    s.as_ref().map_or(Value::Null, |s| Value::Str(s.clone()))
}

fn rgb_to_value(c: Rgb) -> Value {
    obj(vec![
        ("r", num(c.r.into())),
        ("g", num(c.g.into())),
        ("b", num(c.b.into())),
    ])
}

/// A cell as the protocol carries it (absent colour fields are left out).
pub fn block_to_value(b: &Block) -> Value {
    let mut o = vec![
        ("code", num(b.code.into())),
        ("fg", num(b.fg.into())),
        ("bg", num(b.bg.into())),
    ];
    if let Some(c) = b.fg_rgb {
        o.push(("fg_rgb", rgb_to_value(c)));
    }
    if let Some(c) = b.bg_rgb {
        o.push(("bg_rgb", rgb_to_value(c)));
    }
    if let Some(i) = b.fg_idx {
        o.push(("fg_idx", num(i.into())));
    }
    if let Some(i) = b.bg_idx {
        o.push(("bg_idx", num(i.into())));
    }
    obj(o)
}

fn rgb_from(v: Option<&Value>) -> Option<Rgb> {
    let v = v.filter(|v| matches!(v, Value::Obj(_)))?;
    let c = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0) as u8;
    Some(Rgb {
        r: c("r"),
        g: c("g"),
        b: c("b"),
    })
}

pub fn block_from_value(v: &Value) -> Option<Block> {
    if !matches!(v, Value::Obj(_)) {
        return None;
    }
    let n = |k: &str, d: f64| v.get(k).and_then(Value::as_f64).unwrap_or(d);
    Some(Block {
        code: n("code", 32.0) as u8,
        fg: n("fg", 7.0) as u8,
        bg: n("bg", 0.0) as u8,
        fg_rgb: rgb_from(v.get("fg_rgb")),
        bg_rgb: rgb_from(v.get("bg_rgb")),
        fg_idx: v.get("fg_idx").and_then(Value::as_f64).map(|i| i as u32),
        bg_idx: v.get("bg_idx").and_then(Value::as_f64).map(|i| i as u32),
    })
}

fn clip_from_value(v: &Value) -> Option<Clip> {
    let columns = v.get("columns")?.as_f64()? as usize;
    let rows = v.get("rows")?.as_f64()? as usize;
    let data = v
        .get("data")?
        .as_array()?
        .iter()
        .map(block_from_value)
        .collect();
    Some(Clip {
        columns,
        rows,
        data,
        transparent: v.get("transparent").is_some_and(Value::truthy),
        underneath: v.get("underneath").is_some_and(Value::truthy),
        is_move: v.get("is_move_operation").is_some_and(Value::truthy),
    })
}

fn clip_to_value(c: &Clip) -> Value {
    obj(vec![
        ("columns", int(c.columns as i64)),
        ("rows", int(c.rows as i64)),
        (
            "data",
            Value::Arr(
                c.data
                    .iter()
                    .map(|b| b.as_ref().map_or(Value::Null, block_to_value))
                    .collect(),
            ),
        ),
    ])
}

/// A clip plus the plain text it was copied as, in the form another Moebius window can read back
/// to recover the colours (the system clipboard itself only carries the text).
pub fn clip_share_json(text: &str, clip: &Clip) -> String {
    let mut v = clip_to_value(clip);
    if let Value::Obj(o) = &mut v {
        o.push(("text".into(), Value::Str(text.to_string())));
        o.push(("transparent".into(), Value::Bool(clip.transparent)));
        o.push(("underneath".into(), Value::Bool(clip.underneath)));
    }
    libtextmode::json::write(&v)
}

/// The clip in `json` (see `clip_share_json`), if it was copied as exactly `text`.
pub fn clip_from_share_json(json: &str, text: &str) -> Option<Clip> {
    let norm = |s: &str| s.replace("\r\n", "\n");
    let v = libtextmode::json::parse(json).ok()?;
    if norm(v.get("text")?.as_str()?) != norm(text) {
        return None;
    }
    clip_from_value(&v)
}

fn int_of(v: Option<&Value>) -> i64 {
    v.and_then(Value::as_f64).unwrap_or(0.0) as i64
}

fn str_of(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).unwrap_or("").to_string()
}

fn bool_of(v: Option<&Value>) -> bool {
    v.is_some_and(Value::truthy)
}

fn background_layer(data: Vec<Block>) -> Layer {
    let mut l = make_layer("Background", 0, 0);
    l.data = data.into_iter().map(Some).collect();
    l
}

/// The document a server sends: header fields plus run-length coded cells.
fn doc_from_wire(v: &Value) -> Option<Document> {
    let columns = v.get("columns")?.as_f64()? as usize;
    let rows = v.get("rows")?.as_f64()? as usize;
    if columns == 0 || rows == 0 || columns.checked_mul(rows)? > MAX_WIRE_CELLS {
        return None;
    }
    let mut doc = Document::new(columns, rows);
    doc.title = str_of(v.get("title"));
    doc.author = str_of(v.get("author"));
    doc.group = str_of(v.get("group"));
    doc.date = str_of(v.get("date"));
    doc.comments = str_of(v.get("comments"));
    if let Some(f) = v.get("font_name").and_then(Value::as_str) {
        doc.font_name = f.to_string();
    }
    doc.ice_colors = bool_of(v.get("ice_colors"));
    doc.use_9px_font = bool_of(v.get("use_9px_font"));
    doc.c64_background = v
        .get("c64_background")
        .and_then(Value::as_f64)
        .map(|b| b as u8);
    if let Some(Value::Arr(items)) = v.get("palette") {
        let pal: Vec<Rgb> = items
            .iter()
            .map(|c| rgb_from(Some(c)).unwrap_or(Rgb { r: 0, g: 0, b: 0 }))
            .collect();
        if has_c64_palette(&pal) && !has_ansi_palette(&pal) {
            doc.palette = libtextmode::document::PaletteKind::C64;
        }
    }
    let cells = uncompress_cells(v.get("compressed_data")?)?;
    let has_ext = cells.iter().any(|b| {
        b.fg_rgb.is_some() || b.bg_rgb.is_some() || b.fg_idx.is_some() || b.bg_idx.is_some()
    });
    doc.extended_colors = Some(bool_of(v.get("extended_colors")) || has_ext);
    doc.data = cells;
    Some(doc)
}

impl Collab {
    pub fn new(nick: &str, group: &str) -> Collab {
        Collab {
            nick: nick.to_string(),
            group: group.to_string(),
            connected: false,
            ready: false,
            id: 0,
            status: 0,
            animation_server: false,
            users: BTreeMap::new(),
            queued: Vec::new(),
            notes: Vec::new(),
            deferred: Vec::new(),
            sent: Vec::new(),
            now_ms: 0,
            idle_at: None,
            away_at: None,
        }
    }

    /// The first frame to send once the socket is open.
    pub fn open(&mut self, pass: &str) {
        let data = obj(vec![
            ("nick", Value::Str(self.nick.clone())),
            ("group", Value::Str(self.group.clone())),
            ("pass", Value::Str(pass.to_string())),
        ]);
        self.sent.push(frame(action::CONNECTED, &data));
    }

    fn stop_away_timers(&mut self) {
        self.idle_at = None;
        self.away_at = None;
    }

    fn start_away_timers(&mut self) {
        self.stop_away_timers();
        self.idle_at = Some(self.now_ms + IDLE_AFTER_MS);
    }

    fn set_status(&mut self, status: i64) {
        if self.status != status {
            self.status = status;
            let data = obj(vec![("id", int(self.id)), ("status", int(status))]);
            self.sent.push(frame(action::STATUS, &data));
        }
    }

    /// Queue a message; like the legacy client this also marks the user active again.
    fn send(&mut self, ty: i64, mut fields: Vec<(&str, Value)>) {
        fields.push(("id", int(self.id)));
        self.sent.push(frame(ty, &obj(fields)));
        if ty != action::CONNECTED {
            self.set_status(STATUS_ACTIVE);
            self.start_away_timers();
        }
    }

    /// Advance the clock; idle and away statuses are sent when their timers run out.
    pub fn tick(&mut self, now_ms: u64) {
        loop {
            let next = [
                self.idle_at.map(|t| (t, true)),
                self.away_at.map(|t| (t, false)),
            ]
            .into_iter()
            .flatten()
            .filter(|(t, _)| *t <= now_ms)
            .min_by_key(|(t, idle)| (*t, !*idle));
            let Some((t, idle)) = next else { break };
            self.now_ms = t;
            if idle {
                self.idle_at = None;
                self.set_status(STATUS_IDLE);
                self.away_at = Some(t + AWAY_AFTER_IDLE_MS);
            } else {
                self.away_at = None;
                self.set_status(STATUS_AWAY);
            }
        }
        self.now_ms = now_ms;
    }

    pub fn disconnected(&mut self) {
        self.stop_away_timers();
        self.connected = false;
        let ids: Vec<i64> = self.users.keys().copied().collect();
        for id in ids {
            self.leave(id, false);
            // The legacy client passes the ids as object keys, i.e. as strings.
            if let Some(Note { args, .. }) = self.notes.last_mut() {
                args[0] = Value::Str(id.to_string());
            }
        }
        self.notes.push(note("doc.disconnected", vec![]));
    }

    fn join(
        &mut self,
        id: i64,
        nick: Option<String>,
        group: Option<String>,
        status: i64,
        show: bool,
    ) {
        let cursor = if id == self.id || nick.is_none() {
            None
        } else {
            Some(RemoteCursor::new())
        };
        self.notes.push(note(
            "chat.join",
            vec![
                int(id),
                text_or_null(&nick),
                text_or_null(&group),
                int(status),
                Value::Bool(show),
            ],
        ));
        self.users.insert(
            id,
            User {
                nick,
                group,
                status,
                cursor,
                last_row: None,
            },
        );
    }

    fn leave(&mut self, id: i64, show: bool) {
        if let Some(mut user) = self.users.remove(&id) {
            if let Some(c) = user.cursor.as_mut() {
                c.hidden = true;
            }
            self.notes
                .push(note("chat.leave", vec![int(id), Value::Bool(show)]));
        }
    }

    // ---- sending ----

    pub fn cursor(&mut self, x: i64, y: i64) {
        self.send(action::CURSOR, vec![("x", int(x)), ("y", int(y))]);
    }

    pub fn selection(&mut self, x: i64, y: i64) {
        self.send(action::SELECTION, vec![("x", int(x)), ("y", int(y))]);
    }

    pub fn operation(&mut self, x: i64, y: i64) {
        self.send(action::OPERATION, vec![("x", int(x)), ("y", int(y))]);
    }

    pub fn hide_cursor(&mut self) {
        self.send(action::HIDE_CURSOR, vec![]);
    }

    pub fn draw(&mut self, x: usize, y: usize, block: &Block, frame_idx: usize) {
        let mut f = vec![
            ("x", int(x as i64)),
            ("y", int(y as i64)),
            ("block", block_to_value(block)),
        ];
        if self.animation_server {
            f.push(("frame_idx", int(frame_idx as i64)));
            self.send(action::FRAME_DRAW, f);
        } else {
            self.send(action::DRAW, f);
        }
    }

    pub fn frame_add(&mut self, after_idx: i64, scene_break: bool) {
        self.send(
            action::FRAME_ADD,
            vec![
                ("after_idx", int(after_idx)),
                ("scene_break", Value::Bool(scene_break)),
            ],
        );
    }

    pub fn frame_delete(&mut self, frame_idx: i64) {
        self.send(action::FRAME_DELETE, vec![("frame_idx", int(frame_idx))]);
    }

    pub fn frame_move(&mut self, from: i64, drop_before: i64) {
        self.send(
            action::FRAME_MOVE,
            vec![("from", int(from)), ("drop_before", int(drop_before))],
        );
    }

    /// `meta` holds just the fields that changed (`delay_ms`, `reveal` or `scene_break`).
    pub fn frame_meta(&mut self, frame_idx: i64, mut meta: Vec<(&str, Value)>) {
        meta.push(("frame_idx", int(frame_idx)));
        self.send(action::FRAME_META, meta);
    }

    pub fn frame_clone(&mut self, after_idx: i64, delay_ms: f64, frame_doc: Value) {
        self.send(
            action::FRAME_CLONE,
            vec![
                ("after_idx", int(after_idx)),
                ("delay_ms", num(delay_ms)),
                ("frame_doc", frame_doc),
            ],
        );
    }

    pub fn sauce(&mut self, title: &str, author: &str, group: &str, comments: &str) {
        self.send(
            action::SAUCE,
            vec![
                ("title", Value::Str(title.into())),
                ("author", Value::Str(author.into())),
                ("group", Value::Str(group.into())),
                ("comments", Value::Str(comments.into())),
            ],
        );
    }

    pub fn ice_colors(&mut self, value: bool) {
        self.send(action::ICE_COLORS, vec![("value", Value::Bool(value))]);
    }

    pub fn use_9px_font(&mut self, value: bool) {
        self.send(action::USE_9PX_FONT, vec![("value", Value::Bool(value))]);
    }

    pub fn change_font(&mut self, font_name: &str) {
        self.send(
            action::CHANGE_FONT,
            vec![("font_name", Value::Str(font_name.into()))],
        );
    }

    pub fn set_canvas_size(&mut self, columns: usize, rows: usize) {
        self.send(
            action::SET_CANVAS_SIZE,
            vec![("columns", int(columns as i64)), ("rows", int(rows as i64))],
        );
    }

    pub fn paste_as_selection(&mut self, clip: &Clip) {
        self.send(
            action::PASTE_AS_SELECTION,
            vec![("blocks", clip_to_value(clip))],
        );
    }

    pub fn rotate(&mut self) {
        self.send(action::ROTATE, vec![]);
    }

    pub fn flip_x(&mut self) {
        self.send(action::FLIP_X, vec![]);
    }

    pub fn flip_y(&mut self) {
        self.send(action::FLIP_Y, vec![]);
    }

    pub fn set_bg(&mut self, value: u8) {
        self.send(action::SET_BG, vec![("value", int(value.into()))]);
    }

    /// Send a chat line and record it in the chat panel.
    pub fn chat(&mut self, text: &str) {
        let (nick, group) = (self.nick.clone(), self.group.clone());
        self.send(
            action::CHAT,
            vec![
                ("nick", Value::Str(nick.clone())),
                ("group", Value::Str(group.clone())),
                ("text", Value::Str(text.into())),
            ],
        );
        self.notes.push(note(
            "chat.chat",
            vec![
                int(self.id),
                Value::Str(nick),
                Value::Str(group),
                Value::Str(text.into()),
                num(self.now_ms as f64),
            ],
        ));
    }
}

fn frame(ty: i64, data: &Value) -> String {
    json::write(&obj(vec![("type", int(ty)), ("data", data.clone())]))
}

impl Editor {
    /// Start a collaboration session for this editor (call [`Collab::open`] once the socket is
    /// open, then feed server frames to [`Editor::collab_receive`]).
    pub fn collab_connect(&mut self, nick: &str, group: &str) {
        self.collab = Some(Collab::new(nick, group));
        self.collaborating = true;
        self.collab_note("doc.connecting", vec![]);
    }

    /// Record something the interface should react to (a `doc.*` or `chat.*` notification).
    pub(crate) fn collab_note(&mut self, name: &str, args: Vec<Value>) {
        match self.collab.as_mut() {
            Some(c) => c.notes.push(note(name, args)),
            None => self.local_notes.push(note(name, args)),
        }
    }

    /// Take the notifications recorded so far, oldest first.
    pub fn take_notes(&mut self) -> Vec<Note> {
        match self.collab.as_mut() {
            Some(c) => std::mem::take(&mut c.notes),
            None => std::mem::take(&mut self.local_notes),
        }
    }

    pub fn collab_set_time(&mut self, now_ms: u64) {
        if let Some(c) = self.collab.as_mut() {
            c.now_ms = now_ms;
        }
    }

    /// Let the idle and away timers run up to `now_ms`.
    pub fn collab_tick(&mut self, now_ms: u64) {
        if let Some(c) = self.collab.as_mut() {
            c.tick(now_ms);
        }
    }

    /// The server closed the connection.
    pub fn collab_closed(&mut self) {
        if let Some(c) = self.collab.as_mut() {
            c.disconnected();
        }
    }

    /// Handle one text frame from the server.
    pub fn collab_receive(&mut self, text: &str) {
        let Ok(msg) = json::parse(text) else { return };
        self.collab_message(&msg);
    }

    /// Run what the legacy editor does a moment after an event (once rendering has finished):
    /// the text cursor is refreshed after every redraw, and "font changed"-style notifications
    /// go out. Call once per turn of the event loop, after handling events.
    pub fn flush_deferred(&mut self) {
        let renders = std::mem::take(&mut self.pending_renders);
        for _ in 0..renders {
            self.new_render();
        }
        if let Some(c) = self.collab.as_mut() {
            let deferred = std::mem::take(&mut c.deferred);
            c.notes.extend(deferred);
        }
    }

    fn collab_message(&mut self, msg: &Value) {
        let Some(c) = self.collab.as_ref() else {
            return;
        };
        let ty = int_of(msg.get("type"));
        let Some(data) = msg.get("data") else { return };
        if !c.ready {
            match ty {
                action::CONNECTED => self.collab_connected(data),
                action::REFUSED => self.collab_note("doc.refused", vec![]),
                _ => {
                    if let Some(c) = self.collab.as_mut() {
                        c.queued.push(msg.clone());
                    }
                }
            }
            return;
        }
        self.collab_ready_message(ty, data);
    }

    fn collab_connected(&mut self, data: &Value) {
        let id = int_of(data.get("id"));
        let status = int_of(data.get("status"));
        let Some(wire) = data.get("doc") else { return };
        let c = self.collab.as_mut().unwrap();
        c.connected = true;
        c.id = id;
        c.status = status;
        c.users.clear();
        c.notes.push(note(
            "chat.welcome",
            vec![
                Value::Str(str_of(wire.get("comments"))),
                data.get("chat_history").cloned().unwrap_or(Value::Null),
            ],
        ));
        let (nick, group) = (c.nick.clone(), c.group.clone());
        for u in data.get("users").and_then(Value::as_array).unwrap_or(&[]) {
            let opt = |k: &str| u.get(k).and_then(Value::as_str).map(str::to_string);
            c.join(
                int_of(u.get("id")),
                opt("nick"),
                opt("group"),
                int_of(u.get("status")),
                false,
            );
        }
        c.join(id, Some(nick), Some(group), status, true);
        c.ready = true;
        let Some(mut doc) = doc_from_wire(wire) else {
            return;
        };
        let mut animation_server = false;
        if let Some(anim) = data.get("animation").filter(|a| matches!(a, Value::Obj(_))) {
            animation_server = true;
            let frames: Option<Vec<Frame>> =
                anim.get("frames").and_then(Value::as_array).map(|fs| {
                    fs.iter()
                        .map(|f| {
                            let cells = f
                                .get("doc")
                                .and_then(|d| d.get("compressed_data"))
                                .and_then(uncompress_cells)
                                .unwrap_or_default();
                            let reveal = str_of(f.get("reveal"));
                            Frame {
                                delay_ms: f.get("delay_ms").and_then(Value::as_f64).unwrap_or(0.0),
                                reveal: if reveal.is_empty() {
                                    "inchworm".into()
                                } else {
                                    reveal
                                },
                                scene_break: f.get("scene_break").cloned(),
                                layers: vec![background_layer(cells)],
                            }
                        })
                        .collect()
                });
            match frames.filter(|f| !f.is_empty()) {
                Some(frames) => {
                    doc.layers = frames[0].layers.clone();
                    doc.animation = Some(Animation {
                        fps: anim.get("fps").and_then(Value::as_f64).unwrap_or(8.0),
                        frames,
                    });
                }
                None => animation_server = false,
            }
        } else {
            let mut bg = make_layer("Background", doc.columns, doc.rows);
            bg.data = doc.data.iter().map(|b| Some(*b)).collect();
            doc.layers = vec![bg];
        }
        let c = self.collab.as_mut().unwrap();
        c.animation_server = animation_server;
        c.notes.push(note("doc.connected", vec![]));
        c.deferred.push(note("doc.new_document", vec![]));
        self.pending_renders += 1;
        self.doc = doc;
        self.current_frame = 0;
        self.active_layer = 0;
        self.reset_undos();
        let c = self.collab.as_mut().unwrap();
        let queued = std::mem::take(&mut c.queued);
        for m in queued {
            let ty = int_of(m.get("type"));
            if let Some(d) = m.get("data") {
                self.collab_ready_message(ty, d);
            }
        }
        self.collab_note("chat.show", vec![]);
    }

    fn collab_ready_message(&mut self, ty: i64, data: &Value) {
        let uid = int_of(data.get("id"));
        let has_user = self
            .collab
            .as_ref()
            .is_some_and(|c| c.users.contains_key(&uid));
        let has_cursor = self
            .collab
            .as_ref()
            .and_then(|c| c.users.get(&uid))
            .is_some_and(|u| u.cursor.is_some());
        let opt = |k: &str| data.get(k).and_then(Value::as_str).map(str::to_string);
        let (x, y) = (int_of(data.get("x")), int_of(data.get("y")));
        match ty {
            action::JOIN => {
                let c = self.collab.as_mut().unwrap();
                c.join(
                    uid,
                    opt("nick"),
                    opt("group"),
                    int_of(data.get("status")),
                    true,
                );
            }
            action::LEAVE => self.collab.as_mut().unwrap().leave(uid, true),
            action::CURSOR | action::SELECTION | action::OPERATION if has_cursor => {
                let (want, set) = match ty {
                    action::CURSOR => (CursorMode::Editing, 0),
                    action::SELECTION => (CursorMode::Selection, 1),
                    _ => (CursorMode::Operation, 2),
                };
                let mut cur = self.remote_cursor(uid);
                if cur.mode != want {
                    match set {
                        0 => cur.mode = CursorMode::Editing,
                        1 => {
                            cur.selection = Selection {
                                sx: cur.x,
                                sy: cur.y,
                                dx: 0,
                                dy: 0,
                            };
                            cur.mode = CursorMode::Selection;
                        }
                        _ => {
                            let s = cur.selection;
                            let (sx, dx) = (s.sx.min(s.dx), s.sx.max(s.dx));
                            let (sy, dy) = (s.sy.min(s.dy), s.sy.max(s.dy));
                            cur.operation = Some(self.get_clip(sx, sy, dx, dy));
                            cur.mode = CursorMode::Operation;
                        }
                    }
                }
                cur.move_to(x, y);
                self.put_remote_cursor(uid, cur);
            }
            action::HIDE_CURSOR if has_cursor => {
                let mut cur = self.remote_cursor(uid);
                cur.hidden = true;
                self.put_remote_cursor(uid, cur);
            }
            action::DRAW => {
                if let Some(b) = data.get("block").and_then(block_from_value) {
                    self.remote_draw(x, y, b, None);
                    if has_user {
                        self.collab
                            .as_mut()
                            .unwrap()
                            .users
                            .get_mut(&uid)
                            .unwrap()
                            .last_row = Some(y);
                    }
                }
            }
            action::FRAME_DRAW => {
                let frame_idx = int_of(data.get("frame_idx"));
                let has_idx = data.get("frame_idx").and_then(Value::as_f64).is_some();
                if has_idx && self.doc.animation.is_some() && self.frame_has_layer(frame_idx) {
                    if let Some(b) = data.get("block").and_then(block_from_value) {
                        self.remote_draw(x, y, b, Some(frame_idx));
                        if has_user {
                            self.collab
                                .as_mut()
                                .unwrap()
                                .users
                                .get_mut(&uid)
                                .unwrap()
                                .last_row = Some(y);
                        }
                    }
                }
            }
            action::FRAME_ADD => self.remote_frame_added(
                int_of(data.get("after_idx")),
                bool_of(data.get("scene_break")),
            ),
            action::FRAME_DELETE => self.remote_frame_deleted(int_of(data.get("frame_idx"))),
            action::FRAME_MOVE => {
                self.remote_frame_moved(int_of(data.get("from")), int_of(data.get("drop_before")))
            }
            action::FRAME_META => self.remote_frame_meta(int_of(data.get("frame_idx")), data),
            action::FRAME_CLONE => self.remote_frame_cloned(
                int_of(data.get("after_idx")),
                data.get("delay_ms").and_then(Value::as_f64).unwrap_or(0.0),
                data.get("frame_doc"),
            ),
            action::CHAT if has_user => {
                let args = vec![
                    int(uid),
                    data.get("nick").cloned().unwrap_or(Value::Null),
                    data.get("group").cloned().unwrap_or(Value::Null),
                    data.get("text").cloned().unwrap_or(Value::Null),
                    data.get("time").cloned().unwrap_or(Value::Null),
                ];
                self.collab_note("chat.chat", args);
            }
            action::STATUS if has_user => {
                let s = data.get("status").cloned().unwrap_or(Value::Null);
                self.collab_note("chat.status", vec![int(uid), s]);
            }
            action::SAUCE => {
                self.doc.title = str_of(data.get("title"));
                self.doc.author = str_of(data.get("author"));
                self.doc.group = str_of(data.get("group"));
                self.doc.comments = str_of(data.get("comments"));
                self.collab_note("chat.sauce", vec![int(uid)]);
            }
            action::ICE_COLORS => {
                let v = bool_of(data.get("value"));
                self.doc.ice_colors = v;
                self.collab_note("doc.ice_colors", vec![Value::Bool(v)]);
                self.collab_note(
                    "chat.ice_colors",
                    vec![int(uid), data.get("value").cloned().unwrap_or(Value::Null)],
                );
            }
            action::USE_9PX_FONT => {
                let v = bool_of(data.get("value"));
                self.doc.use_9px_font = v;
                self.pending_renders += 1;
                self.collab
                    .as_mut()
                    .unwrap()
                    .deferred
                    .push(note("doc.use_9px_font", vec![Value::Bool(v)]));
                self.collab_note(
                    "chat.use_9px_font",
                    vec![int(uid), data.get("value").cloned().unwrap_or(Value::Null)],
                );
            }
            action::CHANGE_FONT => self.remote_change_font(uid, data),
            action::SET_CANVAS_SIZE => {
                let (columns, rows) = (int_of(data.get("columns")), int_of(data.get("rows")));
                // same bounds the server enforces; a hostile server must not crash the editor
                if !(1..=65535).contains(&columns)
                    || !(1..=65535).contains(&rows)
                    || columns * rows > MAX_WIRE_CELLS as i64
                {
                    return;
                }
                self.reset_undos();
                self.pending_renders += 1;
                libtextmode::edit::resize_canvas(
                    &mut self.doc,
                    columns.max(0) as usize,
                    rows.max(0) as usize,
                );
                self.collab_note(
                    "chat.set_canvas_size",
                    vec![int(uid), int(columns), int(rows)],
                );
            }
            action::PASTE_AS_SELECTION if has_cursor => {
                if let Some(clip) = data.get("blocks").and_then(clip_from_value) {
                    let mut cur = self.remote_cursor(uid);
                    cur.operation = Some(clip);
                    cur.mode = CursorMode::Operation;
                    self.put_remote_cursor(uid, cur);
                }
            }
            action::ROTATE | action::FLIP_X | action::FLIP_Y if has_cursor => {
                let mut cur = self.remote_cursor(uid);
                if let Some(op) = cur.operation.as_mut() {
                    match ty {
                        action::ROTATE => crate::cursor::rotate_clip(op),
                        action::FLIP_X => crate::cursor::flip_clip_x(op),
                        _ => crate::cursor::flip_clip_y(op),
                    }
                    cur.mode = CursorMode::Operation;
                }
                self.put_remote_cursor(uid, cur);
            }
            action::SET_BG => {
                let v = data.get("value").cloned().unwrap_or(Value::Null);
                self.collab_note("doc.set_bg", vec![v]);
            }
            _ => {}
        }
    }

    fn remote_change_font(&mut self, uid: i64, data: &Value) {
        let name = str_of(data.get("font_name"));
        self.doc.font_name = name.clone();
        self.swap_palette_for_font(&name);
        self.pending_renders += 1;
        self.collab
            .as_mut()
            .unwrap()
            .deferred
            .push(note("doc.change_font", vec![Value::Str(name.clone())]));
        self.collab_note("chat.change_font", vec![int(uid), Value::Str(name)]);
    }

    fn remote_cursor(&mut self, uid: i64) -> RemoteCursor {
        self.collab
            .as_mut()
            .and_then(|c| c.users.get_mut(&uid))
            .and_then(|u| u.cursor.take())
            .unwrap_or_else(RemoteCursor::new)
    }

    fn put_remote_cursor(&mut self, uid: i64, cur: RemoteCursor) {
        if let Some(u) = self.collab.as_mut().and_then(|c| c.users.get_mut(&uid)) {
            u.cursor = Some(cur);
        }
    }

    fn frame_has_layer(&self, idx: i64) -> bool {
        idx >= 0
            && self
                .frame_layers(idx as usize)
                .is_some_and(|l| !l.is_empty())
    }

    /// Another user drew a cell. Remote edits bypass undo.
    fn remote_draw(&mut self, x: i64, y: i64, block: Block, frame: Option<i64>) {
        if x < 0 || y < 0 || x as usize >= self.doc.columns || y as usize >= self.doc.rows {
            return;
        }
        let i = y as usize * self.doc.columns + x as usize;
        match frame {
            None => {
                self.doc.data[i] = block;
                // In a plain document the layer shares its cells with `doc.data`; animation
                // frames keep their own copy.
                if self.doc.animation.is_none() && self.doc.layers.len() == 1 {
                    self.doc.layers[0].data[i] = Some(block);
                }
            }
            Some(f) => {
                let f = f as usize;
                if f == self.current_frame {
                    if let Some(l) = self.doc.layers.first_mut() {
                        l.data[i] = Some(block);
                    }
                    self.doc.data[i] = block;
                } else if let Some(l) = self
                    .doc
                    .animation
                    .as_mut()
                    .and_then(|a| a.frames.get_mut(f))
                    .and_then(|fr| fr.layers.first_mut())
                {
                    l.data[i] = Some(block);
                }
            }
        }
    }

    fn remote_frame_added(&mut self, after_idx: i64, scene_break: bool) {
        if self.doc.animation.is_none() {
            return;
        }
        self.sync_frame();
        let mut bg = make_layer("Background", self.doc.columns, self.doc.rows);
        bg.data = vec![Some(BLANK); bg.data.len()];
        let anim = self.doc.animation.as_mut().unwrap();
        let at = (after_idx + 1).clamp(0, anim.frames.len() as i64) as usize;
        anim.frames.insert(
            at,
            Frame {
                delay_ms: 0.0,
                reveal: String::new(),
                scene_break: Some(Value::Bool(scene_break)),
                layers: vec![bg],
            },
        );
        if self.current_frame as i64 > after_idx {
            self.current_frame += 1;
        }
        self.collab_note("doc.animation_changed", vec![]);
    }

    fn remote_frame_deleted(&mut self, idx: i64) {
        let Some(anim) = self.doc.animation.as_ref() else {
            return;
        };
        if anim.frames.len() <= 1 {
            return;
        }
        self.sync_frame();
        let anim = self.doc.animation.as_mut().unwrap();
        if idx >= 0 && (idx as usize) < anim.frames.len() {
            anim.frames.remove(idx as usize);
        }
        if self.current_frame as i64 >= idx {
            let n = anim.frames.len();
            let new_idx = self.current_frame.min(n - 1);
            self.load_frame(new_idx);
            self.pending_renders += 1;
        }
        self.collab_note("doc.animation_changed", vec![]);
    }

    fn remote_frame_moved(&mut self, from: i64, drop_before: i64) {
        let Some(anim) = self.doc.animation.as_ref() else {
            return;
        };
        if from < 0 || from as usize >= anim.frames.len() {
            return;
        }
        self.sync_frame();
        let anim = self.doc.animation.as_mut().unwrap();
        let was = self.current_frame as i64;
        let frame = anim.frames.remove(from as usize);
        let insert_at = if drop_before > from {
            drop_before - 1
        } else {
            drop_before
        };
        let at = insert_at.clamp(0, anim.frames.len() as i64);
        anim.frames.insert(at as usize, frame);
        if was == from {
            self.current_frame = insert_at.max(0) as usize;
        } else if from < was && insert_at >= was {
            self.current_frame -= 1;
        } else if from > was && insert_at <= was {
            self.current_frame += 1;
        }
        self.collab_note("doc.animation_changed", vec![]);
    }

    fn remote_frame_meta(&mut self, idx: i64, data: &Value) {
        let Some(anim) = self.doc.animation.as_mut() else {
            return;
        };
        if idx < 0 || idx as usize >= anim.frames.len() {
            return;
        }
        let f = &mut anim.frames[idx as usize];
        if let Some(d) = data.get("delay_ms").and_then(Value::as_f64) {
            f.delay_ms = d.max(0.0);
        }
        if let Some(r) = data.get("reveal").and_then(Value::as_str) {
            f.reveal = r.to_string();
        }
        if let Some(s) = data.get("scene_break") {
            if idx > 0 {
                f.scene_break = Some(Value::Bool(s.truthy()));
            }
        }
        self.collab_note("doc.animation_changed", vec![]);
    }

    fn remote_frame_cloned(&mut self, after_idx: i64, delay_ms: f64, frame_doc: Option<&Value>) {
        if self.doc.animation.is_none() {
            return;
        }
        let cells = frame_doc
            .and_then(|d| d.get("compressed_data"))
            .and_then(uncompress_cells)
            .unwrap_or_default();
        self.sync_frame();
        let mut bg = make_layer("Background", self.doc.columns, self.doc.rows);
        bg.data = cells.into_iter().map(Some).collect();
        let anim = self.doc.animation.as_mut().unwrap();
        let at = (after_idx + 1).clamp(0, anim.frames.len() as i64) as usize;
        anim.frames.insert(
            at,
            Frame {
                delay_ms,
                reveal: String::new(),
                scene_break: Some(Value::Bool(false)),
                layers: vec![bg],
            },
        );
        if self.current_frame as i64 > after_idx {
            self.current_frame += 1;
        }
        self.collab_note("doc.animation_changed", vec![]);
    }
}

impl Editor {
    /// Change the title, author, group and comments (shared with other users).
    pub fn set_sauce(&mut self, title: &str, author: &str, group: &str, comments: &str) {
        self.doc.title = title.to_string();
        self.doc.author = author.to_string();
        self.doc.group = group.to_string();
        self.doc.comments = comments.to_string();
        if let Some(c) = self.collab.as_mut() {
            c.sauce(title, author, group, comments);
        }
    }

    pub fn set_ice_colors(&mut self, value: bool) {
        self.doc.ice_colors = value;
        self.collab_note("doc.ice_colors", vec![Value::Bool(value)]);
        if let Some(c) = self.collab.as_mut() {
            c.ice_colors(value);
        }
    }

    pub fn set_use_9px_font(&mut self, value: bool) {
        self.doc.use_9px_font = value;
        self.pending_renders += 1;
        if let Some(c) = self.collab.as_mut() {
            c.deferred
                .push(note("doc.use_9px_font", vec![Value::Bool(value)]));
            c.use_9px_font(value);
        }
    }

    /// Choose the font. The C64 fonts switch to the C64 palette and the others back to EGA.
    pub fn set_font_name(&mut self, name: &str) {
        self.doc.font_name = name.to_string();
        self.swap_palette_for_font(name);
        self.pending_renders += 1;
        if let Some(c) = self.collab.as_mut() {
            c.deferred
                .push(note("doc.change_font", vec![Value::Str(name.to_string())]));
            c.change_font(name);
        }
    }

    /// Send a chat line (does nothing when not connected).
    pub fn collab_chat(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(c) = self.collab.as_mut() {
            c.chat(text);
        }
    }

    /// Tell other users the background colour changed.
    pub fn collab_set_bg(&mut self, value: u8) {
        if let Some(c) = self.collab.as_mut() {
            c.set_bg(value);
        }
    }
}

impl Editor {
    fn swap_palette_for_font(&mut self, name: &str) {
        let c64 = name == "C64 PETSCII unshifted" || name == "C64 PETSCII shifted";
        use libtextmode::document::PaletteKind;
        let standard = self.doc.custom_palette.is_none();
        if c64 {
            if standard && self.doc.palette == PaletteKind::Ega {
                self.doc.palette = PaletteKind::C64;
                self.collab_note("doc.update_swatches", vec![]);
            }
        } else if standard && self.doc.palette == PaletteKind::C64 {
            self.doc.palette = PaletteKind::Ega;
            self.collab_note("doc.update_swatches", vec![]);
        }
    }
}
