//! One collaborative document ("joint") and the message handling around it.
//!
//! This is pure logic: `handle` takes a message from a connection and returns who should get what,
//! so it can be tested without sockets and replayed against transcripts of the legacy server.

use libtextmode::document::{Block, Document, BLANK};
use libtextmode::edit::{compress_cells, resize_canvas, uncompress_cells};
use libtextmode::json::{self, Value};
use libtextmode::layers::{make_layer, Frame, Layer};
use libtextmode::mob::palette_value;
use libtextmode::palette::Rgb;
use std::time::{SystemTime, UNIX_EPOCH};

pub mod action {
    pub const CONNECTED: i64 = 0;
    pub const REFUSED: i64 = 1;
    pub const JOIN: i64 = 2;
    pub const LEAVE: i64 = 3;
    pub const DRAW: i64 = 9;
    pub const CHAT: i64 = 10;
    pub const STATUS: i64 = 11;
    pub const SAUCE: i64 = 12;
    pub const ICE_COLORS: i64 = 13;
    pub const USE_9PX_FONT: i64 = 14;
    pub const CHANGE_FONT: i64 = 15;
    pub const SET_CANVAS_SIZE: i64 = 16;
    pub const SET_BG: i64 = 21;
    pub const FRAME_DRAW: i64 = 22;
    pub const FRAME_ADD: i64 = 23;
    pub const FRAME_DELETE: i64 = 24;
    pub const FRAME_MOVE: i64 = 25;
    pub const FRAME_META: i64 = 26;
    pub const FRAME_CLONE: i64 = 27;
}

