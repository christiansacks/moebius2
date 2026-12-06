// Captures the legacy JavaScript BIN / XBin / Ctrl-A readers and writers.
//   * every ANSI corpus file is written in all three formats by the JS writers (the file itself is
//     the encoder oracle) and read back by the JS readers (the dump is the reader oracle);
//   * hand-built inputs exercise XBin compression, fonts, palettes, Ctrl-A codes and error cases.
//
// Usage: node tools/gen_formats_oracle.js /path/to/moebius   (run gen_ansi_oracle.js first)
const fs = require("fs");
const path = require("path");
const root = path.resolve(process.argv[2] || "");
const lib = (n) => path.join(root, "app", "libtextmode", n);

const RealDate = Date; // the SAUCE writer stamps today's date; pin it
global.Date = class extends RealDate { constructor(...a) { if (a.length) super(...a); else super(2026, 0, 2); } };

const palette = require(lib("palette.js"));
const {Ansi} = require(lib("ansi.js"));
const bt = require(lib("binary_text.js"));
// The legacy XBin writer embeds a second SAUCE record inside its cell data by accident. Make the
// oracle writer skip it, which is the behaviour the port intentionally has.
const real_encode_as_bin = bt.encode_as_bin;
bt.encode_as_bin = (doc, without) => real_encode_as_bin(doc, true);
const xb = require(lib("xbin.js"));
bt.encode_as_bin = real_encode_as_bin;
const {encode_as_bin} = bt;
const {encode_as_xbin} = xb;
const {CtrlA, encode_as_ctrla} = require(lib("ctrla.js"));

const corpus = path.join(__dirname, "..", "libtextmode", "tests", "corpus");
const out = path.join(__dirname, "..", "libtextmode", "tests", "formats");
fs.rmSync(out, {recursive: true, force: true});
fs.mkdirSync(out, {recursive: true});

const fnv = (b) => { let h = 0xcbf29ce484222325n; for (const x of b) { h ^= BigInt(x); h = (h * 0x100000001b3n) & 0xffffffffffffffffn; } return h.toString(16).padStart(16, "0"); };
const u8 = (r) => Buffer.from(r.buffer, r.byteOffset, r.byteLength);
const lat = (s) => Buffer.from(s, "latin1");

function dump(doc) {
    const pal = doc.palette === palette.ega ? "ega" : doc.palette === palette.c64 ? "c64"
        : "custom " + doc.palette.map((c) => `${c.r}.${c.g}.${c.b}`).join(" ");
    const lines = [
        `columns ${doc.columns}`, `rows ${doc.rows}`, `palette ${pal}`, `font ${doc.font_name}`,
        `ice ${doc.ice_colors ? 1 : 0}`, `fheight ${doc.font_height === undefined ? "-" : doc.font_height}`,
        `fontbytes ${doc.font_bytes ? doc.font_bytes.length + " " + fnv(doc.font_bytes) : "-"}`,
    ];
    for (let y = 0; y < doc.rows; y++) {
        const cells = [];
        for (let x = 0; x < doc.columns; x++) { const b = doc.data[y * doc.columns + x]; cells.push(`${b.code},${b.fg},${b.bg}`); }
        lines.push(`row ${y} ${cells.join(" ")}`);
    }
    return lines.join("\n") + "\n";
}

function read_expected(Reader, bytes) {
    try { return dump(new Reader(bytes)); } catch (e) { return `error ${e}\n`; }
}

const readers = {bin: bt.BinaryText, xb: xb.XBin, ica: CtrlA};
const writers = {bin: encode_as_bin, xb: encode_as_xbin, ica: encode_as_ctrla};
let n = 0;

// 1. corpus files in every format
for (const f of fs.readdirSync(corpus).filter((x) => x.endsWith(".ans")).sort()) {
    const stem = f.slice(0, -4);
    const cols = fs.existsSync(path.join(corpus, `${stem}.cols`)) ? Number(fs.readFileSync(path.join(corpus, `${stem}.cols`), "utf8")) : undefined;
    for (const ext of Object.keys(writers)) {
        const doc = new Ansi(fs.readFileSync(path.join(corpus, f)), cols);
        if (doc.rows > 400 || doc.columns > 400) continue; // keep the corpus small
        let bytes;
        try { bytes = u8(writers[ext](doc, false)); } catch (e) { continue; } // e.g. odd columns for BIN
        fs.writeFileSync(path.join(out, `${stem}.${ext}`), bytes);
        fs.writeFileSync(path.join(out, `${stem}.${ext}.expected`), read_expected(readers[ext], bytes));
        if (cols) fs.writeFileSync(path.join(out, `${stem}.cols`), String(cols) + "\n");
        n++;
    }
}

