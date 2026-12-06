// Records the legacy JavaScript ANSI-animation code: detection of ESC[2J-separated frames and the
// stream writer for every reveal effect (scramble uses a pinned pseudo-random source).
//
// Usage: node tools/gen_anim_oracle.js /path/to/moebius
const fs = require("fs");
const path = require("path");
const root = path.resolve(process.argv[2] || "");
const lib = (n) => path.join(root, "app", "libtextmode", n);
const L = require(lib("libtextmode.js"));
const {read_mob, encode_as_mob} = require(lib("mob.js"));
const palette = require(lib("palette.js"));
const out = path.join(__dirname, "..", "libtextmode", "tests", "anim");
fs.rmSync(out, {recursive: true, force: true});
fs.mkdirSync(out, {recursive: true});

// Deterministic Math.random for the scramble effect (the Rust test uses the same generator).
let rs = 123456789;
Math.random = () => { rs = (Math.imul(rs, 1664525) + 1013904223) >>> 0; return rs / 4294967296; };
const reset_random = () => { rs = 123456789; };

const cell = (b) => {
    if (b === null || b === undefined) return "-";
    let s = `${b.code},${b.fg},${b.bg}`;
    if (b.fg_rgb) s += `,F${b.fg_rgb.r}.${b.fg_rgb.g}.${b.fg_rgb.b}`;
    if (b.bg_rgb) s += `,B${b.bg_rgb.r}.${b.bg_rgb.g}.${b.bg_rgb.b}`;
    if (b.fg_idx !== undefined) s += `,f${b.fg_idx}`;
    if (b.bg_idx !== undefined) s += `,b${b.bg_idx}`;
    return s;
};

// ---------------------------------------------------------------- detection
function dump_detect(bytes) {
    const d = L.read_bytes(bytes, "x.ans");
    if (!d.animation) return "none\n";
    const lines = [`columns ${d.columns}`, `rows ${d.rows}`, `title ${JSON.stringify(d.title)}`, `author ${JSON.stringify(d.author)}`,
        `font ${JSON.stringify(d.font_name)}`, `flags ${d.ice_colors ? 1 : 0} ${d.use_9px_font ? 1 : 0} ${d.extended_colors ? 1 : 0}`,
        `animation ${d.animation.fps} ${d.animation.frames.length}`];
    d.animation.frames.forEach((f, i) => {
        lines.push(`frame ${i} ${f.delay_ms} ${JSON.stringify(f.reveal)} ${f.scene_break === undefined ? "undefined" : JSON.stringify(f.scene_break)} ${f.layers.length}`);
        for (const l of f.layers) lines.push(`cells ${l.data.map(cell).join(" ")}`);
    });
    return lines.join("\n") + "\n";
}
const E = "\x1b[";
const lat = (s) => Buffer.from(s, "latin1");
const frame_text = (ch, color, rows = 3, width = 20) => Array.from({length: rows}, (_, r) => `${E}${color}m${String.fromCharCode(ch + r).repeat(width)}`).join("\r\n");
const sauce = (content, title = "Anim") => {
    const rec = Buffer.alloc(128, 0);
    const put = (off, s, len) => { rec.fill(32, off, off + len); lat(s).copy(rec, off, 0, Math.min(len, s.length)); };
    put(0, "SAUCE00", 7); put(7, title, 35); put(42, "me", 20); put(62, "grp", 20); put(82, "20260101", 8);
    rec.writeUInt32LE(content.length, 90); rec[94] = 1; rec[95] = 1; rec.writeUInt16LE(80, 96); rec.writeUInt16LE(25, 98);
    rec[105] = 0x13; rec.fill(0, 106, 128); lat("IBM VGA").copy(rec, 106);
    return Buffer.concat([content, Buffer.from([0x1a]), rec]);
};
const detect_cases = {
    three_frames: lat([frame_text(65, 31), frame_text(70, 32), frame_text(75, 33)].join(`${E}2J`)),
    leading_clear: lat(`${E}2J` + [frame_text(65, 31), frame_text(70, 32)].join(`${E}2J`)),
    short_chunks_ignored: lat([frame_text(65, 31), "tiny", frame_text(70, 32), "small"].join(`${E}2J`)),
    single_real_chunk: lat([frame_text(65, 31), "tiny"].join(`${E}2J`)),
    no_separator: lat(frame_text(65, 31, 5)),
    adjacent_separators: lat([frame_text(65, 31), "", frame_text(70, 32)].join(`${E}2J`) + `${E}2J${E}2J`),
    different_row_counts: lat([frame_text(65, 31, 2), frame_text(70, 32, 6), frame_text(75, 33, 4)].join(`${E}2J`)),
    different_widths: lat([frame_text(65, 31, 3, 30), frame_text(70, 32, 3, 55), frame_text(75, 33, 3, 10)].join(`${E}2J`)),
    with_sauce: sauce(lat([frame_text(65, 31), frame_text(70, 32)].join(`${E}2J`))),
    extended_colours: lat([`${E}38;5;196m` + "X".repeat(60), `${E}38;2;1;2;3m` + "Y".repeat(60)].join(`${E}2J`)),
};
for (const [name, bytes] of Object.entries(detect_cases)) {
    fs.writeFileSync(path.join(out, `detect_${name}.ans`), bytes);
    fs.writeFileSync(path.join(out, `detect_${name}.ans.expected`), dump_detect(bytes));
}