const STATUS_ACTIVE: i64 = 0;
const STATUS_WEB: i64 = 3;
const MAX_CELLS: usize = 1 << 24;
const MAX_CHAT_HISTORY: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The connection the message came from, joined or not.
    Sender,
    Conn(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Out {
    pub to: Target,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Reply {
    /// Set when this message completed a join: the connection's new id.
    pub joined: Option<usize>,
    pub out: Vec<Out>,
}

#[derive(Debug, Clone)]
struct User {
    nick: Option<String>,
    group: Option<String>,
    id: usize,
    status: i64,
}

#[derive(Debug)]
struct Conn {
    user: User,
    closed: bool,
}

#[derive(Debug, Clone)]
struct ChatLine {
    id: usize,
    nick: Option<String>,
    group: Option<String>,
    text: String,
    time: u64,
}

pub struct Joint {
    pub doc: Document,
    pass: String,
    conns: Vec<Conn>,
    chat: Vec<ChatLine>,
    animation_mode: bool,
    dirty: bool,
    logs: Vec<String>,
}

fn num(n: impl Into<f64>) -> Value {
    Value::Num(n.into())
}

fn obj(items: Vec<(&str, Value)>) -> Value {
    Value::Obj(items.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn opt_str(v: &Option<String>) -> Option<Value> {
    v.as_ref().map(|s| Value::Str(s.clone()))
}

fn frame_text(ty: i64, data: &Value) -> String {
    json::write(&obj(vec![("type", num(ty as f64)), ("data", data.clone())]))
}

/// A JSON number that is a whole number inside `0..=max`.
fn int(v: Option<&Value>, max: usize) -> Option<usize> {
    let n = v?.as_f64()?;
    (n.fract() == 0.0 && n >= 0.0 && n <= max as f64).then_some(n as usize)
}

fn rgb_from(v: Option<&Value>) -> Result<Option<Rgb>, ()> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(o @ Value::Obj(_)) => {
            let c = |k: &str| int(o.get(k), 255).map(|n| n as u8).ok_or(());
            Ok(Some(Rgb {
                r: c("r")?,
                g: c("g")?,
                b: c("b")?,
            }))
        }
        Some(_) => Err(()),
    }
}

fn block_from(v: &Value) -> Option<Block> {
    let byte = |k: &str| int(v.get(k), 255).map(|n| n as u8);
    let idx = |k: &str| match v.get(k) {
        None | Some(Value::Null) => Ok(None),
        other => int(other, 255).map(|n| Some(n as u32)).ok_or(()),
    };
    Some(Block {
        code: byte("code")?,
        fg: byte("fg")?,
        bg: byte("bg")?,
        fg_rgb: rgb_from(v.get("fg_rgb")).ok()?,
        bg_rgb: rgb_from(v.get("bg_rgb")).ok()?,
        fg_idx: idx("fg_idx").ok()?,
        bg_idx: idx("bg_idx").ok()?,
    })
}

fn has_ext(b: &Block) -> bool {
    b.fg_rgb.is_some() || b.bg_rgb.is_some() || b.fg_idx.is_some() || b.bg_idx.is_some()
}

fn blank_frame_layer(columns: usize, rows: usize) -> Layer {
    let mut l = make_layer("Background", columns, rows);
    l.data = vec![Some(BLANK); columns * rows];
    l
}

fn resize_cells(
    old: &[Option<Block>],
    oc: usize,
    or: usize,
    nc: usize,
    nr: usize,
    fill: Option<Block>,
) -> Vec<Option<Block>> {
    let mut data = vec![fill; nc * nr];
    for y in 0..or.min(nr) {
        for x in 0..oc.min(nc) {
            if let Some(c) = old.get(y * oc + x) {
                data[y * nc + x] = *c;
            }
        }
    }
    data
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl Joint {
    pub fn new(mut doc: Document, pass: &str) -> Joint {
        let animation_mode = doc.animation.is_some();
        if let Some(a) = doc.animation.as_mut() {
            let size = doc.columns * doc.rows;
            for f in &mut a.frames {
                if f.layers.is_empty() {
                    f.layers.push(blank_frame_layer(doc.columns, doc.rows));
                }
                f.layers[0].data.resize(size, Some(BLANK));
            }
        }
        Joint {
            doc,
            pass: pass.to_string(),
            conns: Vec::new(),
            chat: Vec::new(),
            animation_mode,
            dirty: false,
            logs: Vec::new(),
        }
    }

    /// True once if the document changed since the last call.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn take_logs(&mut self) -> Vec<String> {
        std::mem::take(&mut self.logs)
    }

    pub fn animation_mode(&self) -> bool {
        self.animation_mode
    }

    fn log(&mut self, s: impl Into<String>) {
        self.logs.push(s.into());
    }

    fn user_json(u: &User) -> Value {
        let mut o = Vec::new();
        if let Some(n) = opt_str(&u.nick) {
            o.push(("nick", n));
        }
        if let Some(g) = opt_str(&u.group) {
            o.push(("group", g));
        }
        o.push(("id", num(u.id as f64)));
        o.push(("status", num(u.status as f64)));
        obj(o)
    }

    fn connected_users(&self) -> Vec<Value> {
        self.conns
            .iter()
            .filter(|c| !c.closed)
            .map(|c| Self::user_json(&c.user))
            .collect()
    }

    fn live(&self) -> impl Iterator<Item = &Conn> {
        self.conns.iter().filter(|c| !c.closed)
    }

    /// `{columns, rows, ..., compressed_data}` for a flat view of the document.
    fn wire_doc(&self) -> Value {
        let cells: Vec<Block> = match (self.animation_mode, &self.doc.animation) {
            (true, Some(a)) => a.frames[0].layers[0]
                .data
                .iter()
                .map(|c| c.unwrap_or(BLANK))
                .collect(),
            _ => self.doc.data.clone(),
        };
        let d = &self.doc;
        let mut o = vec![
            ("columns", num(d.columns as f64)),
            ("rows", num(d.rows as f64)),
            ("title", Value::Str(d.title.clone())),
            ("author", Value::Str(d.author.clone())),
            ("group", Value::Str(d.group.clone())),
            ("date", Value::Str(d.date.clone())),
            ("palette", palette_value(d)),
            ("font_name", Value::Str(d.font_name.clone())),
            ("ice_colors", Value::Bool(d.ice_colors)),
            ("extended_colors", Value::Bool(d.has_extended_colors())),
            ("use_9px_font", Value::Bool(d.use_9px_font)),
            ("comments", Value::Str(d.comments.clone())),
            ("compressed_data", compress_cells(&cells)),
        ];
        if let Some(b) = d.c64_background {
            o.push(("c64_background", num(b)));
        }
        obj(o)
    }

    fn animation_json(&self) -> Option<Value> {
        let a = self
            .doc
            .animation
            .as_ref()
            .filter(|_| self.animation_mode)?;
        let frames = a
            .frames
            .iter()
            .map(|f| {
                let cells: Vec<Block> = f.layers[0]
                    .data
                    .iter()
                    .map(|c| c.unwrap_or(BLANK))
                    .collect();
                let mut o = vec![
                    ("delay_ms", num(f.delay_ms)),
                    (
                        "reveal",
                        Value::Str(if f.reveal.is_empty() {
                            "inchworm".into()
                        } else {
                            f.reveal.clone()
                        }),
                    ),
                ];
                if let Some(sb) = &f.scene_break {
                    o.push(("scene_break", sb.clone()));
                }
                o.push((
                    "doc",
                    obj(vec![
                        ("columns", num(self.doc.columns as f64)),
                        ("rows", num(self.doc.rows as f64)),
                        ("compressed_data", compress_cells(&cells)),
                    ]),
                ));
                obj(o)
            })
            .collect();
        Some(obj(vec![
            ("fps", num(a.fps)),
            ("frames", Value::Arr(frames)),
        ]))
    }

    fn to_all(&self, out: &mut Vec<Out>, pred: impl Fn(&Conn) -> bool, ty: i64, data: &Value) {
        let text = frame_text(ty, data);
        for c in self.live().filter(|c| pred(c)) {
            out.push(Out {
                to: Target::Conn(c.user.id),
                text: text.clone(),
            });
        }
    }

    /// Everyone but the sender, named users only.
    fn relay_named(&self, out: &mut Vec<Out>, from: usize, ty: i64, data: &Value) {
        self.to_all(
            out,
            |c| c.user.id != from && c.user.nick.is_some(),
            ty,
            data,
        );
    }

    /// Everyone but the sender, web guests included.
    fn relay_all(&self, out: &mut Vec<Out>, from: usize, ty: i64, data: &Value) {
        self.to_all(out, |c| c.user.id != from, ty, data);
    }

    fn join(&mut self, data: &Value, reply: &mut Reply) {
        let nick = data.get("nick").and_then(Value::as_str).map(str::to_string);
        let group = data
            .get("group")
            .and_then(Value::as_str)
            .map(str::to_string);
        let guest = nick.is_none();
        let supplied = data.get("pass").and_then(Value::as_str).unwrap_or("");
        if !(guest || self.pass.is_empty() || supplied == self.pass) {
            reply.out.push(Out {
                to: Target::Sender,
                text: frame_text(action::REFUSED, &obj(vec![])),
            });
            self.log(format!("{} was refused", nick.unwrap_or_default()));
            return;
        }
        let id = self.conns.len();
        let users = self.connected_users();
        let status = if guest { STATUS_WEB } else { STATUS_ACTIVE };
        self.conns.push(Conn {
            user: User {
                nick: nick.clone(),
                group: group.clone(),
                id,
                status,
            },
            closed: false,
        });
        reply.joined = Some(id);
        let mut resp = vec![("id", num(id as f64)), ("doc", self.wire_doc())];
        if guest {
            self.log("web joined");
        } else {
            resp.push(("users", Value::Arr(users)));
            let history = self
                .chat
                .iter()
                .map(|c| {
                    let mut o = vec![("id", num(c.id as f64))];
                    if let Some(n) = opt_str(&c.nick) {
                        o.push(("nick", n));
                    }
                    if let Some(g) = opt_str(&c.group) {
                        o.push(("group", g));
                    }
                    o.push(("text", Value::Str(c.text.clone())));
                    o.push(("time", num(c.time as f64)));
                    obj(o)
                })
                .collect();
            resp.push(("chat_history", Value::Arr(history)));
            resp.push(("status", num(STATUS_ACTIVE as f64)));
            if let Some(a) = self.animation_json() {
                resp.push(("animation", a));
            }
            self.log(format!("{} has joined", nick.clone().unwrap_or_default()));
        }
        reply.out.push(Out {
            to: Target::Sender,
            text: frame_text(action::CONNECTED, &obj(resp)),
        });
        let mut announce = vec![("id", num(id as f64))];
        if let Some(n) = opt_str(&nick) {
            announce.push(("nick", n));
        }
        if let Some(g) = opt_str(&group) {
            announce.push(("group", g));
        }
        announce.push(("status", num(status as f64)));
        self.relay_named(&mut reply.out, id, action::JOIN, &obj(announce));
    }

    pub fn handle(&mut self, from: Option<usize>, text: &str) -> Reply {
        let mut reply = Reply::default();
        let Ok(msg) = json::parse(text) else {
            return reply;
        };
        let Some(ty) = msg
            .get("type")
            .and_then(Value::as_f64)
            .filter(|t| t.fract() == 0.0)
            .map(|t| t as i64)
        else {
            return reply;
        };
        let data = msg.get("data").cloned().unwrap_or(Value::Null);
        if ty == action::CONNECTED {
            if from.is_none() {
                self.join(&data, &mut reply);
            }
            return reply;
        }
        // Anything else needs a completed join, and the server-only codes are never accepted.
        let Some(id) = from.filter(|&i| self.conns.get(i).is_some_and(|c| !c.closed)) else {
            return reply;
        };
        if matches!(ty, action::REFUSED | action::JOIN | action::LEAVE) {
            return reply;
        }
        // Guests (web viewers, no nick) join without the password, so they may only watch:
        // otherwise anyone could draw on a password-protected server by leaving out the nick.
        if self.conns[id].user.nick.is_none() {
            return reply;
        }
        self.apply(id, ty, &data, &mut reply.out);
        reply
    }

    fn apply(&mut self, id: usize, ty: i64, data: &Value, out: &mut Vec<Out>) {
        let (columns, rows) = (self.doc.columns, self.doc.rows);
        match ty {
            action::DRAW if !self.animation_mode => {
                let (Some(x), Some(y), Some(block)) = (
                    int(data.get("x"), columns.saturating_sub(1)),
                    int(data.get("y"), rows.saturating_sub(1)),
                    data.get("block").and_then(block_from),
                ) else {
                    return;
                };
                if x >= columns || y >= rows {
                    return;
                }
                let i = y * columns + x;
                self.doc.data[i] = block;
                if self.doc.layers.len() == 1 {
                    self.doc.layers[0].data[i] = Some(block);
                }
                if has_ext(&block) {
                    self.doc.extended_colors = Some(true);
                }
                self.dirty = true;
                self.relay_all(out, id, ty, data);
            }
            action::FRAME_DRAW if self.animation_mode => {
                let nframes = self.doc.animation.as_ref().map_or(0, |a| a.frames.len());
                let (Some(fi), Some(x), Some(y), Some(block)) = (
                    int(data.get("frame_idx"), nframes.saturating_sub(1)),
                    int(data.get("x"), columns.saturating_sub(1)),
                    int(data.get("y"), rows.saturating_sub(1)),
                    data.get("block").and_then(block_from),
                ) else {
                    return;
                };
                if fi >= nframes || x >= columns || y >= rows {
                    return;
                }
                if let Some(a) = self.doc.animation.as_mut() {
                    a.frames[fi].layers[0].data[y * columns + x] = Some(block);
                }
                if has_ext(&block) {
                    self.doc.extended_colors = Some(true);
                }
                self.dirty = true;
                self.relay_all(out, id, ty, data);
            }
            action::FRAME_ADD if self.animation_mode => {
                let Some(a) = self.doc.animation.as_mut() else {
                    return;
                };
                let Some(after) = int(data.get("after_idx"), a.frames.len()) else {
                    return;
                };
                if after >= a.frames.len() {
                    return;
                }
                let scene_break = data.get("scene_break").is_some_and(Value::truthy);
                a.frames.insert(
                    after + 1,
                    Frame {
                        delay_ms: 0.0,
                        reveal: "inchworm".into(),
                        scene_break: Some(Value::Bool(scene_break)),
                        layers: vec![blank_frame_layer(columns, rows)],
                    },
                );
                self.dirty = true;
                let echo = obj(vec![
                    ("after_idx", num(after as f64)),
                    ("scene_break", Value::Bool(scene_break)),
                ]);
                self.relay_all(out, id, ty, &echo);
            }
            action::FRAME_DELETE if self.animation_mode => {
                let Some(a) = self.doc.animation.as_mut() else {
                    return;
                };
                let Some(del) = int(data.get("frame_idx"), a.frames.len()) else {
                    return;
                };
                if del > 0 && del < a.frames.len() && a.frames.len() > 1 {
                    a.frames.remove(del);
                    self.dirty = true;
                    self.relay_all(out, id, ty, &obj(vec![("frame_idx", num(del as f64))]));
                }
            }
            action::FRAME_MOVE if self.animation_mode => {
                let Some(a) = self.doc.animation.as_mut() else {
                    return;
                };
                let n = a.frames.len();
                let (Some(from), Some(drop)) =
                    (int(data.get("from"), n), int(data.get("drop_before"), n))
                else {
                    return;
                };
                if from < n && drop != from && drop != from + 1 {
                    let moved = a.frames.remove(from);
                    a.frames
                        .insert(if drop > from { drop - 1 } else { drop }, moved);
                    self.dirty = true;
                    self.relay_all(
                        out,
                        id,
                        ty,
                        &obj(vec![
                            ("from", num(from as f64)),
                            ("drop_before", num(drop as f64)),
                        ]),
                    );
                }
            }
            action::FRAME_META if self.animation_mode => {
                let Some(a) = self.doc.animation.as_mut() else {
                    return;
                };
                let Some(fi) = int(data.get("frame_idx"), a.frames.len()) else {
                    return;
                };
                let Some(f) = a.frames.get_mut(fi) else {
                    return;
                };
                if let Some(d) = data.get("delay_ms").and_then(Value::as_f64) {
                    f.delay_ms = d.max(0.0);
                }
                if let Some(r) = data.get("reveal").and_then(Value::as_str) {
                    f.reveal = r.to_string();
                }
                if fi > 0 {
                    if let Some(sb) = data.get("scene_break") {
                        f.scene_break = Some(Value::Bool(sb.truthy()));
                    }
                }
                self.dirty = true;
                self.relay_all(out, id, ty, data);
            }
            action::FRAME_CLONE if self.animation_mode => {
                let Some(a) = self.doc.animation.as_mut() else {
                    return;
                };
                let Some(after) = int(data.get("after_idx"), a.frames.len()) else {
                    return;
                };
                let cells = data
                    .get("frame_doc")
                    .and_then(|d| d.get("compressed_data"))
                    .and_then(uncompress_cells);
                let Some(cells) =
                    cells.filter(|c| c.len() == columns * rows && after < a.frames.len())
                else {
                    return;
                };
                let mut layer = make_layer("Background", columns, rows);
                layer.data = cells.into_iter().map(Some).collect();
                let delay = data
                    .get("delay_ms")
                    .and_then(Value::as_f64)
                    .filter(|d| *d > 0.0)
                    .unwrap_or(0.0);
                a.frames.insert(
                    after + 1,
                    Frame {
                        delay_ms: delay,
                        reveal: "inchworm".into(),
                        scene_break: Some(Value::Bool(false)),
                        layers: vec![layer],
                    },
                );
                self.dirty = true;
                self.relay_all(out, id, ty, data);
            }
            action::CHAT => {
                let Some(text) = data.get("text").and_then(Value::as_str) else {
                    return;
                };
                let user = &mut self.conns[id].user;
                if let Some(n) = data.get("nick").and_then(Value::as_str) {
                    user.nick = Some(n.to_string());
                }
                if let Some(g) = data.get("group").and_then(Value::as_str) {
                    user.group = Some(g.to_string());
                }
                let line = ChatLine {
                    id,
                    nick: user.nick.clone(),
                    group: user.group.clone(),
                    text: text.to_string(),
                    time: now_ms(),
                };
                let log = format!("{}: {}", line.nick.clone().unwrap_or_default(), line.text);
                self.chat.push(line);
                if self.chat.len() > MAX_CHAT_HISTORY {
                    self.chat.remove(0);
                }
                self.relay_named(out, id, ty, data);
                self.log(log);
            }
            action::STATUS => {
                let Some(status) = int(data.get("status"), 3) else {
                    return;
                };
                self.conns[id].user.status = status as i64;
                self.to_all(out, |c| c.user.nick.is_some(), ty, data);
                let name = ["ACTIVE", "IDLE", "AWAY", "WEB"][status];
                self.log(format!("status: {name}"));
            }
            action::SAUCE => {
                let d = &mut self.doc;
                for (key, field) in [
                    ("title", &mut d.title),
                    ("author", &mut d.author),
                    ("group", &mut d.group),
                    ("comments", &mut d.comments),
                ] {
                    if let Some(s) = data.get(key).and_then(Value::as_str) {
                        *field = s.to_string();
                    }
                }
                self.dirty = true;
                self.relay_all(out, id, ty, data);
            }
            action::ICE_COLORS | action::USE_9PX_FONT => {
                let Some(Value::Bool(v)) = data.get("value") else {
                    return;
                };
                if ty == action::ICE_COLORS {
                    self.doc.ice_colors = *v;
                } else {
                    self.doc.use_9px_font = *v;
                }
                self.dirty = true;
                self.relay_all(out, id, ty, data);
            }
            action::CHANGE_FONT => {
                let Some(name) = data.get("font_name").and_then(Value::as_str) else {
                    return;
                };
                self.doc.font_name = name.to_string();
                self.dirty = true;
                self.relay_all(out, id, ty, data);
            }
            action::SET_CANVAS_SIZE => {
                let (Some(c), Some(r)) = (
                    int(data.get("columns"), 65535),
                    int(data.get("rows"), 65535),
                ) else {
                    return;
                };
                if c == 0 || r == 0 || c * r > MAX_CELLS {
                    return;
                }
                self.resize(c, r);
                self.dirty = true;
                self.relay_all(out, id, ty, data);
                self.log(format!("changed canvas: {c}/{r}"));
            }
            action::SET_BG => {}
            action::DRAW
            | action::FRAME_DRAW
            | action::FRAME_ADD
            | action::FRAME_DELETE
            | action::FRAME_MOVE
            | action::FRAME_META
            | action::FRAME_CLONE => {}
            _ => self.relay_named(out, id, ty, data),
        }
    }

    fn resize(&mut self, c: usize, r: usize) {
        let (oc, or) = (self.doc.columns, self.doc.rows);
        if let Some(a) = self.doc.animation.as_mut() {
            for f in &mut a.frames {
                for (i, l) in f.layers.iter_mut().enumerate() {
                    l.data = resize_cells(
                        &l.data,
                        oc,
                        or,
                        c,
                        r,
                        if i == 0 { Some(BLANK) } else { None },
                    );
                }
            }
        }
        if self.doc.layers.len() > 1 {
            for l in &mut self.doc.layers {
                l.data = resize_cells(&l.data, oc, or, c, r, None);
            }
        }
        resize_canvas(&mut self.doc, c, r);
    }

    /// A connection went away: mark it closed and tell the named users.
    pub fn leave(&mut self, id: usize) -> Vec<Out> {
        let mut out = Vec::new();
        let Some(conn) = self.conns.get_mut(id).filter(|c| !c.closed) else {
            return out;
        };
        conn.closed = true;
        let nick = conn.user.nick.clone();
        self.log(match &nick {
            Some(n) => format!("{n} has left"),
            None => "web left".to_string(),
        });
        self.relay_named(
            &mut out,
            id,
            action::LEAVE,
            &obj(vec![("id", num(id as f64))]),
        );
        out
    }
}
