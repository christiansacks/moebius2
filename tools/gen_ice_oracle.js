// Pins "Remove iCE Colors": every (code, fg, bg) combination run through the legacy conversion.
// Usage: node tools/gen_ice_oracle.js /path/to/moebius
const fs = require("fs");
const path = require("path");
const root = path.resolve(process.argv[2] || "");
const {remove_ice_colors} = require(path.join(root, "app", "libtextmode", "libtextmode.js"));
const data = [];
for (let code = 0; code < 256; code++) for (let fg = 0; fg < 16; fg++) for (let bg = 0; bg < 16; bg++) data.push({code, fg, bg});
const out = remove_ice_colors({columns: 256, rows: 256, data, palette: undefined, font_name: "IBM VGA", use_9px_font: false, ice_colors: true});
let h = 0xcbf29ce484222325n;
for (const b of out.data) for (const v of [b.code, b.fg, b.bg]) { h ^= BigInt(v); h = (h * 0x100000001b3n) & 0xffffffffffffffffn; }
fs.writeFileSync(path.join(__dirname, "..", "libtextmode", "tests", "fixtures", "remove_ice.hash"), h.toString(16).padStart(16, "0") + "\n");
console.log(h.toString(16), out.ice_colors);
