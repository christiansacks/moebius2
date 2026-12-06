// Font (TheDraw) tool sessions through the real font.js. Usage:
// node tools/gen_font_oracle.js <cs-moebius dir> <out dir>
const fs = require("fs");
const path = require("path");
const {load} = require("./legacy_editor.js");
const [root, out] = [process.argv[2], process.argv[3]];
const {doc, toolbar, tools, mouse, palette, keyboard, ui_state, dom_state, cursor, fontmod} = load(root);

function rng(seed) {
    let a = seed >>> 0;
    return () => { a = (a + 0x6D2B79F5) >>> 0; let t = a; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
}
const CODES = [32, 65, 176, 177, 178, 219, 220, 221, 222, 223, 4, 17, 205, 186];
const cell = (b) => !b ? "null" : [b.code, b.fg, b.bg, b.fg_rgb ? `${b.fg_rgb.r}.${b.fg_rgb.g}.${b.fg_rgb.b}` : "-", b.bg_rgb ? `${b.bg_rgb.r}.${b.bg_rgb.g}.${b.bg_rgb.b}` : "-", b.fg_idx ?? "-", b.bg_idx ?? "-"].join("/");
const grid = () => Array.from({length: doc.columns * doc.rows}, (_, i) => cell(doc.at(i % doc.columns, Math.floor(i / doc.columns))));
const ev = (x, y, button = 0) => ({clientX: x * 8 + 4, clientY: y * 16 + 8, button, shiftKey: false, ctrlKey: false, altKey: false});

function make_font(r, type) {
    const ri = (n) => Math.floor(r() * n);
    const chars = [];
    const height = 2 + ri(4);
    for (let code = 33; code <= 126; code++) {
        if (r() < 0.4) continue;
        const h = r() < 0.2 ? 1 + ri(height) : height;
        const rows = Array.from({length: h}, () => Array.from({length: 1 + ri(5)}, () => ({code: CODES[ri(CODES.length)], fg: ri(16), bg: ri(8)})));
        chars.push([code, rows]);
    }
    return {name: `font${type}`, type, spacing: ri(4), block_size: height, chars};
}
const to_js = (f) => ({...f, chars: new Map(f.chars)});

const POOL = (() => { const r = rng(999); return [0, 1, 2, 0, 1, 2].map((t) => make_font(r, t)); })();

async function scenario(seed) {
    const r = rng(seed);
    const ri = (n) => Math.floor(r() * n);
    const columns = 12 + ri(12), rows = 8 + ri(8);
    await doc.new_document({columns, rows});
    doc.undo_history.reset_undos();
    const initial = grid();
    // The legacy font tool keeps its state at module level: put it in its starting state silently.
    tools.emit("start", -1); tools.mode = undefined; mouse.end(); mouse.store(0, 0, 0); mouse.last = {x: 0, y: 0, half_y: 0};
    tools.start(tools.modes.FONT); mouse.mouse_down(ev(0, 0)); mouse.mouse_up(ev(0, 0));
    fontmod.set_font(null); fontmod.set_colors(7, 0, null, null);
    doc.undo_history.reset_undos();
    palette.fg = 7; palette.bg = 0;
    tools.emit("start", -1); tools.mode = undefined; tools.previous_mode = undefined;
    cursor.hide(); cursor.start_editing_mode(); cursor.move_to(0, 0); cursor.selection = {sx: 0, sy: 0, dx: 0, dy: 0};
    keyboard.insert_mode = false; keyboard.overwrite_mode = false;
    mouse.end(); mouse.store(0, 0, 0); mouse.last = {x: 0, y: 0, half_y: 0};
    ui_state.zoom = 1; dom_state.left = 0; dom_state.top = 0;
    const fonts = POOL;
    let last_grid = initial.join("|");
    const ops = [], steps = [];
    const snap = () => {
        const g = grid(), key = g.join("|");
        const sn = {grid: key === last_grid ? null : g, tool: tools.mode ?? null, font: [fontmod.get_cursor().x, fontmod.get_cursor().y], cursor: [cursor.mode, cursor.x, cursor.y, cursor.hidden], undo: doc.undo_history.undo_buffer.length, redo: doc.undo_history.redo_buffer.length};
        last_grid = key;
        return sn;
    };
    const exec = (op) => {
        ops.push(op);
        const [name, ...a] = op;
        switch (name) {
            case "tool": tools.start(a[0]); break;
            case "font": fontmod.set_font(to_js(fonts[a[0]])); break;
            case "no_font": fontmod.set_font(null); break;
            case "colors": fontmod.set_colors(a[0], a[1], a[2], a[3]); break;
            case "mdown": mouse.mouse_down(ev(a[0], a[1])); break;
            case "mup": mouse.mouse_up(ev(a[0], a[1])); break;
            case "key": keyboard.emit("key_typed", a[0]); break;
            case "backspace": keyboard.emit("backspace"); break;
            case "new_line": keyboard.emit("new_line"); break;
            case "insert_mode": keyboard.insert_mode = a[0]; break;
            case "undo": doc.undo(); break;
            case "redo": doc.redo(); break;
        }
        steps.push(snap());
    };
    const n = 40 + ri(50);
    exec(["tool", tools.modes.FONT]);
    exec(["font", ri(6)]);
    for (let i = 0; i < n; i++) {
        const k = ri(100);
        if (k < 3) exec(["tool", [tools.modes.FONT, tools.modes.FONT, tools.modes.SELECT, tools.modes.BRUSH][ri(4)]]);
        else if (k < 6) exec(["font", ri(6)]);
        else if (k < 7) exec(["no_font"]);
        else if (k < 10) exec(["colors", ri(16), ri(16), r() < 0.2 ? {r: ri(256), g: ri(256), b: ri(256)} : null, r() < 0.2 ? {r: ri(256), g: ri(256), b: ri(256)} : null]);
        else if (k < 22) { const x = ri(columns), y = ri(rows); exec(["mdown", x, y]); exec(["mup", x, y]); }
        else if (k < 72) exec(["key", r() < 0.9 ? 33 + ri(94) : [32, 200, 13, 0][ri(4)]]);
        else if (k < 82) exec(["backspace"]);
        else if (k < 90) exec(["new_line"]);
        else if (k < 92) exec(["insert_mode", r() < 0.5]);
        else if (k < 96) exec(["undo"]);
        else exec(["redo"]);
    }
    return {seed, columns, rows, initial, ops, steps};
}

(async () => {
    fs.mkdirSync(out, {recursive: true});
    const all = [];
    for (let s = 1; s <= 60; s++) { try { all.push(await scenario(s)); } catch (e) { console.error("seed", s, e.stack.split("\n").slice(0, 5).join("\n")); throw e; } }
    fs.writeFileSync(path.join(out, "font_sessions.json"), JSON.stringify({fonts: POOL, sessions: all}));
    console.log("wrote", all.length, "sessions");
})().catch(() => process.exit(1));
