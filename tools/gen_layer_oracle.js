// Layer and animation-frame sessions through the real doc.js.
// Usage: node tools/gen_layer_oracle.js <cs-moebius dir> <out dir>
const fs = require("fs");
const path = require("path");
const {load} = require("./legacy_editor.js");
const [root, out] = [process.argv[2], process.argv[3]];
const {doc} = load(root);

function rng(seed) {
    let a = seed >>> 0;
    return () => { a = (a + 0x6D2B79F5) >>> 0; let t = a; t = Math.imul(t ^ (t >>> 15), t | 1); t ^= t + Math.imul(t ^ (t >>> 7), t | 61); return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
}
const CODES = [32, 65, 176, 177, 178, 219, 220, 221, 222, 223];
const cell = (b) => !b ? "null" : [b.code, b.fg, b.bg, b.fg_rgb ? `${b.fg_rgb.r}.${b.fg_rgb.g}.${b.fg_rgb.b}` : "-", b.bg_rgb ? `${b.bg_rgb.r}.${b.bg_rgb.g}.${b.bg_rgb.b}` : "-", b.fg_idx ?? "-", b.bg_idx ?? "-"].join("/");
const grid = () => Array.from({length: doc.columns * doc.rows}, (_, i) => cell(doc.at(i % doc.columns, Math.floor(i / doc.columns))));
const layer_str = (l) => [l.name, l.visible, l.locked, l.opacity, l.blend_mode, l.offset_x, l.offset_y, l.data.map(cell).join(",")].join("|");
const BLENDS = ["normal", "multiply", "screen", "overlay"];

async function scenario(seed) {
    const r = rng(seed);
    const ri = (n) => Math.floor(r() * n);
    const pick = (a) => a[ri(a.length)];
    const columns = 2 + ri(3), rows = 2 + ri(2);
    const data = Array.from({length: columns * rows}, () => ({code: pick(CODES), fg: ri(16), bg: ri(16)}));
    await doc.new_document({columns, rows, data});
    doc.undo_history.reset_undos();
    const initial = grid();
    let last_grid = initial.join("|"), last_layers = null;
    const ops = [], steps = [];
    const layers_state = () => JSON.stringify({
        layers: doc.layers.map(layer_str),
        active: doc.active_layer,
        frame: doc.current_frame,
        anim: doc.animation ? {fps: doc.animation.fps, frames: doc.animation.frames.map((f) => ({delay: f.delay_ms, reveal: f.reveal ?? "", scene: f.scene_break ?? null, layers: f.layers.map(layer_str)}))} : null,
    });
    const snap = () => {
        const g = grid(), gk = g.join("|"), ls = layers_state();
        const sn = {grid: gk === last_grid ? null : g, layers: ls === last_layers ? null : ls, undo: [doc.undo_history.undo_buffer.length, doc.undo_history.redo_buffer.length]};
        last_grid = gk; last_layers = ls;
        return sn;
    };
    const exec = (op) => {
        ops.push(op);
        const [name, a, b, c, d, e] = op;
        switch (name) {
            case "draw": doc.start_undo(); doc.change_data(a, b, c, d, e, undefined, undefined, true, {}); break;
            case "resize": doc.resize(a, b); if (doc.layers.length > 1) doc.undo_history.reset_undos(); break;
            case "undo": doc.undo(); break;
            case "redo": doc.redo(); break;
            case "add_layer": doc.add_layer(a); break;
            case "duplicate": doc.duplicate_layer(); break;
            case "delete_layer": doc.delete_layer(a); break;
            case "up": doc.move_layer_up(a); break;
            case "down": doc.move_layer_down(a); break;
            case "move_to": doc.move_layer_to(a, b); break;
            case "rename": doc.rename_layer(a, b); break;
            case "visible": doc.set_layer_visible(a, b); break;
            case "locked": doc.set_layer_locked(a, b); break;
            case "opacity": doc.set_layer_opacity(a, b); break;
            case "blend": doc.set_layer_blend_mode(a, b); break;
            case "merge_down": doc.merge_layer_down(a); break;
            case "merge_all": doc.merge_all_layers(); break;
            case "flatten": doc.flatten(); break;
            case "active": doc.active_layer = a; break;
            case "anim_on": doc.enable_animation_mode(); break;
            case "anim_off": doc.disable_animation_mode(); break;
            case "goto": doc.goto_frame(a); break;
            case "clone_frame": doc.clone_frame(a); break;
            case "blank_frame": doc.add_blank_frame(a, b); break;
            case "delete_frame": doc.delete_frame(a); break;
            case "move_frame": doc.move_frame(a, b); break;
            case "delay": doc.set_frame_delay(a, b); break;
            case "reveal": doc.set_frame_reveal(a, b); break;
            case "scene_break": doc.set_scene_break(a, b); break;
            case "fps": doc.set_animation_fps(a); break;
        }
        steps.push(snap());
    };
    exec(["draw", 0, 0, 65, 1, 2]);
    const n = 30 + ri(40);
    for (let i = 0; i < n; i++) {
        const nl = doc.layers.length, anim = !!doc.animation, nf = anim ? doc.animation.frames.length : 0;
        const li = () => ri(nl);
        const k = ri(100);
        let op;
        if (k < 18) op = ["draw", ri(doc.columns), ri(doc.rows), pick(CODES), ri(16), ri(16)];
        else if (!anim && r() < 0.07) op = ["resize", 1 + ri(6), 1 + ri(5)];
        else if (ops.length && ops[ops.length - 1][0] === "resize" && r() < 0.6) op = [pick(["undo", "redo", "undo"])];
        else if (k < 22) op = [pick(["undo", "redo"])];
        else if (k < 28) op = ["add_layer", r() < 0.5 ? null : pick(["Ink", "Shade", "x"])];
        else if (k < 31) op = ["duplicate"];
        else if (k < 34) op = nl > 1 ? ["delete_layer", li()] : ["add_layer", null];
        else if (k < 37) op = ["up", li()];
        else if (k < 40) op = ["down", li()];
        else if (k < 43) op = ["move_to", li(), li()];
        else if (k < 45) op = ["rename", li(), pick(["a", "Layer", ""])];
        else if (k < 49) op = ["visible", li(), r() < 0.5];
        else if (k < 51) op = ["locked", li(), r() < 0.5];
        else if (k < 56) op = ["opacity", li(), pick([0, 0.25, 0.5, 0.75, 1, 1.5, -0.5])];
        else if (k < 60) op = ["blend", li(), pick(BLENDS)];
        else if (k < 64) op = nl > 1 ? ["merge_down", 1 + ri(nl - 1)] : ["duplicate"];
        else if (k < 66) op = anim ? ["add_layer", null] : [pick(["merge_all", "flatten"])];
        else if (k < 69) op = ["active", ri(nl + 2) - 1];
        else if (k < 72) op = anim ? (r() < 0.2 ? ["anim_off"] : ["fps", pick([0, 1, 8, 30, 60, 99])]) : ["anim_on"];
        else if (!anim) op = ["anim_on"];
        else if (k < 78) op = ["goto", ri(nf + 2) - 1];
        else if (k < 82) op = ["clone_frame", ri(nf)];
        else if (k < 86) op = ["blank_frame", ri(nf), r() < 0.5];
        else if (k < 89) op = nf > 1 ? ["delete_frame", ri(nf)] : ["clone_frame", 0];
        else if (k < 93) op = ["move_frame", ri(nf), ri(nf + 1)];
        else if (k < 95) op = ["delay", ri(nf), pick([0, 100, 250, -50])];
        else if (k < 97) op = ["reveal", ri(nf), pick(["none", "line", "char"])];
        else op = ["scene_break", ri(nf), r() < 0.5];
        // The legacy editor crashes when a single remaining layer still holds transparent cells.
        if (op[0] === "delete_layer") {
            const rest = doc.layers.filter((_, j) => j !== op[1]);
            if (rest.length === 1 && rest[0].data.some((b) => !b)) op = ["duplicate"];
        }
        // Legacy bug, deliberately not ported: leaving a single-layer frame for a multi-layer one
        // composites into the old layer's cell array (doc.data still aliases it) and corrupts it.
        if (anim && doc.layers.length === 1) {
            const cur = doc.current_frame, frames = doc.animation.frames;
            const count = (i) => (i === cur ? doc.layers.length : frames[i].layers.length);
            let target = null;
            if (op[0] === "goto" && op[1] >= 0 && op[1] < nf) target = count(op[1]);
            else if (op[0] === "clone_frame") target = count(op[1]);
            else if (op[0] === "delete_frame" && nf > 1) { const rest = frames.map((_, i) => i).filter((i) => i !== op[1]); target = count(rest[Math.min(op[1], rest.length - 1)]); }
            else if (op[0] === "move_frame" && op[2] !== op[1] && op[2] !== op[1] + 1) target = count(op[1]);
            if (target !== null && target > 1) op = ["fps", 8];
        }
        exec(op);
    }
    return {seed, columns, rows, initial, ops, steps};
}

(async () => {
    fs.mkdirSync(out, {recursive: true});
    const all = [];
    for (let s = 1; s <= 100; s++) { try { all.push(await scenario(s)); } catch (e) { console.error("seed", s, e.stack.split("\n").slice(0, 5).join("\n")); throw e; } }
    fs.writeFileSync(path.join(out, "layer_sessions.json"), JSON.stringify(all));
    console.log("wrote", all.length, "sessions");
})().catch(() => process.exit(1));
