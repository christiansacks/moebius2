// Replays random editing sessions through the real legacy editor code and records the whole
// canvas after every operation. Usage: node tools/gen_editor_oracle.js <cs-moebius dir> <out dir>
const fs = require("fs");
const path = require("path");
const {load} = require("./legacy_editor.js");
const [root, out] = [process.argv[2], process.argv[3]];
const {doc, brushes, toolbar, tools, mouse, palette, cursor, ui_state, dom_state} = load(root);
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
        const b = r() < 0.45 ? {code: 32, fg: 7, bg: 0} : {code: CODES[ri(CODES.length)], fg: ri(16), bg: ri(16)};
        if (ext && r() < 0.3) b.fg_rgb = {r: ri(256), g: ri(256), b: ri(256)};
        if (ext && r() < 0.2) { b.bg_idx = 16 + ri(240); }
        return b;
    });
    await doc.new_document({columns, rows, data});
    const extended0 = !!doc.extended_colors;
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
    let layered = false, structural = false;
    for (let i = 0; i < n; i++) {
        const k = ops.length && ops[ops.length - 1][0] === "structural" && r() < 0.6 ? (r() < 0.6 ? 1 : 2) : ri(36);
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
        else if (k >= 27 && k <= 29) {
            const a = ri(columns), b = ri(columns), c = ri(rows), d = ri(rows);
            const [sx, dx] = [Math.min(a, b), Math.max(a, b)], [sy, dy] = [Math.min(c, d), Math.max(c, d)];
            const m = ri(3);
            if (m === 0) op = ["erase", sx, sy, dx, dy];
            else if (m === 1) op = ["fill_rect", sx, sy, dx, dy, ri(16)];
            else op = ["place_copy", sx, sy, dx, dy, ri(columns + 2) - 1, ri(rows + 2) - 1, r() < 0.4, r() < 0.3];
        }
        else if (k === 30 || k === 31) {
            const kind = ["left", "right", "center"][ri(3)];
            op = ["justify", kind, ri(rows)];
        }
        else if (k === 32) op = ["erase_part", ["line", "to_start_of_line", "to_end_of_line", "column", "to_start_of_column", "to_end_of_column"][ri(6)], ri(columns), ri(rows)];
        else if (k >= 33 && !layered) op = ["structural", ["insert_row", "delete_row", "insert_column", "delete_column", "scroll_up", "scroll_down", "scroll_left", "scroll_right"][ri(8)], ri(8) < 4 ? ri(rows) : ri(columns)];
        else if (k >= 20 && k < 27) {
            const tool = SHAPES[ri(SHAPES.length)];
            const p = () => { const x = ri(columns + 2) - 1, y = ri(rows + 2) - 1; return [x, y, y * 2 + ri(2)]; };
            const inside = () => { const x = ri(columns), y = ri(rows); return [x, y, y * 2 + ri(2)]; };
            op = ["shape", tool, ...(tool === "fill" ? inside() : p()), ...(tool === "fill" ? [0, 0, 0] : p()), r() < 0.6, r() < 0.2];
        }
        else if (k >= 33) op = ["start_undo"];
        else if (k === 6 && !layered && !structural && r() < 0.5) { op = ["add_layer"]; layered = true; }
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
        const own_chunk = ["start_undo", "undo", "redo", "brush_size", "custom_index", "mirror", "add_layer", "palette", "mode", "colorize_sides", "shape", "erase", "fill_rect", "justify", "erase_part", "structural"].includes(op[0]) || (op[0] === "place_copy" && !op[8]);
        const buf = doc.undo_history.undo_buffer;
        if (!own_chunk && (buf.length === 0 || buf[buf.length - 1].type !== 0)) { ops.push(["start_undo"]); doc.start_undo(); grids.push(grid()); }
        if (op[0] === "structural") structural = true;
        ops.push(op);
        const [name, ...a] = op;
        const u = (v) => v === null ? undefined : v;
        switch (name) {
            case "palette":
                palette.fg = a[0]; palette.bg = a[1];
                if (a[2]) palette.set_truecolor_fg(a[2].r, a[2].g, a[2].b); else if (a[4] !== null) palette.set_extended_fg(a[4]);
                if (a[3]) palette.set_truecolor_bg(a[3].r, a[3].g, a[3].b); else if (a[5] !== null) palette.set_extended_bg(a[5]);
                break;
            case "mode": toolbar.mode = a[0]; break;
            case "colorize_sides": toolbar.colorize_fg = a[0]; toolbar.colorize_bg = a[1]; break;
            case "shape": {
                tools.start(SHAPE_MODE[a[0]]);
                const ev = (px, py, shift) => ({clientX: px, clientY: py, button: a[7] ? 0 : 2, shiftKey: shift, ctrlKey: false, altKey: false});
                mouse.mouse_down(ev(a[1] * 8 + 4, a[3] * 8 + 4, a[8]));
                if (a[0] !== "fill") mouse.mouse_up(ev(a[4] * 8 + 4, a[6] * 8 + 4, false));
                break;
            }
            case "erase": doc.erase(a[0], a[1], a[2], a[3]); break;
            case "fill_rect": doc.fill(a[0], a[1], a[2], a[3], a[4]); break;
            case "place_copy": { const blocks = {...doc.get_blocks(a[0], a[1], a[2], a[3]), transparent: a[6]}; doc.place(blocks, a[4], a[5], a[7]); break; }
            case "justify": doc[`${a[0]}_justify_line`] ? doc[`${a[0]}_justify_line`](a[1]) : doc.center_line(a[1]); break;
            case "erase_part": { const [kind, x, y] = a; ({line: () => doc.erase_line(y), to_start_of_line: () => doc.erase_to_start_of_line(x, y), to_end_of_line: () => doc.erase_to_end_of_line(x, y), column: () => doc.erase_column(x), to_start_of_column: () => doc.erase_to_start_of_column(x, y), to_end_of_column: () => doc.erase_to_end_of_column(x, y)})[kind](); break; }
            case "structural": { const [kind, n] = a; const m = {insert_row: () => doc.insert_row(n % rows), delete_row: () => doc.delete_row(n % rows), insert_column: () => doc.insert_column(n % columns), delete_column: () => doc.delete_column(n % columns), scroll_up: () => doc.scroll_canvas_up(), scroll_down: () => doc.scroll_canvas_down(), scroll_left: () => doc.scroll_canvas_left(), scroll_right: () => doc.scroll_canvas_right()}; m[kind](); break; }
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
    palette.fg = 7; palette.bg = 0;
    mouse.end(); mouse.store(0, 0, 0); ui_state.zoom = 1; dom_state.left = 0; dom_state.top = 0;
    tools.emit("start", -1); tools.mode = undefined; cursor.hide(); cursor.start_editing_mode(); cursor.move_to(0, 0);
    return {seed, columns, rows, extended0, initial, ops, grids};
}

(async () => {
    fs.mkdirSync(out, {recursive: true});
    const all = [];
    for (let s = 1; s <= 120; s++) { try { all.push(await scenario(s)); } catch (e) { console.error("seed", s, e.message); throw e; } }
    fs.writeFileSync(path.join(out, "sessions.json"), JSON.stringify(all));
    console.log("wrote", all.length, "sessions");
})().catch((e) => { console.error(e); process.exit(1); });
