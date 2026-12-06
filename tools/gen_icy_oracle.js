// Builds IcyDraw (.icy) files in the v0 (tEXt/zTXt + base64) and v1 (icYD, optionally zstd) layouts
// and records what the legacy JavaScript reader makes of them.
//
// Usage: node tools/gen_icy_oracle.js /path/to/moebius
const fs = require("fs");
const path = require("path");
const zlib = require("zlib");
const root = path.resolve(process.argv[2] || "");
const lib = (n) => path.join(root, "app", "libtextmode", n);
const L = require(lib("libtextmode.js"));
const {read_icy} = require(lib("icy.js"));
const out = path.join(__dirname, "..", "libtextmode", "tests", "icy");
fs.rmSync(out, {recursive: true, force: true});
fs.mkdirSync(out, {recursive: true});

const cell = (b) => {
    if (b === null || b === undefined) return "-";
    let s = `${b.code},${b.fg},${b.bg}`;
    if (b.fg_rgb) s += `,F${b.fg_rgb.r}.${b.fg_rgb.g}.${b.fg_rgb.b}`;
    if (b.bg_rgb) s += `,B${b.bg_rgb.r}.${b.bg_rgb.g}.${b.bg_rgb.b}`;
    if (b.fg_idx !== undefined) s += `,f${b.fg_idx}`;
    if (b.bg_idx !== undefined) s += `,b${b.bg_idx}`;
    return s;
};
function dump(d) {
    const lines = [`columns ${d.columns}`, `rows ${d.rows}`, `extended ${d.extended_colors ? 1 : 0}`, `layers ${d.layers.length}`];
    for (const l of d.layers) {
        lines.push(`layer ${JSON.stringify(l.name)} ${l.visible ? 1 : 0} ${l.locked ? 1 : 0}`);
        lines.push(`cells ${l.data.map(cell).join(" ")}`);
    }
    lines.push(`flat ${L.composite_layers(d.layers, d.columns, d.rows, d.extended_colors).map(cell).join(" ")}`);
    return lines.join("\n") + "\n";
}
function emit(name, bytes) {
    fs.writeFileSync(path.join(out, `${name}.icy`), bytes);
    let text;
    try { text = dump(read_icy(bytes)); } catch (e) { text = `error ${e.message}\n`; }
    fs.writeFileSync(path.join(out, `${name}.icy.expected`), text);
}

// ---- PNG container (CRCs are not checked by the reader)
const SIG = Buffer.from([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
const png_chunk = (type, data) => { const h = Buffer.alloc(8); h.writeUInt32BE(data.length, 0); h.write(type, 4, "ascii"); return Buffer.concat([h, data, Buffer.alloc(4)]); };
const png = (chunks) => Buffer.concat([SIG, png_chunk("IHDR", Buffer.alloc(13)), ...chunks, png_chunk("IEND", Buffer.alloc(0))]);
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n >>> 0); return b; };
const i32 = (n) => { const b = Buffer.alloc(4); b.writeInt32LE(n); return b; };
const u16 = (n) => { const b = Buffer.alloc(2); b.writeUInt16LE(n); return b; };
const str = (s) => { const t = Buffer.from(s, "utf8"); return Buffer.concat([u32(t.length), t]); };

// ---- colours (v1 tag encoding)
const col = (c) => c === null || c === undefined ? Buffer.from([0]) : c.p !== undefined ? Buffer.from([1 + c.p]) : c.e !== undefined ? Buffer.from([0x11, c.e]) : Buffer.from([0x12, ...c.rgb]);

function v1_layer({name, visible = true, locked = false, width, height, cells}) {
    const flags = (visible ? 1 : 0) | (locked ? 4 : 0);
    const parts = [str(name), Buffer.from([0]), Buffer.alloc(4), u32(flags), i32(0), i32(0), i32(width), i32(height)];
    for (const c of cells) parts.push(u32(c.cp), col(c.fg), col(c.bg), Buffer.from([0]), u16(0));
    return Buffer.concat(parts);
}
const icyd = (keyword, data) => png_chunk("icYD", Buffer.concat([Buffer.from([0]), u16(Buffer.byteLength(keyword)), Buffer.from(keyword), u32(data.length), data]));
const iced_v1 = (columns, rows, compression) => Buffer.concat([u16(1), Buffer.from([compression]), Buffer.alloc(4), u32(columns), u32(rows), Buffer.from([8, 16])]);
function v1_file({columns, rows, layers, zstd = false, extra = [], truncate_layer = -1}) {
    const comp = zstd ? 2 : 0;
    const chunks = [icyd("ICED", iced_v1(columns, rows, comp))];
    layers.forEach((l, i) => {
        let d = v1_layer(l);
        if (i === truncate_layer) d = d.subarray(0, d.length - 5);
        chunks.push(icyd("LAYER", zstd ? zlib.zstdCompressSync(d) : d));
    });
    chunks.push(...extra);
    chunks.push(icyd("END", Buffer.alloc(0)));
    return png(chunks);
}
const C = (cp, fg, bg) => ({cp, fg, bg});
const blank = C(0x20, null, null);
const grid = (w, h, f) => Array.from({length: w * h}, (_, i) => f(i % w, Math.floor(i / w), i));
const lay = (name, w, h, f, o = {}) => ({name, width: w, height: h, cells: grid(w, h, f), ...o});