// 2. hand-built reader inputs
function sauce({content, columns = 0, rows = 0, datatype = 1, filetype = 1, font = "IBM VGA", flags = 0}) {
    const rec = Buffer.alloc(128, 0);
    const put = (off, s, len) => { rec.fill(32, off, off + len); lat(s).copy(rec, off, 0, Math.min(len, s.length)); };
    put(0, "SAUCE00", 7); put(7, "T", 35); put(42, "me", 20); put(62, "grp", 20); put(82, "20260101", 8);
    rec.writeUInt32LE(content.length, 90); rec[94] = datatype; rec[95] = filetype;
    rec.writeUInt16LE(columns, 96); rec.writeUInt16LE(rows, 98); rec[105] = flags;
    rec.fill(0, 106, 128); lat(font).copy(rec, 106);
    return Buffer.concat([content, Buffer.from([0x1a]), rec]);
}
const cells = (n, f) => Buffer.from(Array.from({length: n}, (_, i) => f(i)).flat());
const xhdr = (cols, rows, fh, flags) => Buffer.from([88, 66, 73, 78, 26, cols & 255, cols >> 8, rows & 255, rows >> 8, fh, flags]);
const pal48 = Buffer.from(Array.from({length: 48}, (_, i) => (i * 5) % 64));
const font8 = Buffer.from(Array.from({length: 256 * 8}, (_, i) => (i * 7) & 255));

const hand = {
    "h_bin_nosauce_160.bin": cells(160 * 2, (i) => [65 + (i % 26), (i * 3) & 255]),
    "h_bin_sauce_80.bin": sauce({content: cells(80 * 3, (i) => [i & 255, (i * 7) & 255]), datatype: 5, filetype: 40}),
    "h_bin_c64.bin": sauce({content: cells(40 * 2, (i) => [i, i & 255]), datatype: 5, filetype: 20, font: "C64 PETSCII shifted"}),
    "h_bin_bad_rows.bin": cells(160 * 2 + 1, () => [1, 2]),
    "h_bin_ice.bin": sauce({content: cells(40, (i) => [i, 0x1f]), datatype: 5, filetype: 20, flags: 1}),
    "h_xb_plain.xb": Buffer.concat([xhdr(4, 2, 16, 0), cells(8, (i) => [66 + i, 0x1f - i])]),
    "h_xb_palette_font_ice.xb": Buffer.concat([xhdr(3, 2, 8, 1 | 2 | 8), pal48, font8, cells(6, (i) => [i, (i << 4) | 7])]),
    "h_xb_font_only.xb": Buffer.concat([xhdr(2, 2, 8, 2), font8, cells(4, (i) => [i + 65, 0x07])]),
    "h_xb_no_font_height.xb": Buffer.concat([xhdr(2, 1, 0, 0), cells(2, (i) => [i + 65, 0x07])]),
    // compressed: none(3 cells) | chars-repeat(2) | attrs-repeat(2) | both(3) -> 10 cells = 5x2
    "h_xb_rle_all_modes.xb": Buffer.concat([xhdr(5, 2, 16, 4),
        Buffer.from([0x02, 65, 0x11, 66, 0x12, 67, 0x13,   // NONE x3
            0x41, 68, 0x21, 0x22,                           // CHARACTERS x2: char 68, attrs
            0x81, 0x4f, 69, 70,                             // ATTRIBUTES x2: attr, chars
            0xc2, 71, 0x2e])]),                             // BOTH x3
    "h_xb_rle_with_sauce.xb": sauce({content: Buffer.concat([xhdr(2, 1, 16, 4), Buffer.from([0xc1, 88, 0x1c])]), datatype: 6, filetype: 0, columns: 2, rows: 1}),
    "h_xb_bad_header.xb": Buffer.from("NOPE\x1a....................", "latin1"),
    "h_xb_font512.xb": Buffer.concat([xhdr(2, 1, 16, 16), cells(2, () => [1, 2])]),
    "h_ica_basic.ica": lat("\x01Rred \x01Bblue\x01N plain\r\n\x01Hbold\x01I blink\x01Nx\x01Z ignored"),
    "h_ica_colours.ica": lat("\x01K\x01B\x01G\x01C\x01R\x01M\x01Y\x01W" + "\x01k\x01b\x01g\x01c\x01r\x01m\x01y\x01w" + "A\x010\x011\x012\x013\x014\x015\x016\x017B"),
    "h_ica_stack_cursor.ica": lat("ab\x01+\x01R\x011cd\x01-ef\x01<\x01<X\x01[Y\x01]\x01[Z\x01_W\x01-V"),
    "h_ica_clear_eol_literal.ica": lat("abc\x01Ldef\x01>\x01Ghi\x01a\x01Aj\x01z"),
    "h_ica_run_spaces.ica": Buffer.concat([lat("a"), Buffer.from([1, 130]), lat("b"), Buffer.from([1, 255]), lat("c\r\ndd\nee")]),
    "h_ica_wrap.ica": lat("x".repeat(170) + "\r\n!"),
    "h_ica_sauce_rows.ica": sauce({content: lat("\x01Rhi\x01N"), columns: 40, rows: 5}),
    "h_ica_sauce_zero_rows.ica": sauce({content: lat("\x01Rhi\r\n\r\nlast\x01N"), columns: 40, rows: 0}),
    "h_ica_empty.ica": Buffer.alloc(0),
};
for (const [name, bytes] of Object.entries(hand)) {
    const ext = name.split(".").pop();
    fs.writeFileSync(path.join(out, name), bytes);
    fs.writeFileSync(path.join(out, `${name}.expected`), read_expected(readers[ext], bytes));
    n++;
}
console.log(`wrote ${n} format files to ${out}`);

