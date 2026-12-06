// Builds the ANSI parser corpus and captures what the legacy JavaScript parser produces
// for each file, so the Rust port can be compared cell by cell.
//
// Usage: node tools/gen_ansi_oracle.js /path/to/moebius
//   (the directory containing app/libtextmode and build/ans)
const fs = require("fs");
const path = require("path");
const root = path.resolve(process.argv[2] || "");
const {Ansi} = require(path.join(root, "app", "libtextmode", "ansi.js"));
const palette = require(path.join(root, "app", "libtextmode", "palette.js"));
const out = path.join(__dirname, "..", "libtextmode", "tests", "corpus");
fs.rmSync(out, {recursive: true, force: true});
fs.mkdirSync(out, {recursive: true});

const E = "\x1b[";
const files = {}; // name -> {bytes, columns}

// Real files shipped with the app.
for (const f of fs.readdirSync(path.join(root, "build", "ans")).filter((n) => n.endsWith(".ans"))) {
    files[`real_${f.replace(/[^A-Za-z0-9_.-]/g, "_")}`] = {bytes: fs.readFileSync(path.join(root, "build", "ans", f))};
}

const lat = (s) => Buffer.from(s, "latin1");
const row = (n, ch = "X") => ch.repeat(n);

function sauce({columns, rows, content, title = "T", datatype = 1, filetype = 1}) {
    const rec = Buffer.alloc(128, 0);
    const put = (off, s, len) => { rec.fill(32, off, off + len); lat(s).copy(rec, off, 0, Math.min(len, s.length)); };
    put(0, "SAUCE00", 7); put(7, title, 35); put(42, "me", 20); put(62, "grp", 20); put(82, "20260101", 8);
    rec.writeUInt32LE(content.length, 90);
    rec[94] = datatype; rec[95] = filetype;
    rec.writeUInt16LE(columns, 96); rec.writeUInt16LE(rows, 98);
    rec[104] = 0; rec[105] = 0;
    rec.fill(0, 106, 128); lat("IBM VGA").copy(rec, 106);
    return Buffer.concat([content, Buffer.from([0x1a]), rec]);
}

