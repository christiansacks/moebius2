// Replays random editing sessions through the real legacy editor code and records the whole
// canvas after every operation. Usage: node tools/gen_editor_oracle.js <cs-moebius dir> <out dir>
const fs = require("fs");
const path = require("path");
const {load} = require("./legacy_editor.js");
const [root, out] = [process.argv[2], process.argv[3]];
const {doc, brushes, toolbar, tools, mouse, palette} = load(root);
const SHAPES = ["line", "rect_filled", "rect_outline", "ellipse_filled", "ellipse_outline", "fill"];
const SHAPE_MODE = {line: tools.modes.LINE, rect_filled: tools.modes.RECTANGLE_FILLED, rect_outline: tools.modes.RECTANGLE_OUTLINE, ellipse_filled: tools.modes.ELLIPSE_FILLED, ellipse_outline: tools.modes.ELLIPSE_OUTLINE, fill: tools.modes.FILL};

function rng(seed) {
    let a = seed >>> 0;
    return () => { a = (a + 0x6D2B79F5) >>> 0; let t = a; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
}
const CODES = [32, 0, 255, 65, 176, 177, 178, 219, 220, 221, 222, 223, 4, 17];
const cell = (b) => !b ? "null" : [b.code, b.fg, b.bg, b.fg_rgb ? `${b.fg_rgb.r}.${b.fg_rgb.g}.${b.fg_rgb.b}` : "-", b.bg_rgb ? `${b.bg_rgb.r}.${b.bg_rgb.g}.${b.bg_rgb.b}` : "-", b.fg_idx ?? "-", b.bg_idx ?? "-"].join("/");
const grid = () => doc.layers.length > 1
    ? {flat: doc.layers.length, data: doc.layers.map((l) => l.data.map(cell)), top: Array.from({length: doc.columns * doc.rows}, (_, i) => cell(doc.at(i % doc.columns, Math.floor(i / doc.columns))))}
    : {data: [Array.from({length: doc.columns * doc.rows}, (_, i) => cell(doc.at(i % doc.columns, Math.floor(i / doc.columns))))]};

async function scenario(seed) {
    const r = rng(seed);
    const ri = (n) => Math.floor(r() * n);
    const columns = 6 + ri(10), rows = 3 + ri(6);
    const ext = r() < 0.4;
    const data = Array.from({length: columns * rows}, () => {
        const b = {code: CODES[ri(CODES.length)], fg: ri(16), bg: ri(16)};
        if (ext && r() < 0.3) b.fg_rgb = {r: ri(256), g: ri(256), b: ri(256)};
        if (ext && r() < 0.2) { b.bg_idx = 16 + ri(240); }
        return b;
    });
    await doc.new_document({columns, rows, data});
    doc.undo_history.reset_undos();
    const color = () => {
        const c = {col: ri(16), rgb: null, idx: null};
        if (ext && r() < 0.35) c.rgb = {r: ri(4) * 80, g: ri(3) * 100, b: ri(2) * 255};
        else if (ext && r() < 0.3) c.idx = 16 + ri(240);
        return c;
    };
    const pt = () => [ri(columns + 4) - 2, ri(rows + 4) - 2];
    const ops = [], grids = [];
    const initial = grid();
    const n = 8 + ri(18);
    let layered = false;
    for (let i = 0; i < n; i++) {
        const k = ri(27);
        let op;
        if (k === 0) op = ["start_undo"];
        else if (k === 1) op = ["undo"];
        else if (k === 2) op = ["redo"];
        else if (k === 3) op = ["brush_size", 1 + ri(3)];
        else if (k === 4) op = ["custom_index", [176, 177, 178, 219, 65, 221][ri(6)]];
        else if (k === 5) op = ["mirror", r() < 0.5];
        else if (k === 17) { const c = color(), d = color(); op = ["palette", c.col, d.col, c.rgb, d.rgb, c.idx, d.idx]; }
        else if (k === 18) op = ["mode", ri(6)];
        else if (k === 19) op = ["colorize_sides", r() < 0.7, r() < 0.7];
        else if (k >= 20) {
            const tool = SHAPES[ri(SHAPES.length)];
            const p = () => { const x = ri(columns + 2) - 1, y = ri(rows + 2) - 1; return [x, y, y * 2 + ri(2)]; };
            const inside = () => { const x = ri(columns), y = ri(rows); return [x, y, y * 2 + ri(2)]; };
            op = ["shape", tool, ...(tool === "fill" ? inside() : p()), ...(tool === "fill" ? [0, 0, 0] : p()), r() < 0.6, r() < 0.2];
        }
        else if (k === 6 && !layered && r() < 0.5) { op = ["add_layer"]; layered = true; }
        else {
            const [sx, sy] = pt(), [dx, dy] = pt(), c = color(), skip = r() < 0.3;
            const hy = (v) => v * 2 + ri(2);
            const m = ri(11);
            if (m === 0 || m === 1) op = ["half_block_line", sx, hy(sy), dx, hy(dy), c.col, skip, c.rgb, c.idx];
            else if (m === 2) op = ["custom_block_line", sx, sy, dx, dy, c.col, ri(16), skip, c.rgb, c.idx];
            else if (m === 3) op = ["shading_block_line", sx, sy, dx, dy, c.col, ri(16), r() < 0.5, skip, c.rgb, c.idx];
            else if (m === 4) op = ["clear_block_line", sx, sy, dx, dy, skip];
            else if (m === 5) op = ["replace_color_line", sx, sy, dx, dy, c.col, ri(16), skip, c.rgb, c.idx, ext && r() < 0.3 ? {r: ri(4) * 80, g: 0, b: 0} : null, null];
            else if (m === 6) op = ["blink_line", sx, sy, dx, dy, r() < 0.5, skip];
            else if (m === 7) op = ["colorize_line", sx, sy, dx, dy, r() < 0.7 ? c.col : null, r() < 0.5 ? ri(16) : null, skip, c.rgb, null, c.idx, null];
            else op = ["change_data", sx, sy, CODES[ri(CODES.length)], c.col, ri(16), c.rgb, c.idx];
        }
        const drawing = !["start_undo", "undo", "redo", "brush_size", "custom_index", "mirror", "add_layer", "palette", "mode", "colorize_sides", "shape"].includes(op[0]);
        if (drawing && doc.undo_history.undo_buffer.length === 0) { ops.push(["start_undo"]); doc.start_undo(); grids.push(grid()); }
        ops.push(op);
        const [name, ...a] = op;
        const u = (v) => v === null ? undefined : v;
        switch (name) {
            case "palette": Object.assign(palette, {fg: a[0], bg: a[1], fg_rgb: u(a[2]), bg_rgb: u(a[3]), fg_idx: u(a[4]), bg_idx: u(a[5])}); break;
            case "mode": toolbar.mode = a[0]; break;
            case "colorize_sides": toolbar.colorize_fg = a[0]; toolbar.colorize_bg = a[1]; break;
            case "shape": {
                tools.emit("start", SHAPE_MODE[a[0]]);
                const button = a[7] ? 0 : 2;
                mouse.start = {x: a[1], y: a[2], half_y: a[3]};
                mouse.emit("down", a[1], a[2], a[3], true, button, a[8]);
                if (a[0] !== "fill") mouse.emit("up", a[4], a[5], a[6], button);
                break;
            }
            case "start_undo": doc.start_undo(); break;
            case "undo": doc.undo(); break;
            case "redo": doc.redo(); break;
            case "brush_size": toolbar.brush_size = a[0]; break;
            case "custom_index": toolbar.custom_block_index = a[0]; break;
            case "mirror": doc.mirror_mode = a[0]; break;
            case "add_layer": doc.add_layer(); break;
            case "half_block_line": brushes.half_block_line(a[0], a[1], a[2], a[3], a[4], a[5], u(a[6]), u(a[7])); break;
            case "custom_block_line": brushes.custom_block_line(a[0], a[1], a[2], a[3], a[4], a[5], a[6], {fg_rgb: u(a[7]), fg_idx: u(a[8])}); break;
            case "shading_block_line": brushes.shading_block_line(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], {fg_rgb: u(a[8]), fg_idx: u(a[9])}); break;
            case "clear_block_line": brushes.clear_block_line(a[0], a[1], a[2], a[3], a[4]); break;
            case "replace_color_line": brushes.replace_color_line(a[0], a[1], a[2], a[3], a[4], a[5], a[6], u(a[7]), u(a[8]), u(a[9]), u(a[10])); break;
            case "blink_line": brushes.blink_line(a[0], a[1], a[2], a[3], a[4], a[5]); break;
            case "colorize_line": brushes.colorize_line(a[0], a[1], a[2], a[3], u(a[4]), u(a[5]), a[6], u(a[7]), u(a[8]), u(a[9]), u(a[10])); break;
            case "change_data": doc.change_data(a[0], a[1], a[2], a[3], a[4], undefined, undefined, true, {fg_rgb: u(a[5]), fg_idx: u(a[6])}); break;
        }
        grids.push(grid());
    }
    // reset shared state
    toolbar.brush_size = 1; toolbar.custom_block_index = 176; toolbar.mode = 0; toolbar.colorize_fg = toolbar.colorize_bg = true; doc.mirror_mode = false;
    Object.assign(palette, {fg: 7, bg: 0, fg_rgb: undefined, bg_rgb: undefined, fg_idx: undefined, bg_idx: undefined});
    return {seed, columns, rows, initial, ops, grids};
}

(async () => {
    fs.mkdirSync(out, {recursive: true});
    const all = [];
    for (let s = 1; s <= 120; s++) { try { all.push(await scenario(s)); } catch (e) { console.error("seed", s, e.message); throw e; } }
    fs.writeFileSync(path.join(out, "sessions.json"), JSON.stringify(all));
    console.log("wrote", all.length, "sessions");
})().catch((e) => { console.error(e); process.exit(1); });
