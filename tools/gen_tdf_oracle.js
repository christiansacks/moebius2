// Builds synthetic TheDraw font files (including malformed ones) and records what the legacy
// JavaScript TDF reader makes of them.
//
// Usage: node tools/gen_tdf_oracle.js /path/to/moebius
const fs = require("fs");
const path = require("path");
const root = path.resolve(process.argv[2] || "");
const tdf = require(path.join(root, "app", "libtextmode", "tdf.js"));
const out = path.join(__dirname, "..", "libtextmode", "tests", "tdf");
fs.rmSync(out, {recursive: true, force: true});
fs.mkdirSync(path.join(out, "index", "sub"), {recursive: true});
fs.mkdirSync(path.join(out, "index", ".hidden"), {recursive: true});
fs.mkdirSync(path.join(out, "index", "Alpha"), {recursive: true});

const MAGIC = Buffer.from("\x13TheDraw FONTS file\x1a", "latin1");

// glyphs: {char_code(33..126): Buffer of glyph bytes (width, height, data..., 0)}
function font({name, type, spacing = 2, block_size = 8, glyphs = {}, name_len, name_bytes}) {
    const head = Buffer.alloc(213, 0);
    head.set([0x55, 0xaa, 0x00, 0xff], 0);
    const nb = name_bytes || Buffer.from(name, "latin1");
    head[4] = name_len === undefined ? nb.length : name_len;
    nb.copy(head, 5, 0, 12);
    head[21] = type; head[22] = spacing; head[23] = block_size;
    let data = Buffer.alloc(0);
    for (let i = 0; i < 94; i++) {
        const g = glyphs[33 + i];
        if (g === undefined) { head.writeUInt16LE(0xffff, 25 + i * 2); continue; }
        head.writeUInt16LE(data.length, 25 + i * 2);
        data = Buffer.concat([data, g]);
    }
    return Buffer.concat([head, data]);
}
const cell = (c, a) => (a === undefined ? [c] : [c, a]);
const glyph = (type, rows, w = 3, h = rows.length) => {
    const bytes = [w, h];
    rows.forEach((r, i) => {
        for (const [c, a] of r) bytes.push(...cell(c, type === 2 ? a : undefined));
        if (i < rows.length - 1) bytes.push(13);
    });
    bytes.push(0);
    return Buffer.from(bytes);
};
const file = (...fonts) => Buffer.concat([MAGIC, ...fonts]);
const pad = (b, n = 233) => (b.length >= n ? b : Buffer.concat([b, Buffer.alloc(n - b.length)]));

const colour_glyphs = {
    65: glyph(2, [[[65, 0x1f], [66, 0x2e], [67, 0x07]], [[68, 0xf0], [69, 0x4c]]]),
    66: glyph(2, [[[0xdb, 0x0f]], [[0xdc, 0x71], [0xdf, 0x82]], [[0xb0, 0x13]]]),
    97: glyph(2, [[[1, 2]]]),
};
const outline_glyphs = {
    33: glyph(0, [[[65], [66]], [[67]]]),
    34: glyph(0, [[[0xc4], [0xc4], [0xc4], [0xc4]], [[0xb3]], [[0xda], [0xbf]]]),
    126: glyph(0, [[[0x41]]]),
};
const block_glyphs = {50: glyph(1, [[[0xdb], [0xdb]], [[0xdb]]])};

