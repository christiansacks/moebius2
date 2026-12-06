// Pointer-driven sessions through the real mouse.js and the Brush, Shifter, Sample, shape and
// Fill tools. Usage: node tools/gen_stroke_oracle.js <cs-moebius dir> <out dir>
const fs = require("fs");
const path = require("path");
const {load} = require("./legacy_editor.js");
const [root, out] = [process.argv[2], process.argv[3]];
const {doc, toolbar, tools, mouse, palette, keyboard, ui_state, dom_state, listeners, cursor, overlays} = load(root);

function rng(seed) {
    let a = seed >>> 0;
    return () => { a = (a + 0x6D2B79F5) >>> 0; let t = a; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
}
const CODES = [32, 0, 255, 65, 176, 177, 178, 219, 220, 221, 222, 223, 4, 17, 221, 222, 219, 220, 223];
const cell = (b) => !b ? "null" : [b.code, b.fg, b.bg, b.fg_rgb ? `${b.fg_rgb.r}.${b.fg_rgb.g}.${b.fg_rgb.b}` : "-", b.bg_rgb ? `${b.bg_rgb.r}.${b.bg_rgb.g}.${b.bg_rgb.b}` : "-", b.fg_idx ?? "-", b.bg_idx ?? "-"].join("/");
const grid = () => Array.from({length: doc.columns * doc.rows}, (_, i) => cell(doc.at(i % doc.columns, Math.floor(i / doc.columns))));
const col = () => { const c = palette.draw_colors(); return [c.fg, c.bg, c.fg_rgb ? `${c.fg_rgb.r}.${c.fg_rgb.g}.${c.fg_rgb.b}` : "-", c.bg_rgb ? `${c.bg_rgb.r}.${c.bg_rgb.g}.${c.bg_rgb.b}` : "-", c.fg_idx ?? "-", c.bg_idx ?? "-"].join("/"); };
const SHAPES = () => [tools.modes.LINE, tools.modes.RECTANGLE_OUTLINE, tools.modes.RECTANGLE_FILLED, tools.modes.ELLIPSE_OUTLINE, tools.modes.ELLIPSE_FILLED];
// What the active shape tool is previewing, in cells (half rows in half-block mode), sorted.
const preview = () => {
    const o = overlays.current;
    if (!SHAPES().includes(tools.mode) || !mouse.started || !o || o.destroyed) return null;
    const unit = o.half ? 8 : 16;
    const rects = o.rects.map(([x, y, w, h]) => {
        const x0 = Math.min(x, x + w), w0 = Math.abs(w);
        return [Math.round(x0 / 8), Math.floor((y + unit / 2) / unit), Math.round(w0 / 8), Math.round(h / unit)];
    }).filter((q) => q[2] > 0 && q[3] > 0).map((q) => q.join(",")).sort();
    return rects.length ? {color: o.col, rects} : null;
};
const snap = () => ({
    overlay: preview(),
    grid: grid(), colors: col(), tool: tools.mode ?? null, mode: toolbar.mode, custom: toolbar.custom_block_index,
    mouse: [mouse.x, mouse.y, mouse.half_y, mouse.started, mouse.drawing, mouse.button],
    cursor: [cursor.mode, cursor.x, cursor.y, cursor.hidden],
    undo: doc.undo_history.undo_buffer.length, redo: doc.undo_history.redo_buffer.length,
});

async function scenario(seed) {
    const r = rng(seed);
    const ri = (n) => Math.floor(r() * n);
    const columns = 6 + ri(12), rows = 3 + ri(7);
    const ext = r() < 0.3;
    const data = Array.from({length: columns * rows}, () => {
        const b = r() < 0.3 ? {code: 32, fg: 7, bg: 0} : {code: CODES[ri(CODES.length)], fg: ri(16), bg: ri(16)};
        if (ext && r() < 0.3) b.fg_rgb = {r: ri(256), g: ri(256), b: ri(256)};
        if (ext && r() < 0.2) b.bg_idx = 16 + ri(240);
        return b;
    });
    await doc.new_document({columns, rows, data});
    doc.undo_history.reset_undos();
    const extended0 = !!doc.extended_colors;
    const initial = grid();
    palette.fg = 7; palette.bg = 0;
    tools.emit("start", -1); tools.mode = undefined; tools.previous_mode = undefined;
    cursor_reset();
    toolbar.mode = 0; toolbar.custom_block_index = 176; toolbar.brush_size = 1; toolbar.colorize_fg = toolbar.colorize_bg = true;
    mouse.end(); mouse.store(0, 0, 0); mouse.last = {x: 0, y: 0, half_y: 0};
    ui_state.zoom = 1; dom_state.left = 0; dom_state.top = 0;
    const fkeys = Array.from({length: 12}, () => CODES[ri(CODES.length)]);
    toolbar.fkeys = [fkeys];
    let zoom = 1, left = 0, top = 0;
    const ops = [], steps = [];
    let last_grid = initial.join("|");
    const press = (type, ev) => { if (type === "down") mouse.mouse_down(ev); else if (type === "move") mouse.mouse_move(ev); else mouse.mouse_up(ev); };
    const px = (cx, sx, cy, sy) => ({clientX: left + (cx * 8 + sx) * zoom, clientY: top + (cy * 16 + sy) * zoom});
    let cx = ri(columns), cy = ri(rows);
    const exec = (op) => {
        ops.push(op);
        const [name, ...a] = op;
        switch (name) {
            case "tool": tools.start(a[0]); break;
            case "mode": toolbar.mode = a[0]; break;
            case "brush_size": toolbar.brush_size = a[0]; break;
            case "custom_index": toolbar.custom_block_index = a[0]; break;
            case "colorize": toolbar.colorize_fg = a[0]; toolbar.colorize_bg = a[1]; break;
            case "palette":
                palette.fg = a[0]; palette.bg = a[1];
                if (a[2] !== null) palette.set_extended_fg(a[2]);
                if (a[3] !== null) palette.set_truecolor_bg(a[3].r, a[3].g, a[3].b);
                break;
            case "view": zoom = a[0]; left = a[1]; top = a[2]; ui_state.zoom = zoom; dom_state.left = left; dom_state.top = top; break;
            case "down": case "move": case "up": {
                const [pcx, sx, pcy, sy, button, shift, ctrl, alt] = a;
                const ev = {...px(pcx, sx, pcy, sy), button: button ?? 0, shiftKey: !!shift, ctrlKey: !!ctrl, altKey: !!alt};
                press(name, ev);
                break;
            }
            case "escape": keyboard.emit("escape"); break;
            case "tab": for (const fn of listeners[a[0] ? "keydown" : "keyup"] || []) fn({code: "Tab"}); break;
            case "fkey": keyboard.emit("f_key", a[0]); break;
            case "undo": doc.undo(); break;
            case "redo": doc.redo(); break;
        }
        const sn = snap(); const key = sn.grid.join("|"); if (key === last_grid) sn.grid = null; else last_grid = key; steps.push(sn);
    };
    // Prologue: a plain Brush click, so the brush's remembered last point is the same in both
    // implementations regardless of the previous session.
    exec(["tool", tools.modes.BRUSH]);
    exec(["down", 0, 4, 0, 8, 0, false, false, false]);
    exec(["up", 0, 4, 0, 8]);
    const TOOLS = [tools.modes.BRUSH, tools.modes.BRUSH, tools.modes.BRUSH, tools.modes.SHIFTER, tools.modes.SHIFTER, tools.modes.SHIFTER, tools.modes.SAMPLE, tools.modes.LINE, tools.modes.RECTANGLE_OUTLINE, tools.modes.RECTANGLE_FILLED, tools.modes.ELLIPSE_OUTLINE, tools.modes.ELLIPSE_FILLED, tools.modes.FILL, tools.modes.SELECT];
    const n = 40 + ri(60);
    for (let i = 0; i < n; i++) {
        const k = ri(100);
        // wander the pointer, with the occasional jump
        if (r() < 0.2) { cx = ri(columns); cy = ri(rows); } else { cx = Math.max(0, Math.min(columns - 1, cx + ri(3) - 1)); cy = Math.max(0, Math.min(rows - 1, cy + ri(3) - 1)); }
        const wide = r() < 0.08;
        const pcx = wide ? ri(columns + 4) - 2 : cx, pcy = wide ? ri(rows + 4) - 2 : cy;
        const pos = [pcx, ri(8), pcy, ri(16)];
        if (k < 6) { if (!mouse.started && !mouse.drawing) exec(["tool", TOOLS[ri(TOOLS.length)]]); }
        else if (k < 9) exec(["mode", ri(6)]);
        else if (k < 11) exec(["brush_size", 1 + ri(3)]);
        else if (k < 12) exec(["custom_index", CODES[ri(CODES.length)]]);
        else if (k < 13) exec(["colorize", r() < 0.7, r() < 0.7]);
        else if (k < 16) exec(["palette", ri(16), ri(16), ext && r() < 0.3 ? 16 + ri(240) : null, ext && r() < 0.3 ? {r: ri(256), g: ri(256), b: ri(256)} : null]);
        else if (k < 18) exec(["view", [1, 2, 0.5, 1.5][ri(4)], [0, 10, -20, 33][ri(4)], [0, 7, -9, 40][ri(4)]]);
        else if (k < 32) {
            let p = pos;
            if (tools.mode === tools.modes.SHIFTER || tools.mode === tools.modes.SAMPLE) p = [cx, ri(8), cy, ri(16)];
            // keep a click on the canvas for the Shifter (the legacy tool does not check)
            exec(["down", ...p, [0, 0, 0, 2, 1][ri(5)], r() < 0.2, r() < 0.1, r() < 0.1]);
        }
        else if (k < 70) exec(["move", ...pos, 0, r() < 0.15]);
        else if (k < 84) exec(["up", ...pos, 0, r() < 0.1]);
        else if (k < 86) exec(["escape"]);
        else if (k < 91) exec(["tab", r() < 0.6]);
        else if (k < 93) exec(["fkey", ri(12)]);
        else if (k < 97 && !mouse.drawing) exec(["undo"]);
        else if (!mouse.drawing) exec(["redo"]);
    }
    // release any stroke so the next scenario starts clean
    return {seed, columns, rows, extended0, fkeys, initial, ops, steps};
}
function cursor_reset() { cursor.hide(); cursor.start_editing_mode(); cursor.move_to(0, 0); cursor.selection = {sx: 0, sy: 0, dx: 0, dy: 0}; keyboard.insert_mode = false; keyboard.overwrite_mode = false; }

(async () => {
    fs.mkdirSync(out, {recursive: true});
    const all = [];
    for (let s = 1; s <= 120; s++) { try { all.push(await scenario(s)); } catch (e) { console.error("seed", s, e.stack.split("\n").slice(0, 5).join("\n")); throw e; } }
    fs.writeFileSync(path.join(out, "stroke_sessions.json"), JSON.stringify(all));
    console.log("wrote", all.length, "sessions");
})().catch(() => process.exit(1));
