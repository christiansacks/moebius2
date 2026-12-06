// Captures what the legacy JavaScript ANSI encoder writes for every corpus file, in four variants.
// Run gen_ansi_oracle.js first (it creates the corpus).
//
// Usage: node tools/gen_encode_oracle.js /path/to/moebius
const fs = require("fs");
const path = require("path");
const root = path.resolve(process.argv[2] || "");

// The SAUCE writer stamps today's date; pin it so the output is reproducible.
const RealDate = Date;
global.Date = class extends RealDate {
    constructor(...args) { if (args.length) super(...args); else super(2026, 0, 2); }
};

const {Ansi, encode_as_ansi} = require(path.join(root, "app", "libtextmode", "ansi.js"));
const dir = path.join(__dirname, "..", "libtextmode", "tests", "corpus");

// Metadata options applied before encoding (also read by the Rust test).
// Format: key=value lines; "\n" in a value is a line break.
const OPTS = {
    syn_colours_16: {title: "My Title", author: "An Author", group: "A Group", ice: "1", ninepx: "1",
        comments: "first line\\nthis second comment line is deliberately longer than sixty-four characters so that it wraps"},
    syn_bold_blink: {c64_background: "6"},
    syn_true_colour: {comments: "  padded  \\n\\n   \\nlast"},
    syn_wrap_exact_80: {ice: "1", font: "IBM VGA"},
};
for (const [name, opts] of Object.entries(OPTS)) {
    fs.writeFileSync(path.join(dir, `${name}.opts`), Object.entries(opts).map(([k, v]) => `${k}=${v}`).join("\n") + "\n");
}

function applyOpts(doc, opts) {
    if (opts.title !== undefined) doc.title = opts.title;
    if (opts.author !== undefined) doc.author = opts.author;
    if (opts.group !== undefined) doc.group = opts.group;
    if (opts.comments !== undefined) doc.comments = opts.comments.replace(/\\n/g, "\n");
    if (opts.ice !== undefined) doc.ice_colors = opts.ice === "1";
    if (opts.ninepx !== undefined) doc.use_9px_font = opts.ninepx === "1";
    if (opts.font !== undefined) doc.font_name = opts.font;
    if (opts.c64_background !== undefined) doc.c64_background = Number(opts.c64_background);
}

function fnv1a64(bytes) {
    let h = 0xcbf29ce484222325n;
    for (const b of bytes) { h ^= BigInt(b); h = (h * 0x100000001b3n) & 0xffffffffffffffffn; }
    return h.toString(16).padStart(16, "0");
}

const variants = {
    def: (doc) => encode_as_ansi(doc, false),
    nosauce: (doc) => encode_as_ansi(doc, true),
    utf8: (doc) => encode_as_ansi(doc, false, {utf8: true}),
    noext: (doc) => { doc.extended_colors = false; return encode_as_ansi(doc, false); },
};

let files = 0, errors = 0;
for (const f of fs.readdirSync(dir).filter((n) => n.endsWith(".ans"))) {
    const base = f.slice(0, -4);
    const bytes = fs.readFileSync(path.join(dir, f));
    const colsFile = path.join(dir, `${base}.cols`);
    const columns = fs.existsSync(colsFile) ? Number(fs.readFileSync(colsFile, "utf8")) : undefined;
    for (const [variant, run] of Object.entries(variants)) {
        const doc = new Ansi(bytes, columns);
        if (OPTS[base]) applyOpts(doc, OPTS[base]);
        const prefix = path.join(dir, `${base}.enc_${variant}`);
        for (const ext of [".hash", ".bin", ".error"]) fs.rmSync(prefix + ext, {force: true});
        try {
            const r = run(doc);
            const out = Buffer.from(r.buffer, r.byteOffset, r.byteLength);
            fs.writeFileSync(`${prefix}.hash`, `${out.length} ${fnv1a64(out)}\n`);
            if (out.length <= 32768) fs.writeFileSync(`${prefix}.bin`, out);
            files++;
        } catch (e) {
            fs.writeFileSync(`${prefix}.error`, String(e.message) + "\n");
            errors++;
        }
    }
}
console.log(`wrote ${files} encoder outputs (${errors} variants where the JS encoder threw)`);