const rich = (x, y, i) => {
    switch (i % 7) {
        case 0: return blank;
        case 1: return C(65 + (i % 26), {p: i % 16}, {p: (i * 3) % 16});
        case 2: return C(0xdb, {e: (i * 11) % 256}, null);
        case 3: return C(66, null, {rgb: [i * 5 % 256, 200, 30]});
        case 4: return C(0x20, null, {p: 4});
        case 5: return C(0xb0, {rgb: [1, 2, 3]}, {e: 200});
        default: return C(0, {p: 15}, null);
    }
};

emit("v1_basic", v1_file({columns: 6, rows: 4, layers: [lay("Background", 6, 4, rich)]}));
emit("v1_multi_layers", v1_file({columns: 5, rows: 3, layers: [
    lay("Base", 5, 3, rich), lay("Smaller", 3, 2, (x, y) => C(88 + x, {p: 14}, {p: y}), {locked: true}),
    lay("Bigger than canvas", 8, 6, (x, y) => C(48 + x, {p: 2}, null), {visible: false}), lay("", 2, 2, () => C(0x5a, {p: 12}, {p: 1}))]}));
emit("v1_zstd", v1_file({columns: 6, rows: 4, zstd: true, layers: [lay("Background", 6, 4, rich), lay("Top", 6, 4, (x, y, i) => (i % 3 ? blank : C(81, {p: 9}, null)))]}));
emit("v1_zstd_big", v1_file({columns: 80, rows: 50, zstd: true, layers: [lay("Art", 80, 50, (x, y, i) => C(32 + ((x * 7 + y * 3) % 200), {p: (x + y) % 16}, {p: (x * y) % 8}))]}));
emit("v1_truncated_layer_is_skipped", v1_file({columns: 4, rows: 2, layers: [lay("Good", 4, 2, rich), lay("Cut", 4, 2, rich)], truncate_layer: 1}));
emit("v1_only_truncated_layer", v1_file({columns: 4, rows: 2, layers: [lay("Cut", 4, 2, rich)], truncate_layer: 0}));
emit("v1_no_layers", png([icyd("ICED", iced_v1(4, 4, 0)), icyd("END", Buffer.alloc(0))]));
emit("v1_content_after_end", (() => { const f = v1_file({columns: 3, rows: 1, layers: [lay("L", 3, 1, rich)]}); return f; })());
emit("v1_layer_after_end_ignored", png([icyd("ICED", iced_v1(3, 1, 0)), icyd("LAYER", v1_layer(lay("A", 3, 1, rich))), icyd("END", Buffer.alloc(0)), icyd("LAYER", v1_layer(lay("B", 3, 1, rich)))]));
emit("v1_default_size_without_iced", png([icyd("LAYER", v1_layer(lay("A", 80, 25, (x, y, i) => (i % 97 ? blank : C(35, {p: 3}, null))))), icyd("END", Buffer.alloc(0))]));
emit("v1_short_chunks_skipped", png([icyd("ICED", iced_v1(2, 1, 0)), png_chunk("icYD", Buffer.from([1, 2, 3])), icyd("LAYER", v1_layer(lay("A", 2, 1, rich))), icyd("END", Buffer.alloc(0))]));

// ---- v0
const b64_text = (buf) => Buffer.from(buf.toString("base64"), "latin1");
const text_chunk = (kw, buf) => png_chunk("tEXt", Buffer.concat([Buffer.from(kw, "latin1"), Buffer.from([0]), b64_text(buf)]));
const ztxt_chunk = (kw, buf) => png_chunk("zTXt", Buffer.concat([Buffer.from(kw, "latin1"), Buffer.from([0, 0]), zlib.deflateSync(b64_text(buf))]));
const iced_v0 = (columns, rows, version = 0) => Buffer.concat([u16(version), Buffer.alloc(7), u32(columns), u32(rows)].concat(version === 0 ? [] : [Buffer.from([8, 16])]));
function v0_cells(rows) { // rows: arrays of {k: "short"|"long"|"skip", ...} or the string "eol"
    const parts = [];
    for (const r of rows) {
        for (const c of r) {
            if (c === "eol") parts.push(u16(0xc000));
            else if (c.k === "skip") parts.push(u16(0x8000));
            else if (c.k === "short") parts.push(u16(0x0800), Buffer.from([c.ch, c.fg, c.bg, 0]));
            else parts.push(u16(0), u32(c.ch), u32(c.fg), u32(c.bg), Buffer.from([0, c.ext || 0]));
        }
    }
    return Buffer.concat(parts);
}
function v0_layer({name, role = 0, visible = true, locked = false, width, height, stream}) {
    const flags = (visible ? 1 : 0) | (locked ? 4 : 0);
    return Buffer.concat([str(name), Buffer.from([role]), Buffer.alloc(4), Buffer.from([0]), Buffer.alloc(4), u32(flags), Buffer.from([0]), i32(0), i32(0), i32(width), i32(height), u16(0), Buffer.alloc(8), stream]);
}
const S = (ch, fg, bg) => ({k: "short", ch, fg, bg});
const Lg = (ch, fg, bg, ext = 0) => ({k: "long", ch, fg, bg, ext});
const NOCOL = 0x80000000;

