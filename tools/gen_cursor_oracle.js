// Replays random cursor / selection / typing / clipboard sessions through the real legacy
// cursor.js and select.js. Usage: node tools/gen_cursor_oracle.js <cs-moebius dir> <out dir>
const fs = require("fs");
const path = require("path");
const {load} = require("./legacy_editor.js");
const [root, out] = [process.argv[2], process.argv[3]];
const {doc, toolbar, tools, mouse, palette, cursor, keyboard, clip_state, ui_state, dom_state} = load(root);
const ev = (x, y, button = 0, shift = false) => ({clientX: x * 8 + 4, clientY: y * 16 + 8, button, shiftKey: shift, ctrlKey: false, altKey: false});

function rng(seed) {
    let a = seed >>> 0;
    return () => { a = (a + 0x6D2B79F5) >>> 0; let t = a; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
}
const CODES = [32, 0, 255, 65, 176, 177, 178, 219, 220, 221, 222, 223, 4, 17, 187, 188, 183, 184];
const cell = (b) => !b ? "null" : [b.code, b.fg, b.bg, b.fg_rgb ? `${b.fg_rgb.r}.${b.fg_rgb.g}.${b.fg_rgb.b}` : "-", b.bg_rgb ? `${b.bg_rgb.r}.${b.bg_rgb.g}.${b.bg_rgb.b}` : "-", b.fg_idx ?? "-", b.bg_idx ?? "-"].join("/");
const grid = () => Array.from({length: doc.columns * doc.rows}, (_, i) => cell(doc.at(i % doc.columns, Math.floor(i / doc.columns))));
const clipSnap = (c) => c ? {columns: c.columns, rows: c.rows, transparent: !!c.transparent, underneath: !!c.underneath, is_move: !!c.is_move_operation, data: c.data.map(cell)} : null;
const colorSnap = () => { const c = palette.draw_colors(); return [c.fg, c.bg, c.fg_rgb ? `${c.fg_rgb.r}.${c.fg_rgb.g}.${c.fg_rgb.b}` : "-", c.bg_rgb ? `${c.bg_rgb.r}.${c.bg_rgb.g}.${c.bg_rgb.b}` : "-", c.fg_idx ?? "-", c.bg_idx ?? "-"].join("/"); };
const snap = () => ({
    grid: grid(),
    cursor: {mode: cursor.mode, x: cursor.x, y: cursor.y, hidden: cursor.hidden, sel: [cursor.selection.sx, cursor.selection.sy, cursor.selection.dx ?? null, cursor.selection.dy ?? null]},
    op: cursor.mode === 2 ? clipSnap(cursor.operation_blocks) : null,
    copied: clipSnap(clip_state.copied),
    colors: colorSnap(),
    extended: !!doc.extended_colors,
    tool: tools.mode ?? null,
});

async function scenario(seed) {
    const r = rng(seed);
    const ri = (n) => Math.floor(r() * n);
    const columns = 6 + ri(10), rows = 3 + ri(6);
    const ext = r() < 0.3;
    const data = Array.from({length: columns * rows}, () => {
        const b = r() < 0.3 ? {code: 32, fg: 7, bg: 0} : r() < 0.2 ? {code: 32, fg: ri(16), bg: ri(16)} : {code: CODES[ri(CODES.length)], fg: ri(16), bg: ri(16)};
        if (ext && r() < 0.3) b.fg_rgb = {r: ri(256), g: ri(256), b: ri(256)};
        if (ext && r() < 0.2) b.bg_idx = 16 + ri(240);
        return b;
    });
    await doc.new_document({columns, rows, data});
    doc.undo_history.reset_undos();
    palette.fg = 7; palette.bg = 0;
    tools.emit("start", -1); tools.mode = undefined; cursor.hide(); cursor.start_editing_mode(); cursor.move_to(0, 0);
    cursor.selection = {sx: 0, sy: 0, dx: 0, dy: 0};
    keyboard.insert_mode = false; keyboard.overwrite_mode = false;
    clip_state.copied = null; clip_state.paste = null;
    toolbar.mode = 0; toolbar.custom_block_index = 176; toolbar.brush_size = 1; toolbar.colorize_fg = toolbar.colorize_bg = true;
    mouse.end(); mouse.store(0, 0, 0); ui_state.zoom = 1; dom_state.left = 0; dom_state.top = 0;
    const fkeys = Array.from({length: 12}, () => CODES[ri(CODES.length)]);
    toolbar.fkeys = [fkeys];
    const extended0 = !!doc.extended_colors;
    const initial = grid();
    if (r() < 0.8) tools.start(tools.modes.SELECT);
    const start = snap();
    let last_grid = start.grid.join("|");
    const ops = [], steps = [];
    const n = 15 + ri(30);
    const sel_ok = () => cursor.selection.dx !== undefined && cursor.selection.dy !== undefined;
    const MOVES = ["left", "right", "up", "down", "page_up", "page_down", "tab", "reverse_tab", "start_of_row", "end_of_row"];
    const clipRect = () => {
        const a = ri(columns), b = ri(columns), c = ri(rows), d = ri(rows);
        return [Math.min(a, b), Math.min(c, d), Math.max(a, b), Math.max(c, d)];
    };
    const exec = async (op) => {
        // The legacy editor assumes an open undo step before direct edits.
        const buf = doc.undo_history.undo_buffer;
        const top_ok = buf.length && buf[buf.length - 1].type === 0;
        const direct = (op[0] === "cursor" && (op[1] === "stamp" || op[1] === "place") && cursor.operation_blocks && cursor.operation_blocks.is_move_operation)
            || (op[0] === "clipboard" && op[1] === "paste" && false);
        if (direct && !top_ok) { ops.push(["start_undo"]); doc.start_undo(); const sn = snap(); const key = sn.grid.join("|"); if (key === last_grid) sn.grid = null; else last_grid = key; steps.push(sn); }
        ops.push(op);
        const [name, a1, a2, a3, a4] = op;
        switch (name) {
            case "start_undo": doc.start_undo(); break;
            case "move": keyboard.emit(a1); break;
            case "new_line": keyboard.emit("new_line"); break;
            case "key": keyboard.emit("key_typed", a1); break;
            case "fkey": keyboard.emit("f_key", a1); break;
            case "backspace": keyboard.emit("backspace"); break;
            case "delete_key": keyboard.emit("delete_key"); break;
            case "insert_mode": keyboard.insert_mode = a1; break;
            case "overwrite_mode": keyboard.overwrite_mode = a1; break;
            case "shift_move": keyboard.emit("start_selection"); keyboard.emit(a1); break;
            case "tool_select": tools.start(tools.modes.SELECT); break;
            case "tool_other": tools.start(a1); break;
            case "select_all": keyboard.emit("select_all"); break;
            case "mdown": mouse.mouse_down(ev(a1, a2)); break;
            case "mmove": mouse.mouse_move(ev(a1, a2)); break;
            case "mup": mouse.mouse_up(ev(a1, a2)); break;
            case "escape": keyboard.emit("escape"); break;
            case "cursor": {
                const m = a1;
                if (m === "copy_block") cursor.start_operation_mode(false);
                else if (m === "move_block") cursor.start_operation_mode(true);
                else if (m === "transparent" || m === "over" || m === "underneath") cursor[m](a2);
                else cursor[m]();
                break;
            }
            case "clipboard": await cursor[a1](); break;
            case "set_paste": { const b = doc.get_blocks(a1, a2, a3, a4); clip_state.paste = {columns: b.columns, rows: b.rows, data: b.data.map((c) => ({...c}))}; break; }
            case "paste_from_copy": clip_state.paste = JSON.parse(JSON.stringify(clip_state.copied)); break;
            case "line_cmd": cursor[a1](); break;
            case "rowcol": cursor[a1.startsWith("scroll") ? a1 : a1]((a1 === "insert_row" || a1 === "delete_row") ? cursor.y : cursor.x); break;
            case "palette":
                palette.fg = a1; palette.bg = a2;
                if (a3 !== null) palette.set_extended_fg(a3);
                if (a4 !== null) palette.set_truecolor_bg(a4.r, a4.g, a4.b);
                break;
            case "attr": cursor.attribute_under_cursor(); break;
            case "undo_redo": if (a1 === "undo") doc.undo(); else doc.redo(); break;
        }
        const sn = snap(); const key = sn.grid.join("|"); if (key === last_grid) sn.grid = null; else last_grid = key; steps.push(sn);
    };
    for (let i = 0; i < n; i++) {
        const k = ri(60);
        const prep = [];
        let op;
        const mode = cursor.mode;
        if (k < 14) { let m = MOVES[ri(MOVES.length)]; if (m === "end_of_row" && mode === 2 && !sel_ok()) m = "start_of_row"; op = ["move", m]; }
        else if (k < 17) op = ["new_line"];
        else if (k < 25) op = ["key", CODES[ri(CODES.length)]];
        else if (k < 27) op = ["fkey", ri(12)];
        else if (k < 29) op = ["backspace"];
        else if (k < 31) op = ["delete_key"];
        else if (k < 33) op = ["insert_mode", r() < 0.5];
        else if (k < 34) op = ["overwrite_mode", r() < 0.4];
        else if (k < 37) { op = !cursor.hidden ? ["shift_move", MOVES.slice(0, 8)[ri(8)]] : ["tool_select"]; }
        else if (k < 38) op = ["tool_select"];
        else if (k < 39) op = ["tool_other", [tools.modes.BRUSH, tools.modes.SHIFTER, tools.modes.FILL][ri(3)]];
        else if (k < 40) op = ["select_all"];
        else if (k < 46) {
            const kind = ["mdown", "mmove", "mmove", "mup"][ri(4)];
            const wide = r() < 0.25;
            op = [kind, wide ? ri(columns + 4) - 2 : ri(columns), wide ? ri(rows + 4) - 2 : ri(rows)];
        }
        else if (k < 48) op = ["escape"];
        else if (k < 51) {
            const m = ["erase", "fill", "copy_block", "move_block", "rotate", "flip_x", "flip_y", "center", "deselect", "stamp", "place", "transparent", "over", "underneath"][ri(14)];
            const needs_op = ["rotate", "flip_x", "flip_y", "center", "stamp", "place", "transparent", "over", "underneath"].includes(m);
            const needs_sel = ["erase", "fill", "copy_block", "move_block"].includes(m);
            if (needs_op && mode !== 2) {
                if (cursor.hidden) prep.push(["tool_select"]);
                if (mode === 2) {} else {
                    if (mode === 0) prep.push(["shift_move", ["right", "down", "tab"][ri(3)]]);
                    prep.push(["cursor", r() < 0.5 ? "copy_block" : "move_block", false]);
                }
            } else if (needs_sel && (mode !== 1 || !sel_ok())) {
                if (cursor.hidden) prep.push(["tool_select"]);
                if (mode === 0) prep.push(["shift_move", ["right", "down", "tab"][ri(3)]]);
                else if (mode === 2) prep.push(["cursor", "deselect", false]);
                if (mode === 2) prep.push(["shift_move", "down"]);
            }
            if (needs_op && ["stamp", "place"].includes(m) && r() < 0.7) {
                if (r() < 0.5) prep.push(["cursor", "underneath", true]);
                if (r() < 0.4) prep.push(["cursor", ["transparent", "over", "underneath"][ri(3)], r() < 0.7]);
                prep.push(["mmove", ri(columns), ri(rows)]);
            } else if (needs_op && ["transparent", "over", "underneath"].includes(m) && r() < 0.5) {
                prep.push(["cursor", ["transparent", "over", "underneath"][ri(3)], r() < 0.7]);
            }
            op = ["cursor", m, r() < 0.5];
        }
        else if (k < 54) {
            const m = ["copy", "cut", "paste", "paste_as_selection"][ri(4)];
            if (m === "cut" && !sel_ok()) op = ["move", "left"];
            else if (m === "paste" && !clip_state.paste) op = ["move", "right"];
            else if (m === "paste_as_selection" && !clip_state.paste) op = ["move", "right"];
            else op = ["clipboard", m];
        }
        else if (k < 55) op = ["set_paste", ...clipRect(), r() < 0.5];
        else if (k < 56) op = clip_state.copied ? ["paste_from_copy"] : ["move", "down"];
        else if (k < 57) op = ["line_cmd", ["left_justify_line", "right_justify_line", "center_line", "erase_line", "erase_to_start_of_line", "erase_to_end_of_line", "erase_column", "erase_to_start_of_column", "erase_to_end_of_column"][ri(9)]];
        else if (k < 58) op = ["rowcol", ["insert_row", "delete_row", "insert_column", "delete_column", "scroll_canvas_up", "scroll_canvas_down", "scroll_canvas_left", "scroll_canvas_right"][ri(8)]];
        else if (k < 59) { const c = ri(16), d = ri(16); op = ["palette", c, d, ext && r() < 0.3 ? 16 + ri(240) : null, ext && r() < 0.3 ? {r: ri(256), g: ri(256), b: ri(256)} : null]; }
        else { op = ri(3) === 0 ? ["attr"] : ["undo_redo", r() < 0.6 ? "undo" : "redo"]; }

        for (const pre of prep) await exec(pre);
        await exec(op);
    }
    return {seed, columns, rows, extended0, fkeys, initial, start, ops, steps};
}

(async () => {
    fs.mkdirSync(out, {recursive: true});
    const all = [];
    for (let s = 1; s <= 100; s++) { try { all.push(await scenario(s)); } catch (e) { console.error("seed", s, e.stack.split("\n").slice(0, 4).join("\n")); throw e; } }
    fs.writeFileSync(path.join(out, "cursor_sessions.json"), JSON.stringify(all));
    console.log("wrote", all.length, "sessions");
})().catch((e) => { process.exit(1); });
