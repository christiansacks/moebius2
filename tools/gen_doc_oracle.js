// Captures the legacy JavaScript document model: .mob files (layers, blending, animation) and the
// editing operations (flip, rotate, insert/delete, scroll, resize, compress).
//
// Usage: node tools/gen_doc_oracle.js /path/to/moebius
const fs = require("fs");
const path = require("path");
const root = path.resolve(process.argv[2] || "");
const lib = (n) => path.join(root, "app", "libtextmode", n);
const L = require(lib("libtextmode.js"));
const palette = require(lib("palette.js"));
const {read_mob, encode_as_mob} = require(lib("mob.js"));
const {resize_canvas} = require(lib("textmode.js"));

const out = path.join(__dirname, "..", "libtextmode", "tests", "docs");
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
const cells = (a) => Array.from(a, cell).join(" ");

// ---------------------------------------------------------------- .mob
function dump_mob(d) {
    const pal = d.palette === undefined ? "ega" : palette.has_ansi_palette(d.palette) ? "ega" : palette.has_c64_palette(d.palette) ? "c64"
        : "custom " + d.palette.map((c) => `${c.r}.${c.g}.${c.b}`).join(" ");
    const lines = [
        `columns ${d.columns}`, `rows ${d.rows}`,
        `title ${JSON.stringify(d.title)}`, `author ${JSON.stringify(d.author)}`, `group ${JSON.stringify(d.group)}`,
        `date ${JSON.stringify(d.date)}`, `comments ${JSON.stringify(d.comments)}`, `font ${JSON.stringify(d.font_name)}`,
        `flags ${d.use_9px_font ? 1 : 0} ${d.ice_colors ? 1 : 0} ${d.extended_colors ? 1 : 0}`, `palette ${pal}`,
    ];
    const layer_lines = (ls) => {
        lines.push(`layers ${ls.length}`);
        for (const l of ls) {
            lines.push(`layer ${JSON.stringify(l.name)} ${l.visible ? 1 : 0} ${l.locked ? 1 : 0} ${l.opacity} ${JSON.stringify(l.blend_mode)} ${l.offset_x} ${l.offset_y}`);
            lines.push(`cells ${cells(l.data || [])}`);
        }
    };
    layer_lines(d.layers);
    lines.push(`flat ${cells(L.composite_layers(d.layers, d.columns, d.rows, d.extended_colors))}`);
    if (d.animation) {
        lines.push(`animation ${d.animation.fps} ${d.animation.frames.length}`);
        d.animation.frames.forEach((f, i) => {
            lines.push(`frame ${i} ${f.delay_ms} ${JSON.stringify(f.reveal)} ${f.scene_break === undefined ? "undefined" : JSON.stringify(f.scene_break)}`);
            layer_lines(f.layers);
        });
    } else lines.push("animation none");
    return lines.join("\n") + "\n";
}

function mob_case(name, bytes) {
    fs.writeFileSync(path.join(out, `${name}.mob`), bytes);
    let text;
    try { text = dump_mob(read_mob(bytes)); } catch (e) { text = `error ${e.message}\n`; }
    fs.writeFileSync(path.join(out, `${name}.mob.expected`), text);
}

const C = (code, fg, bg, extra = {}) => ({code, fg, bg, ...extra});
const layer = (name, data, o = {}) => ({name, visible: true, locked: false, opacity: 1, blend_mode: "normal", offset_x: 0, offset_y: 0, data, ...o});
const base = (o) => ({columns: 3, rows: 2, title: "", author: "", group: "", date: "", comments: "", font_name: "IBM VGA", use_9px_font: false, ice_colors: false, extended_colors: false, palette: palette.ega, layers: [], ...o});

const bottom = [C(65, 7, 0), C(66, 15, 4), C(67, 2, 1), C(68, 14, 9), C(69, 0, 15), C(70, 5, 3)];
const top = [C(88, 1, 6), null, C(89, 12, 2), null, C(90, 8, 8), C(91, 11, 13)];
const rgbtop = [C(88, 1, 6, {fg_rgb: {r: 200, g: 30, b: 90}, bg_rgb: {r: 10, g: 220, b: 40}, fg_idx: 160, bg_idx: 41}), null, C(89, 12, 2, {fg_idx: 99}), null, C(90, 8, 8, {bg_rgb: {r: 5, g: 5, b: 250}}), C(91, 11, 13)];