const row_a = [S(65, 4, 1), Lg(66, 9, 0), Lg(67, 0x112233, 0x445566, 3), Lg(68, 200, NOCOL, 0x04), {k: "skip"}, Lg(0, NOCOL, NOCOL)];
const row_b = [S(0x41, 0x1f, 0x2e), "eol"];
const row_c = [Lg(0xdb, 7, 4, 0x08), Lg(0x5a, 0xff0000, 0x00ff00, 0x03), S(48, 1, 2)];

emit("v0_text", png([text_chunk("ICED", iced_v0(6, 3)), text_chunk("LAYER_0", v0_layer({name: "Background", width: 6, height: 3, stream: v0_cells([row_a, row_b, row_c])})), text_chunk("END", Buffer.alloc(0))]));
emit("v0_ztxt", png([ztxt_chunk("ICED", iced_v0(6, 3)), ztxt_chunk("LAYER_0", v0_layer({name: "Background", width: 6, height: 3, stream: v0_cells([row_a, row_b, row_c])})), ztxt_chunk("END", Buffer.alloc(0))]));
emit("v0_mixed_and_multi", png([ztxt_chunk("ICED", iced_v0(8, 4, 1)), text_chunk("FONT", Buffer.from("x")), text_chunk("FONT_1", Buffer.from("y")),
    text_chunk("LAYER_0", v0_layer({name: "One", width: 4, height: 2, stream: v0_cells([[S(1, 1, 1), S(2, 2, 2), S(3, 3, 3), S(4, 4, 4)], [S(5, 5, 5)]])})),
    text_chunk("LAYER_1", v0_layer({name: "Two", visible: false, locked: true, width: 3, height: 3, stream: v0_cells([row_c])})),
    text_chunk("END", Buffer.alloc(0))]));
emit("v0_image_layer_skipped", png([text_chunk("ICED", iced_v0(4, 2)), text_chunk("LAYER_0", v0_layer({name: "Img", role: 1, width: 4, height: 2, stream: v0_cells([[S(1, 1, 1)]])})), text_chunk("LAYER_1", v0_layer({name: "Real", width: 4, height: 2, stream: v0_cells([[S(66, 2, 3)]])})), text_chunk("END", Buffer.alloc(0))]));
// A layer whose rows continue in later records
emit("v0_continuation", png([text_chunk("ICED", iced_v0(3, 4)),
    text_chunk("LAYER_0", v0_layer({name: "Split", width: 3, height: 4, stream: v0_cells([[S(65, 1, 0), S(66, 1, 0), S(67, 1, 0)], [S(68, 2, 0), "eol"]])})),
    text_chunk("LAYER_0~1", v0_cells([[S(69, 3, 0), S(70, 3, 0), S(71, 3, 0)], [S(72, 4, 0)]])),
    text_chunk("END", Buffer.alloc(0))]));
emit("v0_bad_columns", png([text_chunk("ICED", iced_v0(0, 3)), text_chunk("LAYER_0", v0_layer({name: "x", width: 1, height: 1, stream: v0_cells([[S(1, 1, 1)]])}))]));
emit("v0_no_iced", png([text_chunk("LAYER_0", v0_layer({name: "x", width: 1, height: 1, stream: v0_cells([[S(1, 1, 1)]])}))]));
emit("v0_truncated_stream", png([text_chunk("ICED", iced_v0(4, 2)), text_chunk("LAYER_0", v0_layer({name: "x", width: 4, height: 2, stream: v0_cells([[S(1, 1, 1), Lg(66, 2, 3)]]).subarray(0, 14)}))]));
emit("v0_layer_header_too_short", png([text_chunk("ICED", iced_v0(2, 2)), text_chunk("LAYER_0", Buffer.from([1, 0, 0, 0, 65]))]));
emit("v0_base64_whitespace", (() => { const f = png([text_chunk("ICED", iced_v0(2, 1)), png_chunk("tEXt", Buffer.concat([Buffer.from("LAYER_0\0"), Buffer.from(v0_layer({name: "w", width: 2, height: 1, stream: v0_cells([[S(65, 1, 2), S(66, 3, 4)]])}).toString("base64").replace(/(.{20})/g, "$1\n"))]))]); return f; })());

// ---- errors
emit("err_not_png", Buffer.from("this is not a png file at all"));
emit("err_empty_png", png([]));
emit("err_text_without_nul", png([png_chunk("tEXt", Buffer.from("noseparator"))]));
console.log(`wrote ${fs.readdirSync(out).length / 2} icy files`);
