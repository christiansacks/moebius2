//! Moebius native `.mob` files: a small header plus zlib-compressed JSON with layers and animation.

use crate::document::{base_document, Block, Document, FormatError, PaletteKind};
use crate::json::{self, Value};
use crate::layers::{composite_layers, Animation, Frame, Layer};
use crate::palette::{has_ansi_palette, has_c64_palette, Rgb};
use crate::palette_tables::{C64, EGA};
use crate::zlib;

const MAGIC: [u8; 4] = [0x4D, 0x4F, 0x42, 0x01];
const VERSION: u16 = 1;
/// Upper bound on the decompressed JSON (guards against decompression bombs).
const MAX_PAYLOAD: usize = 512 * 1024 * 1024;

fn err(msg: impl Into<String>) -> FormatError {
    FormatError(msg.into())
}

fn num(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64)
}

fn str_or(v: Option<&Value>, default: &str) -> String {
    match v {
        Some(Value::Str(s)) if !s.is_empty() => s.clone(),
        _ => default.to_string(),
    }
}

fn truthy(v: Option<&Value>) -> bool {
    v.is_some_and(Value::truthy)
}

fn rgb_from(v: Option<&Value>) -> Option<Rgb> {
    let v = v?;
    let c = |k: &str| num(v.get(k)).unwrap_or(0.0).clamp(0.0, 255.0) as u8;
    matches!(v, Value::Obj(_)).then(|| Rgb {
        r: c("r"),
        g: c("g"),
        b: c("b"),
    })
}

fn cell_from(v: &Value) -> Option<Block> {
    if !matches!(v, Value::Obj(_)) {
        return None;
    }
    let byte = |k: &str, d: f64| num(v.get(k)).unwrap_or(d).clamp(0.0, 255.0) as u8;
    Some(Block {
        code: byte("code", 32.0),
        fg: byte("fg", 7.0),
        bg: byte("bg", 0.0),
        fg_rgb: rgb_from(v.get("fg_rgb")),
        bg_rgb: rgb_from(v.get("bg_rgb")),
        fg_idx: num(v.get("fg_idx")).map(|n| n as u32),
        bg_idx: num(v.get("bg_idx")).map(|n| n as u32),
    })
}

fn layer_from(lj: &Value) -> Layer {
    Layer {
        name: str_or(lj.get("name"), "Layer"),
        visible: lj.get("visible").and_then(Value::as_bool) != Some(false),
        locked: lj.get("locked").and_then(Value::as_bool) == Some(true),
        opacity: num(lj.get("opacity")).unwrap_or(1.0),
        blend_mode: str_or(lj.get("blend_mode"), "normal"),
        offset_x: num(lj.get("offset_x")).unwrap_or(0.0) as i64,
        offset_y: num(lj.get("offset_y")).unwrap_or(0.0) as i64,
        data: lj
            .get("data")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(cell_from).collect())
            .unwrap_or_default(),
    }
}

pub fn parse(bytes: &[u8]) -> Result<Document, FormatError> {
    if bytes.len() < 10 || bytes[..4] != MAGIC {
        return Err(err("Not a .mob file (invalid magic)"));
    }
    let len = u32::from_le_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]) as usize;
    let compressed = &bytes[10..(10 + len).min(bytes.len())];
    let text = zlib::decompress(compressed, MAX_PAYLOAD)
        .map_err(|e| err(format!("Invalid .mob data: {e}")))?;
    let text = String::from_utf8(text).map_err(|_| err("Invalid .mob data: not UTF-8"))?;
    let payload = json::parse(&text).map_err(|e| err(format!("Invalid .mob data: {e}")))?;

    let mut animation = None;
    if let Some(anim) = payload.get("animation") {
        if let Some(frames) = anim
            .get("frames")
            .and_then(Value::as_array)
            .filter(|f| !f.is_empty())
        {
            let fps = num(anim.get("fps")).filter(|n| *n != 0.0).unwrap_or(8.0);
            animation = Some(Animation {
                fps,
                frames: frames
                    .iter()
                    .map(|f| Frame {
                        delay_ms: num(f.get("delay_ms")).unwrap_or(0.0),
                        reveal: str_or(f.get("reveal"), "inchworm"),
                        scene_break: f.get("scene_break").cloned(),
                        layers: f
                            .get("layers")
                            .and_then(Value::as_array)
                            .map(|l| l.iter().map(layer_from).collect())
                            .unwrap_or_default(),
                    })
                    .collect(),
            });
        }
    }
    let layers: Vec<Layer> = match &animation {
        Some(a) => a.frames[0].layers.clone(),
        None => payload
            .get("layers")
            .and_then(Value::as_array)
            .ok_or_else(|| err("Invalid .mob data: no layers"))?
            .iter()
            .map(layer_from)
            .collect(),
    };

    let dim = |k: &str| {
        num(payload.get(k))
            .filter(|n| *n >= 0.0 && *n <= 65535.0)
            .map(|n| n as usize)
    };
    let (Some(columns), Some(rows)) = (dim("columns"), dim("rows")) else {
        return Err(err("Invalid .mob data: bad canvas size"));
    };
    let extended = truthy(payload.get("extended_colors"));
    let data = composite_layers(&layers, columns, rows, extended);
    let mut doc = base_document(None, columns, rows, data);
    doc.title = str_or(payload.get("title"), "");
    doc.author = str_or(payload.get("author"), "");
    doc.group = str_or(payload.get("group"), "");
    doc.date = str_or(payload.get("date"), "");
    doc.comments = str_or(payload.get("comments"), "");
    doc.font_name = str_or(payload.get("font_name"), "IBM VGA");
    doc.use_9px_font = truthy(payload.get("use_9px_font"));
    doc.ice_colors = truthy(payload.get("ice_colors"));
    doc.extended_colors = Some(extended);
    if let Some(Value::Arr(items)) = payload.get("palette") {
        let pal: Vec<Rgb> = items
            .iter()
            .map(|c| rgb_from(Some(c)).unwrap_or(Rgb { r: 0, g: 0, b: 0 }))
            .collect();
        if has_ansi_palette(&pal) {
            doc.palette = PaletteKind::Ega;
        } else if has_c64_palette(&pal) {
            doc.palette = PaletteKind::C64;
        } else {
            doc.palette = PaletteKind::Ega;
            doc.custom_palette = Some(pal);
        }
    }
    doc.layers = layers;
    doc.animation = animation;
    Ok(doc)
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

