// Generates test fixtures from the legacy JavaScript implementation, so the Rust port
// is checked against how Moebius actually behaves today.
//
// Usage: node tools/gen_fixtures.js /path/to/moebius/app/libtextmode
const fs = require("fs");
const path = require("path");
const dir = path.resolve(process.argv[2] || "");
const {cp437_to_unicode, unicode_to_cp437} = require(path.join(dir, "encodings.js"));
const palette = require(path.join(dir, "palette.js"));
const out = path.join(__dirname, "..", "libtextmode", "tests", "fixtures");
fs.mkdirSync(out, {recursive: true});
const hex = (n, w = 4) => n.toString(16).toUpperCase().padStart(w, "0");

// cp437 -> unicode: "<code> <codepoint hex>" for 0..=255
const c2u = [];
for (let c = 0; c < 256; c++) {
    const s = cp437_to_unicode(c);
    if ([...s].length !== 1) throw new Error(`cp437 ${c} maps to more than one code point`);
    c2u.push(`${c} ${hex(s.codePointAt(0))}`);
}
fs.writeFileSync(path.join(out, "cp437_to_unicode.txt"), c2u.join("\n") + "\n");

// unicode -> cp437: only non-zero results over 0..=0xFFFF (everything else must be 0)
const u2c = [];
for (let u = 0; u <= 0xffff; u++) {
    const c = unicode_to_cp437(u);
    if (c !== 0) u2c.push(`${hex(u)} ${c}`);
}
fs.writeFileSync(path.join(out, "unicode_to_cp437.txt"), u2c.join("\n") + "\n");

// palettes: "<r> <g> <b>" per line, in sections separated by "# name"
const lines = [];
const section = (name, list) => { lines.push(`# ${name}`); for (const c of list) lines.push(`${c.r} ${c.g} ${c.b}`); };
section("ega", palette.ega);
section("ega_to_vga", palette.ega.map(palette.convert_ega_to_vga));
section("c64", palette.c64);
section("palette_256", palette.palette_256);
fs.writeFileSync(path.join(out, "palettes.txt"), lines.join("\n") + "\n");
console.log(`wrote fixtures: ${c2u.length} cp437, ${u2c.length} unicode->cp437, ${palette.palette_256.length} palette_256`);
