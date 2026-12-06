// Key press sessions through the real keyboard.js and the tool modules it feeds.
// Usage: node tools/gen_key_oracle.js <cs-moebius dir> <out dir>
const DARWIN = !!process.env.DARWIN;
if (DARWIN) Object.defineProperty(process, "platform", {value: "darwin"});
const fs = require("fs");
const path = require("path");
const {load} = require("./legacy_editor.js");
const [root, out] = [process.argv[2], process.argv[3]];
const {doc, toolbar, tools, mouse, palette, cursor, keyboard, clip_state, ui_state, dom_state, sender_handlers} = load(root);
keyboard.chat_input = {};
keyboard.on("insert", () => { keyboard.overwrite_mode = false; }); // what ui.js does
 // never focused; stops an undefined activeElement counting as the chat box
const ev = (x, y) => ({clientX: x * 8 + 4, clientY: y * 16 + 8, button: 0, shiftKey: false, ctrlKey: false, altKey: false});

function rng(seed) {
    let a = seed >>> 0;
    return () => { a = (a + 0x6D2B79F5) >>> 0; let t = a; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
}
const CODES = [32, 65, 176, 177, 178, 219, 220, 221, 222, 223, 4, 17, 187, 188];
const cell = (b) => !b ? "null" : [b.code, b.fg, b.bg, b.fg_rgb ? `${b.fg_rgb.r}.${b.fg_rgb.g}.${b.fg_rgb.b}` : "-", b.bg_rgb ? `${b.bg_rgb.r}.${b.bg_rgb.g}.${b.bg_rgb.b}` : "-", b.fg_idx ?? "-", b.bg_idx ?? "-"].join("/");
const grid = () => Array.from({length: doc.columns * doc.rows}, (_, i) => cell(doc.at(i % doc.columns, Math.floor(i / doc.columns))));
const clipSnap = (c) => c ? {columns: c.columns, rows: c.rows, transparent: !!c.transparent, underneath: !!c.underneath, is_move: !!c.is_move_operation, data: c.data.map(cell)} : null;
const clone = (x) => x ? JSON.parse(JSON.stringify(x)) : x;

const PRINTABLE = ["a", "Z", "m", "5", " ", "!", "~", "é", "€", "☺", "█", "ñ", "£", "§"];
const ARROWS = ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown"];
const NUMPAD = ["Numpad0", "Numpad1", "Numpad2", "Numpad3", "Numpad4", "Numpad5", "Numpad6", "Numpad7", "Numpad8", "Numpad9", "NumpadAdd", "NumpadDecimal", "NumpadEnter"];

async function scenario(seed) {
    const r = rng(seed);
    const ri = (n) => Math.floor(r() * n);
    const pick = (a) => a[ri(a.length)];
    const columns = 6 + ri(10), rows = 4 + ri(6);
    const data = Array.from({length: columns * rows}, () => ({code: r() < 0.4 ? 32 : pick(CODES), fg: ri(16), bg: ri(16)}));
    await doc.new_document({columns, rows, data});
    doc.undo_history.reset_undos();
    palette.fg = 7; palette.bg = 0;
    tools.emit("start", -1); tools.mode = undefined; tools.previous_mode = undefined;
    cursor.hide(); cursor.start_editing_mode(); cursor.move_to(0, 0);
    cursor.selection = {sx: 0, sy: 0, dx: 0, dy: 0};
    keyboard.insert_mode = false; keyboard.overwrite_mode = false; keyboard.use_numpad = false;
    sender_handlers.use_shift({}, true);
    clip_state.copied = null; clip_state.paste = null;
    toolbar.mode = 0; toolbar.custom_block_index = 176; toolbar.brush_size = 1; toolbar.colorize_fg = toolbar.colorize_bg = true;
    mouse.end(); mouse.store(0, 0, 0); mouse.last = {x: 0, y: 0, half_y: 0};
    ui_state.zoom = 1; dom_state.left = 0; dom_state.top = 0;
    const fkey_sets = Array.from({length: 20}, () => Array.from({length: 12}, () => pick(CODES)));
    toolbar.fkeys = fkey_sets; toolbar.fkey_index = 0;
    const initial = grid();
    tools.start(tools.modes.SELECT);
    let last_grid = initial.join("|");
    const ops = [], steps = [];
    const snap = () => {
        const g = grid(), key = g.join("|");
        const sn = {
            grid: key === last_grid ? null : g,
            cursor: [cursor.mode, cursor.x, cursor.y, cursor.hidden, cursor.selection.sx, cursor.selection.sy, cursor.selection.dx ?? null, cursor.selection.dy ?? null],
            op: cursor.mode === 2 ? clipSnap(cursor.operation_blocks) : null,
            copied: clipSnap(clip_state.copied),
            colors: [palette.fg, palette.bg],
            fkey: [toolbar.fkey_index, toolbar.custom_block_index, toolbar.mode],
            tool: tools.mode ?? null,
            undo: [doc.undo_history.undo_buffer.length, doc.undo_history.redo_buffer.length],
        };
        last_grid = key;
        return sn;
    };
    const sel_ok = () => cursor.selection.dx !== undefined && cursor.selection.dy !== undefined;
    const exec = async (op) => {
        ops.push(op);
        const [name, a, b, c, d, e, f] = op;
        switch (name) {
            case "key": {
                const event = {code: a, key: b, shiftKey: c, ctrlKey: d, altKey: e, metaKey: f, preventDefault() { this.prevented = true; }};
                keyboard.keydown(event);
                for (let i = 0; i < 3; i++) await new Promise((res) => setImmediate(res));
                if (clip_state.copied) clip_state.paste = clone(clip_state.copied);
                break;
            }
            case "numpad": keyboard.use_numpad = a; break;
            case "use_shift": sender_handlers.use_shift({}, a); break;
            case "tool": tools.start(a); break;
            case "click": mouse.mouse_down(ev(a, b)); mouse.mouse_up(ev(a, b)); break;
            case "insert_mode": keyboard.insert_mode = a; break;
            case "overwrite_mode": keyboard.overwrite_mode = a; break;
        }
        const sn = snap();
        steps.push(sn);
    };
    const key = (code, k, shift = false, ctrl = false, alt = false, meta = false) => ["key", code, k, shift, ctrl, alt, meta];
    const n = 40 + ri(50);
    for (let i = 0; i < n; i++) {
        const k = ri(100);
        let op;
        if (k < 22) { const ch = pick(PRINTABLE); op = key("Key" + ch.toUpperCase(), ch, r() < 0.1); }
        else if (k < 40) op = key(pick(ARROWS), pick(ARROWS), r() < 0.35);
        else if (k < 45) op = key("Tab", "Tab", r() < 0.4);
        else if (k < 49) op = key(pick(["Enter", "Backspace", "Delete", "Escape"]), "x");
        else if (k < 56) { const n = 1 + ri(12); op = key("F" + n, "F" + n); }
        else if (k < 60) op = key(pick(NUMPAD), "x");
        else if (k < 64) op = key("Digit" + ri(8), "0", false, true);
        else if (k < 68) op = key("Digit" + ri(8), "0", false, false, true);
        else if (k < 72) { const n = 1 + ri(10); op = key("F" + n, "F" + n, r() < 0.5, false, true); }
        else if (k < 75) op = key(pick(["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"]), "x", r() < 0.3, false, true);
        else if (k < 85) {
            const m = pick(["c", "x", "v", "z", "y", "a", "C", "V", "Z", "Y", "A", "X", "q"]);
            if ((m.toLowerCase() === "x" || m.toLowerCase() === "c") && !sel_ok()) op = key("ArrowDown", "x");
            else op = key("Key" + m.toUpperCase(), m, r() < 0.2, true);
        }
        else if (k < 87) op = key(pick(["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "KeyA", "Digit1", "Tab"]), pick(["a", "x"]), r() < 0.5, false, false, true);
        else if (k < 88 && r() < 0.5) op = key("Insert", "Insert");
        else if (k < 88) op = key(pick(["KeyA", "ArrowUp", "Digit2", "KeyC"]), "a", false, true, true, false);
        else if (k < 90) op = ["numpad", r() < 0.5];
        else if (k < 91) op = ["use_shift", r() < 0.5];
        else if (k < 93) op = ["tool", pick([tools.modes.SELECT, tools.modes.SELECT, tools.modes.BRUSH, tools.modes.LINE, tools.modes.FONT])];
        else if (k < 97) op = ["click", ri(columns), ri(rows)];
        else op = [pick(["insert_mode", "overwrite_mode"]), r() < 0.5];
        await exec(op);
    }
    return {seed, columns, rows, initial, fkey_sets, ops, steps};
}

(async () => {
    fs.mkdirSync(out, {recursive: true});
    const all = [];
    for (let s = 1; s <= 120; s++) { try { all.push(await scenario(s)); } catch (e) { console.error("seed", s, e.stack.split("\n").slice(0, 5).join("\n")); throw e; } }
    fs.writeFileSync(path.join(out, DARWIN ? "key_sessions_darwin.json" : "key_sessions.json"), JSON.stringify(all));
    console.log("wrote", all.length, "sessions");
})().catch(() => process.exit(1));