fn rgb_value(c: Rgb) -> Value {
    Value::Obj(vec![
        ("r".into(), n(c.r.into())),
        ("g".into(), n(c.g.into())),
        ("b".into(), n(c.b.into())),
    ])
}

fn cell_value(c: &Option<Block>) -> Value {
    let Some(b) = c else { return Value::Null };
    let mut o = vec![
        ("code".to_string(), n(b.code.into())),
        ("fg".into(), n(b.fg.into())),
        ("bg".into(), n(b.bg.into())),
    ];
    if let Some(c) = b.fg_rgb {
        o.push(("fg_rgb".into(), rgb_value(c)));
    }
    if let Some(c) = b.bg_rgb {
        o.push(("bg_rgb".into(), rgb_value(c)));
    }
    if let Some(i) = b.fg_idx {
        o.push(("fg_idx".into(), n(i.into())));
    }
    if let Some(i) = b.bg_idx {
        o.push(("bg_idx".into(), n(i.into())));
    }
    Value::Obj(o)
}

fn layer_value(l: &Layer) -> Value {
    Value::Obj(vec![
        ("name".into(), Value::Str(l.name.clone())),
        ("visible".into(), Value::Bool(l.visible)),
        ("locked".into(), Value::Bool(l.locked)),
        ("opacity".into(), n(l.opacity)),
        ("blend_mode".into(), Value::Str(l.blend_mode.clone())),
        ("offset_x".into(), n(l.offset_x as f64)),
        ("offset_y".into(), n(l.offset_y as f64)),
        (
            "data".into(),
            Value::Arr(l.data.iter().map(cell_value).collect()),
        ),
    ])
}

/// The layers to store: the document's own, or one background layer built from the flat cells.
fn effective_layers(doc: &Document) -> Vec<Layer> {
    if !doc.layers.is_empty() {
        return doc.layers.clone();
    }
    let mut bg = crate::layers::make_layer("Background", doc.columns, doc.rows);
    bg.data = doc.data.iter().map(|b| Some(*b)).collect();
    vec![bg]
}

/// The document palette as the 16-entry JSON array the legacy files and protocol use.
pub fn palette_value(doc: &Document) -> Value {
    let table: &[Rgb] = match (&doc.custom_palette, doc.palette) {
        (Some(p), _) => p,
        (None, PaletteKind::C64) => &C64,
        (None, PaletteKind::Ega) => &EGA,
    };
    Value::Arr(table.iter().map(|c| rgb_value(*c)).collect())
}

pub fn encode(doc: &Document) -> Vec<u8> {
    let mut payload = vec![
        ("columns".to_string(), n(doc.columns as f64)),
        ("rows".into(), n(doc.rows as f64)),
        ("title".into(), Value::Str(doc.title.clone())),
        ("author".into(), Value::Str(doc.author.clone())),
        ("group".into(), Value::Str(doc.group.clone())),
        ("date".into(), Value::Str(doc.date.clone())),
        ("comments".into(), Value::Str(doc.comments.clone())),
        ("font_name".into(), Value::Str(doc.font_name.clone())),
        ("use_9px_font".into(), Value::Bool(doc.use_9px_font)),
        ("ice_colors".into(), Value::Bool(doc.ice_colors)),
        (
            "extended_colors".into(),
            Value::Bool(doc.extended_colors.unwrap_or(false)),
        ),
        ("palette".into(), palette_value(doc)),
        (
            "layers".into(),
            Value::Arr(effective_layers(doc).iter().map(layer_value).collect()),
        ),
    ];
    if let Some(a) = &doc.animation {
        let frames = a
            .frames
            .iter()
            .map(|f| {
                let mut o = vec![
                    ("delay_ms".to_string(), n(f.delay_ms)),
                    ("reveal".into(), Value::Str(f.reveal.clone())),
                ];
                if let Some(sb) = &f.scene_break {
                    o.push(("scene_break".into(), sb.clone()));
                }
                o.push((
                    "layers".into(),
                    Value::Arr(f.layers.iter().map(layer_value).collect()),
                ));
                Value::Obj(o)
            })
            .collect();
        payload.push((
            "animation".into(),
            Value::Obj(vec![
                ("fps".into(), n(a.fps)),
                ("frames".into(), Value::Arr(frames)),
            ]),
        ));
    }
    let compressed = zlib::compress(json::write(&Value::Obj(payload)).as_bytes());
    let mut out = Vec::with_capacity(10 + compressed.len());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    out.extend(compressed);
    out
}