// Synthetic edge cases.
const syn = {
    plain: lat("Hello\r\nWorld\n!"),
    colours_16: lat(`${E}31mR${E}32mG${E}33mY${E}34mB${E}35mM${E}36mC${E}37mW${E}41mx${E}42my${E}0mz`),
    bold_blink: lat(`${E}1;31mA${E}5;42mB${E}22mC${E}21mD${E}0mE${E}1mF${E}mG`),
    inverse: lat(`${E}7mA${E}1;7;31;44mB${E}5;7mC${E}27mD`),
    colour_256: lat(`${E}38;5;196mX${E}48;5;21mY${E}38;5;250;48;5;16mZ${E}0m!${E}38;5;300mQ`),
    colour_256_colon: lat(`${E}38:5:196mX${E}48:5:21mY${E}38:2:10:20:30mZ`),
    true_colour: lat(`${E}38;2;10;20;30mX${E}48;2;200;100;50mY${E}0mZ${E}38;2;1;2;3;48;2;4;5;6mW`),
    true_colour_t: lat(`${E}0;10;20;30tX${E}1;40;50;60tY`),
    bold_clears_extended: lat(`${E}38;5;100mA${E}1mB${E}38;2;9;9;9mC${E}1mD`),
    sgr_truncated_extended: lat(`${E}38;5mA${E}38;2;1;2mB${E}38mC`),
    empty_params_quirk: lat(`${E};31mA${E};;mB${E}1;;31mC`),
    cursor_moves: lat(`AAAAAA${E}3DBB${E}2CCC${E}1AD${E}2BE${E}10;20HF${E}HG${E}5;1HH${E}3;4fI`),
    cursor_clamps: lat(`${E}50DA${E}200CB${E}9AC${E}99BD`),
    save_restore: lat(`AB${E}sCDEF${E}uXY${E}u${E}s!`),
    ignored_sequences: lat(`A${E}2JB${E}KC${E}?25lD${E}0KE${E}1;2;3zF${E}99xG`),
    esc_oddities: lat(`A\x1bB\x1b\x1bC${E}\x1b[mD`),
    controls_in_text: lat("A\tB\x07C\x00D\x1fE\x7fF"),
    wrap_exact_80: lat(row(80) + row(80) + "end"),
    wrap_exact_80_crlf: lat(row(80) + "\r\n" + row(80) + "\r\n" + "end"),
    wrap_81: lat(row(81)),
    two_rows_autowrap: lat(row(160, "ab")),
    many_rows: lat(Array.from({length: 1300}, (_, i) => `r${i}`).join("\n")),
    cursor_jump_down: lat(`A${E}40;1HB${E}60;5HC`),
    move_zero: lat(`ABC${E}0;0HD${E}1;0HE`),
    wide_132_crlf: lat((row(132) + "\r\n").repeat(5)),
    wide_132_mixed: lat(`${E}31m${row(132)}${E}0m\r\n${row(100)}\r\n${row(132)}\r\n`),
    narrow_79_crlf: lat((row(79) + "\r\n").repeat(5)),
    narrow_60_crlf: lat((row(60) + "\r\n").repeat(5)),
    narrow_with_cursor_moves: lat(`${E}5C${row(70)}\r\nab\r\n`),
    no_newlines_83500: lat("x".repeat(83500)),
    no_newlines_portrait: lat("y".repeat(80 * 40)),
    no_newlines_160: lat("z".repeat(160 * 10)),
    wide_gt_80_lf_only: lat((row(100) + "\n").repeat(3)),
    sauce_132x6: sauce({columns: 132, rows: 6, content: lat((row(132) + "\r\n").repeat(6))}),
    sauce_80x30_pads_rows: sauce({columns: 80, rows: 30, content: lat("short\r\nfile\r\n")}),
    sauce_80x2_trims_rows: sauce({columns: 80, rows: 2, content: lat("a\r\nb\r\nc\r\nd\r\n")}),
    sauce_zero_dims_detects: sauce({columns: 0, rows: 0, content: lat((row(90) + "\r\n").repeat(3))}),
    sauce_trailing_crlf_hides_record: Buffer.concat([sauce({columns: 40, rows: 3, content: lat("abc\r\n")}), lat("\r\n")]),
    c64_font: (() => { const b = sauce({columns: 40, rows: 2, content: lat("hello\r\n")}); b.write("C64 PETSCII unshifted", b.length - 128 + 106, "latin1"); return b; })(),
    ice_and_extended_in_sauce: sauce({columns: 80, rows: 3, content: lat(`${E}38;5;200mA\r\n${E}48;2;9;9;9mB\r\n`)}),
};
for (const [name, bytes] of Object.entries(syn)) files[`syn_${name}`] = {bytes};
// Explicit column override (what the file picker's Columns box does).
files["syn_override_132"] = {bytes: lat((row(132) + "\r\n").repeat(3) + "tail"), columns: 132};
files["syn_override_79_on_80"] = {bytes: lat((row(80) + "\r\n").repeat(3)), columns: 79};
files["syn_override_wins_over_sauce"] = {bytes: sauce({columns: 80, rows: 3, content: lat((row(100) + "\r\n").repeat(3))}), columns: 100};

const cell = (b) => {
    if (!b) return "?";
    let s = `${b.code},${b.fg},${b.bg}`;
    if (b.fg_rgb) s += `,F${b.fg_rgb.r}.${b.fg_rgb.g}.${b.fg_rgb.b}`;
    if (b.bg_rgb) s += `,B${b.bg_rgb.r}.${b.bg_rgb.g}.${b.bg_rgb.b}`;
    if (b.fg_idx !== undefined) s += `,f${b.fg_idx}`;
    if (b.bg_idx !== undefined) s += `,b${b.bg_idx}`;
    return s;
};

let count = 0;
for (const [name, {bytes, columns}] of Object.entries(files)) {
    const doc = new Ansi(bytes, columns);
    const lines = [
        `columns ${doc.columns}`,
        `rows ${doc.rows}`,
        `palette ${doc.palette === palette.c64 ? "c64" : "ega"}`,
        `font ${doc.font_name}`,
        `custom ${doc.custom_colors.map((c) => `${c.r}.${c.g}.${c.b}`).join(" ")}`.trimEnd(),
    ];
    for (let y = 0; y < doc.rows; y++) {
        const cells = [];
        for (let x = 0; x < doc.columns; x++) cells.push(cell(doc.data[y * doc.columns + x]));
        lines.push(`row ${y} ${cells.join(" ")}`);
    }
    fs.writeFileSync(path.join(out, `${name}.ans`), bytes);
    fs.writeFileSync(path.join(out, `${name}.expected`), lines.join("\n") + "\n");
    if (columns) fs.writeFileSync(path.join(out, `${name}.cols`), String(columns) + "\n");
    count++;
}
console.log(`wrote ${count} corpus files to ${out}`);