// ---------------------------------------------------------------- stream generation
const C = (code, fg, bg, extra = {}) => ({code, fg, bg, ...extra});
const layer = (name, data, o = {}) => ({name, visible: true, locked: false, opacity: 1, blend_mode: "normal", offset_x: 0, offset_y: 0, data, ...o});
const W = 7, H = 4;
const pic = (seed, ext = false) => Array.from({length: W * H}, (_, i) => {
    const v = (i * 7 + seed * 13) % 11;
    if (v < 3) return null;
    if (v === 3) return C(32, 7, 0);
    if (v === 4) return C(0xdb, (seed + i) % 16, 0);
    if (v === 5 && ext) return C(65 + i % 26, 7, 0, {fg_rgb: {r: seed * 20, g: i * 9 % 256, b: 100}, fg_idx: 100 + i});
    return C(65 + ((i + seed) % 26), (i + seed * 3) % 16, (i * 5 + seed) % 16);
});
const base = (frames, o = {}) => ({columns: W, rows: H, title: "", author: "", group: "", date: "", comments: "", font_name: "IBM VGA", use_9px_font: false, ice_colors: false, extended_colors: false, palette: palette.ega,
    layers: frames[0].layers, animation: {fps: 8, frames}, ...o});
const frame = (layers, reveal, scene_break, delay_ms = 0) => ({delay_ms, reveal, ...(scene_break === undefined ? {} : {scene_break}), layers});

let count = 0;
function stream_case(name, doc_obj, seed_random = true) {
    const mob = encode_as_mob(doc_obj);
    const doc = read_mob(mob);
    reset_random();
    const stream = L.generate_animation_stream(doc);
    fs.writeFileSync(path.join(out, `${name}.mob`), mob);
    fs.writeFileSync(path.join(out, `${name}.mob.expected`), stream ? Buffer.from(stream) : Buffer.alloc(0));
    count++;
}
for (const effect of ["instant", "wipe_down", "wipe_up", "wipe_right", "wipe_left", "diagonal", "starburst", "scramble", "checkerboard", "inchworm", "", "no_such_effect"]) {
    for (const ext of [false, true]) {
        stream_case(`effect_${effect || "empty"}_${ext ? "ext" : "std"}`, base([frame([layer("A", pic(1, ext))], effect), frame([layer("A", pic(2, ext)), layer("B", pic(3, ext), {opacity: 0.5})], effect, true)], {extended_colors: ext}));
    }
}
stream_case("diff_frames", base([frame([layer("A", pic(1))], "wipe_down"), frame([layer("A", pic(1).map((c, i) => (i % 5 === 0 ? C(88, 2, 3) : c)))], "instant", false), frame([layer("A", pic(4))], "instant", false), frame([layer("A", pic(4))], "instant", false)]));
stream_case("diff_first_frame_is_full", base([frame([layer("A", pic(2))], "instant", false), frame([layer("A", pic(3))], "wipe_up", false)]));
stream_case("diff_ext_colours", base([frame([layer("A", pic(1, true))], "instant"), frame([layer("A", pic(2, true))], "instant", false)], {extended_colors: true}));
stream_case("diff_ice", base([frame([layer("A", pic(1))], "instant"), frame([layer("A", pic(5))], "instant", false)], {ice_colors: true}));
stream_case("hidden_layer_and_transparency", base([frame([layer("A", pic(1)), layer("B", pic(2), {visible: false}), layer("C", pic(3).map((c, i) => (i % 2 ? null : c)))], "checkerboard")]));
stream_case("single_frame", base([frame([layer("A", pic(6))], "inchworm")]));
stream_case("empty_animation_is_null", base([frame([layer("A", pic(1))], "instant")], {animation: {fps: 8, frames: []}}));
console.log(`wrote ${Object.keys(detect_cases).length} detection cases and ${count} stream cases`);
