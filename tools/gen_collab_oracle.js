// Collaboration client sessions: server messages and local edits through the real doc.js
// Connection class, with a fake WebSocket. Usage: node tools/gen_collab_oracle.js <cs-moebius dir> <out dir>
const fs = require("fs");
const path = require("path");
const {load} = require("./legacy_editor.js");
const [root, out] = [process.argv[2], process.argv[3]];
const {doc, toolbar, tools, mouse, palette, cursor, keyboard, clip_state, ui_state, dom_state, sender_handlers, chat_log, ws, clock} = load(root);
const lt = require(path.join(root, "app", "libtextmode", "libtextmode.js"));
keyboard.chat_input = {};

function rng(seed) {
    let a = seed >>> 0;
    return () => { a = (a + 0x6D2B79F5) >>> 0; let t = a; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
}
const CODES = [32, 65, 176, 177, 178, 219, 220, 221, 222, 223, 4, 17, 187, 188, 1, 2, 16, 24];
const cell = (b) => !b ? "null" : [b.code, b.fg, b.bg, b.fg_rgb ? `${b.fg_rgb.r}.${b.fg_rgb.g}.${b.fg_rgb.b}` : "-", b.bg_rgb ? `${b.bg_rgb.r}.${b.bg_rgb.g}.${b.bg_rgb.b}` : "-", b.fg_idx ?? "-", b.bg_idx ?? "-"].join("/");
const grid = () => Array.from({length: doc.columns * doc.rows}, (_, i) => cell(doc.at(i % doc.columns, Math.floor(i / doc.columns))));
const layer_str = (l) => [l.name, l.visible, l.locked, l.opacity, l.blend_mode, l.offset_x, l.offset_y, l.data.map(cell).join(",")].join("|");
const clipSnap = (c) => c ? {columns: c.columns, rows: c.rows, data: c.data.map(cell)} : null;
const WATCH = new Set(["connecting", "connected", "new_document", "refused", "disconnected", "unable_to_connect", "ice_colors", "use_9px_font", "change_font", "update_swatches", "goto_row", "goto_self", "set_bg", "animation_changed"]);
const orig_emit = doc.emit.bind(doc);
doc.emit = (name, ...args) => { if (WATCH.has(name)) chat_log.push(["doc." + name, ...args]); return orig_emit(name, ...args); };

const rnd_block = (r, ri, ext) => {
    const b = {code: CODES[ri(CODES.length)], fg: ri(16), bg: ri(16)};
    if (ext && r() < 0.2) { b.fg_rgb = {r: ri(256), g: ri(256), b: ri(256)}; b.bg_idx = 16 + ri(240); }
    return b;
};
const tick = () => new Promise((res) => setImmediate(res));

async function scenario(seed) {
    const r = rng(seed);
    const ri = (n) => Math.floor(r() * n);
    const pick = (a) => a[ri(a.length)];
    const columns = 5 + ri(8), rows = 3 + ri(5);
    const animation = r() < 0.35;
    const ext = r() < 0.3;
    // The legacy module keeps the previous session's connection (and its timers); make it harmless.
    if (doc.connection && !doc.connection.users) doc.connection.users = {};
    // local document before connecting
    await doc.new_document({columns: 4, rows: 3});
    doc.undo_history.reset_undos();
    palette.fg = 7; palette.bg = 0;
    tools.emit("start", -1); tools.mode = undefined; tools.previous_mode = undefined;
    cursor.hide(); cursor.start_editing_mode(); cursor.move_to(0, 0, false); cursor.selection = {sx: 0, sy: 0, dx: 0, dy: 0};
    keyboard.insert_mode = false; keyboard.overwrite_mode = false; keyboard.use_numpad = false;
    clip_state.copied = null; clip_state.paste = null;
    mouse.end(); mouse.store(0, 0, 0); ui_state.zoom = 1; dom_state.left = 0; dom_state.top = 0;
    const nick = pick(["alice", "bob", "carol"]), group = pick(["acid", "ice", ""]);
    sender_handlers.nick({}, nick); sender_handlers.group({}, group);
    // the old connection reacts to the local setup above; forget its messages and timers
    for (let i = 0; i < 4; i++) await tick();
    chat_log.length = 0; ws.sent.length = 0; ws.instances.length = 0; clock.timers.length = 0;
    const self_id = 1 + ri(3);

    // connect
    const t0 = clock.now;
    doc.connect_to_server("localhost:8000/room", "pw");
    const sock = ws.instances[ws.instances.length - 1];
    for (const f of sock.listeners.open || []) f({});
    const ops = [], steps = [];
    let seen_sent = 0, seen_chat = 0;
    const users_state = () => {
        const conn = doc.connection;
        const o = {};
        for (const [id, u] of Object.entries(conn.users || {})) {
            const c = u.cursor;
            o[id] = [u.nick ?? null, u.group ?? null, u.status, u.last_row ?? null, c ? [c.mode, c.x, c.y, c.hidden, c.selection.sx, c.selection.sy, c.selection.dx, c.selection.dy, clipSnap(c.operation_blocks)] : null];
        }
        return o;
    };
    const frames_state = () => doc.animation ? JSON.stringify({cur: doc.current_frame, fps: doc.animation.fps, frames: doc.animation.frames.map((f) => ({d: f.delay_ms, rv: f.reveal ?? "", sb: f.scene_break ?? null, layers: f.layers.map(layer_str)})), layers: doc.layers.map(layer_str)}) : null;
    let last_grid = null, last_frames = "x";
    const snap = () => {
        const conn = doc.connection;
        const g = grid(), gk = g.join("|");
        const fs = frames_state();
        const sn = {
            sent: ws.sent.slice(seen_sent),
            notes: chat_log.slice(seen_chat),
            conn: [conn.connected, conn.id ?? null, conn.status ?? null, conn.ready, conn.animation_server],
            users: users_state(),
            doc: [doc.columns, doc.rows, doc.title, doc.author, doc.group, doc.comments, doc.ice_colors, doc.use_9px_font, doc.font_name, lt.has_ansi_palette(doc.palette) ? "ega" : lt.has_c64_palette(doc.palette) ? "c64" : "other", doc.extended_colors],
            grid: gk === last_grid ? null : g,
            frames: fs === last_frames ? null : fs,
            cursor: [cursor.mode, cursor.x, cursor.y, cursor.hidden],
            undo: [doc.undo_history.undo_buffer.length, doc.undo_history.redo_buffer.length],
        };
        seen_sent = ws.sent.length; seen_chat = chat_log.length;
        last_grid = gk; last_frames = fs;
        return sn;
    };
    const known_users = new Set();
    let ready = false;
    const exec = async (op) => {
        ops.push(op);
        const [name, a, b, c, d, e] = op;
        switch (name) {
            case "recv": for (const f of sock.listeners.message || []) f({data: JSON.stringify(a)}); break;
            case "close": for (const f of sock.listeners.close || []) f({}); break;
            case "tick": clock.advance(a); break;
            case "move_to": cursor.move_to(a, b, false); break;
            case "mode": if (a === "editing") cursor.start_editing_mode(); else if (a === "selection") cursor.start_selection_mode(); else cursor.start_operation_mode(false); break;
            case "tool": tools.start(a); break;
            case "rotate": cursor.rotate(); break;
            case "flip_x": cursor.flip_x(); break;
            case "flip_y": cursor.flip_y(); break;
            case "paste_sel": clip_state.paste = a; await cursor.paste_as_selection(); break;
            case "draw": doc.start_undo(); doc.change_data(a, b, c, d, e, undefined, undefined, true, {}); break;
            case "undo": doc.undo(); break;
            case "redo": doc.redo(); break;
            case "chat": keyboard.chat(a); break;
            case "set_bg": doc.connection.set_bg(a); break;
            case "alt_digit": keyboard.keydown({code: "Digit" + a, key: String(a), shiftKey: false, ctrlKey: false, altKey: true, metaKey: false, preventDefault() {}}); break;
            case "sauce": doc.set_sauce(a, b, c, d); break;
            case "ice": doc.ice_colors = a; break;
            case "nine": doc.use_9px_font = a; break;
            case "font": doc.font_name = a; break;
            case "canvas_size": doc.connection.set_canvas_size(a, b); break;
            case "blank_frame": doc.add_blank_frame(a, b); break;
            case "clone_frame": doc.clone_frame(a); break;
            case "delete_frame": doc.delete_frame(a); break;
            case "move_frame": doc.move_frame(a, b); break;
            case "delay": doc.set_frame_delay(a, b); break;
            case "reveal": doc.set_frame_reveal(a, b); break;
            case "scene_break": doc.set_scene_break(a, b); break;
        }
        for (let i = 0; i < 4; i++) await tick();
        // Legacy bug, deliberately not ported: in an animation-server document local edits only
        // reach doc.data, not the frame's layer, so they vanish when the frame is left. The port
        // writes both, so mirror that here.
        if (["draw", "undo", "redo"].includes(name) && doc.animation && doc.layers.length === 1) {
            for (let i = 0; i < doc.data.length; i++) doc.layers[0].data[i] = doc.data[i] ? {...doc.data[i]} : doc.data[i];
        }
        steps.push(snap());
    };

    // the server's side of the conversation
    const wire_doc = () => {
        const d = lt.new_document({columns, rows, title: pick(["", "Art"]), author: pick(["", "me"]), group: pick(["", "grp"]), date: "20240102", font_name: pick(["IBM VGA", "C64 PETSCII unshifted"]), ice_colors: r() < 0.5, use_9px_font: r() < 0.3, comments: pick(["", "hello\nworld"]), extended_colors: ext || undefined, data: Array.from({length: columns * rows}, () => rnd_block(r, ri, ext))});
        if (d.font_name.startsWith("C64")) d.palette = lt.c64;
        return d;
    };
    const first = wire_doc();
    const users = [];
    for (let i = 0; i < ri(3); i++) { const id = 10 + i; users.push({id, nick: r() < 0.85 ? pick(["dan", "eve", "fay"]) : undefined, group: pick(["x", "y"]), status: ri(3)}); known_users.add(id); }
    const connected_msg = () => {
        const data = {id: self_id, doc: lt.compress(first), users, chat_history: [{id: 99, nick: "old", group: "g", text: "hi", time: 5}], status: 0};
        if (animation) {
            data.animation = {fps: pick([8, 12]), frames: Array.from({length: 1 + ri(3)}, (_, i) => ({delay_ms: pick([0, 100, 250]), reveal: pick(["", "line", "inchworm"]), scene_break: i === 0 ? true : r() < 0.5, doc: lt.compress({columns, rows, data: Array.from({length: columns * rows}, () => rnd_block(r, ri, ext))})}))};
            data.doc = lt.compress({...first, data: data.animation.frames[0] ? lt.uncompress(JSON.parse(JSON.stringify(data.animation.frames[0].doc))).data : first.data});
        }
        return {type: 0, data};
    };
    const user_ids = () => [self_id, ...known_users];
    const others = () => [...known_users];
    const msg = (type, data) => ({type, data});
    const rand_block = () => rnd_block(r, ri, ext);

    // a few messages may arrive before the connected reply (queued), or the server refuses
    const mode = r() < 0.12 ? "refused" : "ok";
    const early = ri(3);
    for (let i = 0; i < early; i++) {
        const id = 20 + i; known_users.add(id);
        await exec(["recv", pick([msg(2, {id, nick: "late" + i, group: "g", status: 0}), ...(animation ? [] : [msg(9, {id: 10, x: 0, y: 0, block: rand_block()})]), msg(4, {id: 10, x: 1, y: 1}), msg(13, {id: 10, value: r() < 0.5}), msg(14, {id: 10, value: true}), msg(15, {id: 10, font_name: pick(["IBM VGA", "C64 PETSCII shifted"])})])]);
    }
    if (mode === "refused") {
        await exec(["recv", {type: 1, data: {}}]);
        await exec(["recv", msg(2, {id: 30, nick: "zed", group: "g", status: 0})]);
        return {seed, t0, columns, rows, nick, group, self_id, animation, mode, ops, steps};
    }
    await exec(["recv", connected_msg()]);
    ready = true;
    const remote_has_op = new Set();
    let nf = () => doc.animation ? doc.animation.frames.length : 0;
    const n = 40 + ri(60);
    let canvas = {columns, rows};
    for (let i = 0; i < n; i++) {
        let k = ri(100);
        if (animation) { const b = r(); if (b < 0.1) k = 56 + ri(3); else if (b < 0.22) k = 95; }
        let op;
        const oth = others();
        const uid = oth.length ? pick(oth) : null;
        const ghost_id = 77; // not a connected user
        const cx = () => ri(doc.columns), cy = () => ri(doc.rows);
        if (k < 6) { const id = 30 + ri(8); known_users.add(id); remote_has_op.delete(id); op = ["recv", msg(2, {id, nick: r() < 0.9 ? pick(["gus", "hal", "ian"]) : undefined, group: "g", status: ri(3)})]; }
        else if (k < 9 && uid) { known_users.delete(uid); remote_has_op.delete(uid); op = ["recv", msg(3, {id: uid})]; }
        else if (k < 22) op = ["recv", msg(pick([4, 4, 5, 7, 8]), {id: pick([uid ?? ghost_id, ghost_id, uid ?? ghost_id]), x: cx(), y: cy()})];
        else if (k < 30) op = ["recv", animation ? msg(22, {id: uid ?? ghost_id, x: cx(), y: cy(), block: rand_block(), frame_idx: ri(nf())}) : msg(9, {id: uid ?? ghost_id, x: cx(), y: cy(), block: rand_block()})];
        else if (k < 34 && animation) op = ["recv", msg(22, {id: uid ?? ghost_id, x: cx(), y: cy(), block: rand_block(), frame_idx: ri(nf() + 1) - (r() < 0.1 ? 1 : 0)})];
        else if (k < 36) op = ["recv", msg(10, {id: uid ?? ghost_id, nick: "n", group: "g", text: pick(["hi", "yo"]), time: 1000 + ri(1000)})];
        else if (k < 38) op = ["recv", msg(11, {id: uid ?? ghost_id, status: ri(3)})];
        else if (k < 40) op = ["recv", msg(12, {id: uid ?? ghost_id, title: "T" + ri(9), author: "same", group: "same", comments: "c" + ri(9)})];
        else if (k < 42) op = ["recv", msg(13, {id: uid ?? ghost_id, value: r() < 0.5})];
        else if (k < 44) op = ["recv", msg(14, {id: uid ?? ghost_id, value: r() < 0.5})];
        else if (k < 46) op = ["recv", msg(15, {id: uid ?? ghost_id, font_name: pick(["IBM VGA", "C64 PETSCII unshifted", "C64 PETSCII shifted", "Topaz 500"])})];
        else if (k < 48 && !animation) { const c2 = Math.max(canvas.columns, doc.columns) + ri(3), r2 = Math.max(canvas.rows, doc.rows) + ri(3); canvas = {columns: c2, rows: r2}; op = ["recv", msg(16, {id: uid ?? ghost_id, columns: c2, rows: r2})]; }
        else if (k < 51 && uid) { remote_has_op.add(uid); const w = 1 + ri(3), h = 1 + ri(3); op = ["recv", msg(17, {id: uid, blocks: {columns: w, rows: h, data: Array.from({length: w * h}, () => rand_block())}})]; }
        else if (k < 54 && uid && remote_has_op.has(uid)) op = ["recv", msg(pick([18, 19, 20]), {id: uid})];
        else if (k < 55) op = ["recv", msg(21, {id: uid ?? ghost_id, value: ri(16)})];
        else if (k < 59 && animation) {
            const t = ri(5);
            if (t === 0) op = ["recv", msg(23, {id: uid ?? ghost_id, after_idx: ri(nf()), scene_break: r() < 0.5})];
            else if (t === 1 && nf() > 1) op = ["recv", msg(24, {id: uid ?? ghost_id, frame_idx: ri(nf())})];
            else if (t === 2) op = ["recv", msg(25, {id: uid ?? ghost_id, from: ri(nf()), drop_before: ri(nf() + 1)})];
            else if (t === 3) { const m = {id: uid ?? ghost_id, frame_idx: ri(nf())}; if (r() < 0.6) m.delay_ms = pick([0, 120, -5]); if (r() < 0.4) m.reveal = pick(["line", "char"]); if (r() < 0.4) m.scene_break = r() < 0.5; op = ["recv", msg(26, m)]; }
            else op = ["recv", msg(27, {id: uid ?? ghost_id, after_idx: ri(nf()), delay_ms: pick([0, 90]), frame_doc: lt.compress({columns: doc.columns, rows: doc.rows, data: Array.from({length: doc.columns * doc.rows}, () => rand_block())})})];
        }
        else if (k < 64) op = ["move_to", cx(), cy()];
        else if (k < 68) op = ["mode", pick(["editing", "selection"])];
        else if (k < 71) op = cursor.mode === 1 && cursor.selection.dx !== undefined ? ["mode", "operation"] : ["move_to", cx(), cy()];
        else if (k < 73) op = ["tool", pick([tools.modes.SELECT, tools.modes.BRUSH])];
        else if (k < 76 && cursor.mode === 2) op = [pick(["rotate", "flip_x", "flip_y"])];
        else if (k < 78) { const w = 1 + ri(3), h = 1 + ri(3); op = ["paste_sel", {columns: w, rows: h, data: Array.from({length: w * h}, () => rand_block())}]; }
        else if (k < 84) op = ["draw", cx(), cy(), pick(CODES), ri(16), ri(16)];
        else if (k < 86) op = [pick(["undo", "redo"])];
        else if (k < 88) op = ["chat", pick(["hello", "ok", ""])];
        else if (k < 89) op = ["set_bg", ri(16)];
        else if (k < 91) op = ["alt_digit", ri(8)];
        else if (k < 92) op = ["sauce", "A", "B", "C", "D"];
        else if (k < 93) op = ["ice", r() < 0.5];
        else if (k < 94) op = r() < 0.5 ? ["nine", r() < 0.5] : ["font", pick(["IBM VGA", "C64 PETSCII unshifted", "Topaz 500"])];
        else if (k < 95) op = ["canvas_size", doc.columns + ri(2), doc.rows + ri(2)];
        else if (k < 96 && animation) op = [pick(["blank_frame", "clone_frame", "delete_frame", "move_frame", "delay", "reveal", "scene_break"]), ...[]];
        else op = ["tick", pick([1000, 30000, 55000, 59000, 61000, 120000, 250000, 5000, 239000, 241000])];
        if (op.length === 1 && ["blank_frame", "clone_frame", "delete_frame", "move_frame", "delay", "reveal", "scene_break"].includes(op[0])) {
            const m = nf(), t = op[0];
            if (t === "blank_frame") op = [t, ri(m), r() < 0.5];
            else if (t === "clone_frame") op = [t, ri(m)];
            else if (t === "delete_frame") op = m > 1 ? [t, ri(m)] : ["tick", 1000];
            else if (t === "move_frame") op = [t, ri(m), ri(m + 1)];
            else if (t === "delay") op = [t, ri(m), pick([0, 80, -20])];
            else if (t === "reveal") op = [t, ri(m), pick(["line", "char"])];
            else op = [t, ri(m), r() < 0.5];
        }
        // avoid legacy crashes: selection corner undefined before first move; operation needs a selection
        if (op[0] === "mode" && op[1] === "operation" && !(cursor.mode === 1 && cursor.selection.dx !== undefined)) op = ["move_to", cx(), cy()];
        if (op[0] === "paste_sel" && cursor.mode === 2) op = ["move_to", cx(), cy()];
        await exec(op);
    }
    if (r() < 0.5) await exec(["close"]);
    return {seed, t0, columns, rows, nick, group, self_id, animation, mode, ops, steps};
}

(async () => {
    fs.mkdirSync(out, {recursive: true});
    const all = [];
    for (let s = 1; s <= 100; s++) { try { all.push(await scenario(s)); } catch (e) { console.error("seed", s, e.stack.split("\n").slice(0, 6).join("\n")); throw e; } }
    fs.writeFileSync(path.join(out, "collab_sessions.json"), JSON.stringify(all));
    console.log("wrote", all.length, "sessions");
})().catch(() => process.exit(1));