mob_case("basic", encode_as_mob(base({title: "Hello \"quoted\" é中\n", author: "me", group: "grp", date: "20260102", comments: "line1\nline2", layers: [layer("Background", bottom)]})));
for (const mode of ["normal", "multiply", "screen", "overlay"]) {
    for (const opacity of [1, 0.5, 0.25]) {
        for (const ext of [false, true]) {
            mob_case(`blend_${mode}_${opacity}_${ext ? "ext" : "std"}`.replace(".", "p"),
                encode_as_mob(base({extended_colors: ext, layers: [layer("Background", bottom), layer("Top", ext ? rgbtop : top, {opacity, blend_mode: mode})]})));
        }
    }
}
mob_case("hidden_locked_offset", encode_as_mob(base({layers: [layer("A", bottom, {locked: true, offset_x: 2, offset_y: -1}), layer("B", top, {visible: false}), layer("C", top)]})));
mob_case("palette_c64", encode_as_mob(base({palette: palette.c64, font_name: "C64 PETSCII shifted", layers: [layer("L", bottom)]})));
mob_case("palette_custom", encode_as_mob(base({palette: Array.from({length: 16}, (_, i) => ({r: i * 4, g: 63 - i, b: i * 2})), layers: [layer("L", bottom)]})));
mob_case("palette_absent", encode_as_mob(base({palette: undefined, layers: [layer("L", bottom)]})));
mob_case("flags", encode_as_mob(base({use_9px_font: true, ice_colors: true, extended_colors: true, font_name: "Topaz 500", layers: [layer("L", rgbtop)]})));
mob_case("animation", encode_as_mob(base({
    layers: [layer("F0", bottom)],
    animation: {fps: 12, frames: [
        {delay_ms: 100, reveal: "inchworm", layers: [layer("F0", bottom)]},
        {delay_ms: 0, reveal: "wipe", scene_break: true, layers: [layer("F1", top), layer("F1b", bottom, {opacity: 0.5})]},
        {delay_ms: 250, reveal: "", scene_break: 5, layers: []},
    ]},
})));
mob_case("animation_empty_frames", encode_as_mob(base({layers: [layer("L", bottom)], animation: {fps: 8, frames: []}})));
// Hand-written payloads: missing / odd fields.
const zlib = require("zlib");
function raw_mob(payload_text) {
    const compressed = zlib.deflateSync(Buffer.from(payload_text, "utf8"), {level: 9});
    const h = Buffer.alloc(10); Buffer.from([0x4D, 0x4F, 0x42, 0x01]).copy(h, 0); h.writeUInt16LE(1, 4); h.writeUInt32LE(compressed.length, 6);
    return Buffer.concat([h, compressed]);
}
mob_case("sparse_fields", raw_mob(JSON.stringify({columns: 2, rows: 1, layers: [{data: [{code: 65, fg: 7, bg: 0}, null]}, {name: "", visible: 0, opacity: "x", blend_mode: "", offset_x: null, data: [null, {code: 66, fg: 1, bg: 2}]}]})));
mob_case("fps_zero_and_truthy_flags", raw_mob(JSON.stringify({columns: 1, rows: 1, use_9px_font: 1, ice_colors: "yes", extended_colors: 0, layers: [], animation: {fps: 0, frames: [{layers: [{data: [{code: 1, fg: 2, bg: 3}]}]}]}})));
mob_case("err_bad_magic", Buffer.from("NOPE0123456789"));
mob_case("err_short", Buffer.from([0x4D, 0x4F, 0x42, 0x01]));
mob_case("err_bad_zlib", Buffer.concat([Buffer.from([0x4D, 0x4F, 0x42, 0x01, 1, 0, 8, 0, 0, 0]), Buffer.from("garbage!")]));
mob_case("err_bad_json", raw_mob("{not json"));
mob_case("err_no_layers", raw_mob(JSON.stringify({columns: 1, rows: 1})));

// ---------------------------------------------------------------- editing operations
const cases = [];
const run = (name, args, blocks, fn) => {
    const input = {columns: blocks.columns, rows: blocks.rows, data: blocks.data.map((b) => ({...b}))};
    const res = fn(input);
    cases.push({name, args, input: blocks, result: res});
};
const lcg = (seed) => () => (seed = (seed * 1103515245 + 12345) & 0x7fffffff) >> 8;
function random_blocks(columns, rows, seed) {
    const r = lcg(seed);
    return {columns, rows, data: Array.from({length: columns * rows}, () => ({code: r() % 256, fg: r() % 16, bg: r() % 16}))};
}
const all_codes = {columns: 16, rows: 16, data: Array.from({length: 256}, (_, i) => ({code: i, fg: i % 16, bg: (i >> 4) % 16}))};
const fmt_blocks = (b) => `${b.columns} ${b.rows}\n${cells(b.data)}`;