// zlib fixture: varied text so node's deflate picks dynamic Huffman codes.
{
    const zlib = require("zlib");
    let seed = 12345, text = "";
    for (let i = 0; i < 4000; i++) { seed = (seed * 1103515245 + 12345) & 0x7fffffff; text += String.fromCharCode(32 + (seed >> 16) % 90) + (i % 7 === 0 ? "ab,cd:" : ""); }
    const fx = path.join(__dirname, "..", "libtextmode", "tests", "fixtures");
    fs.writeFileSync(path.join(fx, "zlib_sample.txt"), text);
    fs.writeFileSync(path.join(fx, "zlib_sample.z"), zlib.deflateSync(Buffer.from(text), {level: 9}));
}

// zstd fixtures: real compressed frames from node (levels 1..19, text / repeated / random / JSON-like data).
{
    const zlib = require("zlib");
    const fx = path.join(__dirname, "..", "libtextmode", "tests", "fixtures", "zstd");
    fs.rmSync(fx, {recursive: true, force: true});
    fs.mkdirSync(fx, {recursive: true});
    let seed = 99;
    const rnd = () => (seed = (seed * 1103515245 + 12345) & 0x7fffffff) >> 8;
    const words = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa", "lambda", "mu"];
    const text = (n) => { let s = ""; while (s.length < n) s += words[rnd() % words.length] + (rnd() % 7 === 0 ? ".\n" : " "); return Buffer.from(s.slice(0, n)); };
    const json = (n) => Buffer.from(JSON.stringify(Array.from({length: n}, (_, i) => ({code: rnd() % 256, fg: rnd() % 16, bg: rnd() % 16, name: words[i % 12]}))));
    const samples = {
        empty: Buffer.alloc(0),
        one_byte: Buffer.from("x"),
        tiny_text: Buffer.from("hello hello hello hello"),
        rle_run: Buffer.alloc(5000, 0x41),
        text_2k: text(2000),
        text_20k: text(20000),
        text_300k: text(300000),
        json_small: json(60),
        json_big: json(4000),
        random_1k: Buffer.from(Array.from({length: 1000}, () => rnd() & 255)),
        random_200k: Buffer.from(Array.from({length: 200000}, () => rnd() & 255)),
        skewed_bytes: Buffer.from(Array.from({length: 30000}, () => (rnd() % 8 === 0 ? rnd() & 255 : 32))),
        binary_cells: Buffer.from(Array.from({length: 40000}, (_, i) => (i % 2 ? (rnd() % 16) * 17 : 32 + (rnd() % 90)))),
        repeats_far: Buffer.concat([text(50000), text(100), text(50000).subarray(0, 40000)]),
    };
    let n = 0;
    for (const [name, buf] of Object.entries(samples)) {
        fs.writeFileSync(path.join(fx, `${name}.raw`), buf);
        for (const level of [1, 3, 9, 19]) {
            const z = zlib.zstdCompressSync(buf, {params: {[zlib.constants.ZSTD_c_compressionLevel]: level, [zlib.constants.ZSTD_c_checksumFlag]: level >= 9 ? 1 : 0}});
            fs.writeFileSync(path.join(fx, `${name}.l${level}.zst`), z);
            n++;
        }
    }
    console.log(`wrote ${n} zstd fixtures`);
}