const files = {
    colour: file(font({name: "ColourFont", type: 2, glyphs: colour_glyphs})),
    outline: file(font({name: "Outline", type: 0, block_size: 4, glyphs: outline_glyphs})),
    block: file(font({name: "BlockFont", type: 1, block_size: 0, glyphs: block_glyphs})),
    multi: file(font({name: "First", type: 2, glyphs: colour_glyphs}), font({name: "Second", type: 0, glyphs: outline_glyphs}), font({name: "Third", type: 1, glyphs: block_glyphs})),
    junk_between: file(Buffer.from("junk junk"), font({name: "A", type: 0, glyphs: outline_glyphs}), Buffer.from([0x55, 0xaa, 0, 0xff, 1, 2, 3]), font({name: "B", type: 0, glyphs: outline_glyphs})),
    high_bit_name: file(font({name_bytes: Buffer.from([0xc1, 0xc2, 0x43, 0x20, 0x20]), type: 0, glyphs: outline_glyphs})),
    padded_name: file(font({name: "  spaced  ", type: 0, glyphs: outline_glyphs})),
    name_too_long: file(font({name: "AAAAAAAAAAAAA", type: 0, name_len: 13, glyphs: outline_glyphs})),
    empty_name: file(font({name: "", type: 0, glyphs: outline_glyphs})),
    ctrl_name: file(font({name_bytes: Buffer.from([0x01, 0x02, 0x03]), type: 0, glyphs: outline_glyphs})),
    no_glyphs: file(font({name: "Empty", type: 2, glyphs: {}})),
    offset_beyond_end: (() => { const f = font({name: "Bad", type: 0, glyphs: outline_glyphs}); f.writeUInt16LE(60000, 25); return file(f); })(),
    unterminated_glyph: file(font({name: "Open", type: 2, glyphs: {65: Buffer.from([3, 2, 65, 0x1f, 66])}})),
    unterminated_outline: file(font({name: "OpenO", type: 0, glyphs: {65: Buffer.from([3, 2, 65, 66, 13, 67])}})),
    cr_only_glyph: file(font({name: "Crs", type: 0, glyphs: {65: Buffer.from([1, 1, 13, 13, 65, 0])}})),
    bad_magic: pad(Buffer.concat([Buffer.from("\x13TheDraw FONTS fil_\x1a", "latin1"), font({name: "X", type: 0, glyphs: outline_glyphs})])),
    too_short: MAGIC,
    truncated_block: file(font({name: "Cut", type: 0, glyphs: outline_glyphs})).subarray(0, 20 + 150),
};

const fmt_rows = (rows) => rows.map((r) => r.map((c) => `${c.code},${c.fg},${c.bg}`).join(" ")).join(" | ");
const cellText = (b) => (b === null ? "-" : `${b.code},${b.fg},${b.bg}${b.fg_rgb ? `,F${b.fg_rgb.r}.${b.fg_rgb.g}.${b.fg_rgb.b}` : ""}${b.bg_rgb ? `,B${b.bg_rgb.r}.${b.bg_rgb.g}.${b.bg_rgb.b}` : ""}`);

function dump(file_path) {
    const lines = [];
    for (let i = 0; ; i++) {
        const f = tdf.get_font({file: file_path, font_index: i});
        if (!f) break;
        lines.push(`font ${i} ${JSON.stringify(f.name)} ${f.type} ${f.spacing} ${f.block_size}`);
        for (const [code, rows] of [...f.chars.entries()].sort((a, b) => a[0] - b[0])) {
            lines.push(`char ${code} ${fmt_rows(rows)}`);
            for (const [fg, bg, is_color, frgb, brgb] of [[9, 3, false], [9, 3, true], [1, 2, false, {r: 1, g: 2, b: 3}, {r: 4, g: 5, b: 6}]]) {
                let text;
                try {
                    const b = tdf.font_char_to_blocks(rows, f.block_size, fg, bg, is_color, frgb, brgb);
                    text = `${b.columns} ${b.rows} ${b.data.map(cellText).join(" ")}`;
                } catch (e) { text = `error ${e.name}`; }
                lines.push(`blocks ${is_color ? "c" : "m"}${frgb ? "r" : ""} ${text}`);
            }
        }
    }
    return lines.length ? lines.join("\n") + "\n" : "none\n";
}

for (const [name, bytes] of Object.entries(files)) {
    const p = path.join(out, `${name}.tdf`);
    fs.writeFileSync(p, bytes);
    fs.writeFileSync(`${p}.expected`, dump(p));
}

// Font index over a folder.
const idx = path.join(out, "index");
fs.writeFileSync(path.join(idx, "z_two.tdf"), files.multi);
fs.writeFileSync(path.join(idx, "a_one.TDF"), files.colour);
fs.writeFileSync(path.join(idx, "not_a_font.tdf"), files.bad_magic);
fs.writeFileSync(path.join(idx, "readme.txt"), "hi");
// git does not track empty folders; a non-font file keeps them in the repo
fs.writeFileSync(path.join(idx, "Alpha", ".gitkeep"), "");
fs.writeFileSync(path.join(idx, ".hidden", ".gitkeep"), "");
fs.writeFileSync(path.join(idx, "m_outline.tdf"), files.outline);
fs.writeFileSync(path.join(idx, "sub", "inner.tdf"), files.block);
(async () => {
    const entries = await tdf.build_font_index(idx);
    const text = entries.map((e) => `${e.is_dir ? "dir" : "font"} ${e.name} ${path.relative(idx, e.file)} ${e.font_index === undefined ? "-" : e.font_index}`).join("\n") + "\n";
    fs.writeFileSync(path.join(out, "index.expected"), text);
    console.log(`wrote ${Object.keys(files).length} fonts and an index of ${entries.length} entries`);
})();