for (const [label, b] of [["codes", all_codes], ["rect", random_blocks(7, 3, 5)], ["col", random_blocks(1, 6, 9)], ["row", random_blocks(9, 1, 2)]]) {
    run(`flip_x ${label}`, [], b, (x) => L.flip_x(x));
    run(`flip_y ${label}`, [], b, (x) => L.flip_y(x));
    run(`rotate ${label}`, [], b, (x) => L.rotate(x));
}

function doc_from(b) { return {columns: b.columns, rows: b.rows, data: b.data.map((c) => ({...c}))}; }
const grid = random_blocks(6, 5, 77);
const strip = (n, seed) => random_blocks(n, 1, seed).data;
const doc_cases = [
    ["insert_row", [2], (d) => L.insert_row(d, 2)],
    ["insert_row", [0], (d) => L.insert_row(d, 0)],
    ["insert_row_blocks", [3], (d, r) => L.insert_row(d, 3, r), strip(6, 1)],
    ["insert_row", [4], (d) => L.insert_row(d, 4)],
    ["delete_row", [1], (d) => L.delete_row(d, 1)],
    ["delete_row_blocks", [0], (d, r) => L.delete_row(d, 0, r), strip(6, 2)],
    ["delete_row", [4], (d) => L.delete_row(d, 4)],
    ["insert_column", [2], (d) => L.insert_column(d, 2)],
    ["insert_column", [0], (d) => L.insert_column(d, 0)],
    ["insert_column_blocks", [5], (d, r) => L.insert_column(d, 5, r), strip(5, 3)],
    ["delete_column", [3], (d) => L.delete_column(d, 3)],
    ["delete_column_blocks", [0], (d, r) => L.delete_column(d, 0, r), strip(5, 4)],
    ["scroll_up", [], (d) => { L.scroll_canvas_up(d); }],
    ["scroll_down", [], (d) => { L.scroll_canvas_down(d); }],
    ["scroll_left", [], (d) => { L.scroll_canvas_left(d); }],
    ["scroll_right", [], (d) => { L.scroll_canvas_right(d); }],
    ["resize", [9, 3], (d) => { resize_canvas(d, 9, 3); }],
    ["resize", [3, 8], (d) => { resize_canvas(d, 3, 8); }],
    ["resize", [6, 5], (d) => { resize_canvas(d, 6, 5); }],
];
for (const [name, args, fn, repl] of doc_cases) {
    const d = doc_from(grid);
    const removed = fn(d, repl);
    // scroll_down in the legacy code leaves an extra stray row behind the canvas; keep only the canvas.
    const after = {columns: d.columns, rows: d.rows, data: d.data.slice(0, d.columns * d.rows)};
    cases.push({name, args, input: grid, result: after, removed: removed ? Array.from(removed) : null, repl});
}
// get_blocks
for (const [sx, sy, dx, dy] of [[0, 0, 5, 4], [1, 1, 3, 2], [2, 0, 9, 9], [5, 4, 5, 4]]) {
    const d = {...doc_from(grid)};
    const g = L.get_blocks(d, sx, sy, dx, dy);
    cases.push({name: "get_blocks", args: [sx, sy, dx, dy], input: grid, result: g});
}
// compress / uncompress (wire format of the collaboration protocol)
for (const [label, g] of [["rand", grid], ["runs", {columns: 4, rows: 2, data: [1, 1, 1, 2, 2, 3, 3, 3].map((c) => ({code: c, fg: c % 2 ? 7 : 3, bg: 0}))}],
    ["ext", {columns: 3, rows: 1, data: [C(1, 1, 1, {fg_rgb: {r: 1, g: 2, b: 3}}), C(1, 1, 1), C(2, 1, 1, {bg_idx: 77, fg_idx: 5})]}]]) {
    const d = L.new_document({columns: g.columns, rows: g.rows, data: g.data.map((c) => ({...c}))});
    const comp = L.compress(d);
    cases.push({name: "compress", args: [label], input: g, wire: JSON.stringify(comp.compressed_data)});
}

let text = "";
for (const c of cases) {
    text += `case ${c.name} ${c.args.join(" ")}\n`.replace(/ \n$/, "\n");
    text += `in ${fmt_blocks(c.input)}\n`;
    if (c.result) text += `out ${fmt_blocks(c.result)}\n`;
    if (c.removed) text += `removed ${cells(c.removed)}\n`;
    if (c.repl) text += `repl ${cells(c.repl)}\n`;
    if (c.wire) text += `wire ${c.wire}\n`;
    text += "end\n";
}
fs.writeFileSync(path.join(out, "ops.txt"), text);
console.log(`wrote ${fs.readdirSync(out).length} files, ${cases.length} op cases`);
