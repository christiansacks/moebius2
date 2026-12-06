// Loads the legacy editor modules (app/document/doc.js and the tools) under node with the
// Electron / DOM plumbing stubbed out, so the real editing code can be driven from scripts and
// used as the oracle for the Rust `editor` crate.
const Module = require("module");
const path = require("path");

function load(root) {
    const app = path.join(path.resolve(root), "app");
    // A permissive stand-in for anything the editing code touches but we do not care about.
    const ghost = () => new Proxy(function () {}, {
        get: (t, k) => (k === Symbol.toPrimitive ? () => "" : k === "then" ? undefined : ghost()),
        apply: () => ghost(),
        construct: () => ghost(),
        set: () => true,
    });
    const viewport = {scrollLeft: 0, scrollTop: 0, getBoundingClientRect: () => ({height: 96, width: 640})};
    const dom = ghost();
    global.document = new Proxy(dom, {get: (t, k) => k === "getElementById" ? (id) => (id === "viewport" ? viewport : id === "canvas_container" ? {getBoundingClientRect: () => ({left: dom_state.left, top: dom_state.top})} : ghost()) : k === "addEventListener" ? (type, fn) => { (listeners[type] = listeners[type] || []).push(fn); } : t[k]});
    global.window = ghost();
    global.navigator = {userAgent: "node"};
    global.requestAnimationFrame = () => 0;

    const events = require("events");
    const tools = Object.assign(new events.EventEmitter(), {
        modes: {SELECT: 0, BRUSH: 1, SHIFTER: 2, LINE: 3, RECTANGLE_OUTLINE: 4, RECTANGLE_FILLED: 5, ELLIPSE_OUTLINE: 6, ELLIPSE_FILLED: 7, FILL: 8, SAMPLE: 9, MOVE_REFERENCE: 10, FONT: 11},
        mode: undefined,
        start(m) { if (m == this.mode) return; this.previous_mode = this.mode; this.mode = m; this.emit("start", m); },
        change_to_previous_mode() { if (this.previous_mode != undefined) this.start(this.previous_mode); },
    });
    const ui_state = {zoom: 1};
    const dom_state = {left: 0, top: 0};
    const listeners = {};
    const sender_handlers = {};
    // Collaboration: a fake WebSocket, a recorder in place of the chat panel, and a virtual clock
    // (timers only fire when the test advances it).
    const chat_log = [];
    const chat = new Proxy({}, {get: (t, k) => (k === "then" ? undefined : (...args) => { if (!["on", "removeAllListeners"].includes(k)) chat_log.push(["chat." + k, ...args]); })});
    const ws = {instances: [], sent: []};
    global.WebSocket = class {
        constructor(url) { this.url = url; this.listeners = {}; ws.instances.push(this); }
        addEventListener(type, fn) { (this.listeners[type] = this.listeners[type] || []).push(fn); }
        send(text) { ws.sent.push(text); }
    };
    const clock = {now: 1000000, timers: [], next: 1};
    const overlays = {current: null};
    global.setTimeout = (fn, ms) => { const id = clock.next++; clock.timers.push({id, at: clock.now + ms, fn}); return id; };
    global.clearTimeout = (id) => { clock.timers = clock.timers.filter((t) => t.id !== id); };
    Date.now = () => clock.now;
    clock.advance = (ms) => {
        const end = clock.now + ms;
        for (;;) {
            const due = clock.timers.filter((t) => t.at <= end).sort((a, b) => a.at - b.at || a.id - b.id)[0];
            if (!due) break;
            clock.timers = clock.timers.filter((t) => t !== due);
            clock.now = due.at;
            due.fn();
        }
        clock.now = end;
    };
    const {palette_256} = require(path.join(app, "libtextmode", "palette.js"));
    let docref;
    const palette = {
        fg_value: 7, bg_value: 0, fg_rgb: null, bg_rgb: null, fg_idx: null, bg_idx: null,
        get fg() { return this.fg_value; }, set fg(v) { this.fg_value = v; this.fg_rgb = null; this.fg_idx = null; },
        get bg() { return this.bg_value; }, set bg(v) { this.bg_value = v; this.bg_rgb = null; this.bg_idx = null; },
        set_extended_fg(i) { this.fg_idx = i; this.fg_rgb = palette_256[i]; if (!docref.extended_colors) docref.extended_colors = true; },
        set_extended_bg(i) { this.bg_idx = i; this.bg_rgb = palette_256[i]; if (!docref.extended_colors) docref.extended_colors = true; },
        set_truecolor_fg(r, g, b) { this.fg_idx = null; this.fg_rgb = {r, g, b}; if (!docref.extended_colors) docref.extended_colors = true; },
        set_truecolor_bg(r, g, b) { this.bg_idx = null; this.bg_rgb = {r, g, b}; if (!docref.extended_colors) docref.extended_colors = true; },
        draw_colors() { return {fg: this.fg_value, bg: this.bg_value, fg_rgb: this.fg_rgb || undefined, bg_rgb: this.bg_rgb || undefined, fg_idx: this.fg_idx !== null ? this.fg_idx : undefined, bg_idx: this.bg_idx !== null ? this.bg_idx : undefined}; },
        // Copied from app/document/palette.js (the real module needs the DOM).
        toggle_fg(num) { if (this.fg == num || (this.fg >= 8 && this.fg != num + 8)) this.fg = num + 8; else this.fg = num; },
        toggle_bg(num) { if (this.bg == num || (this.bg >= 8 && this.bg != num + 8)) { this.bg = num + 8; } else { this.bg = num; if (docref.connection) docref.connection.set_bg(this.bg); } },
        select_attribute() {},
    };
    const clip_state = {copied: null, paste: null};
    const clipboard = {
        async copy(blocks) { clip_state.copied = JSON.parse(JSON.stringify(blocks)); },
        async paste_blocks() { return clip_state.paste ? JSON.parse(JSON.stringify(clip_state.paste)) : undefined; },
        async paste(x, y) { const b = await this.paste_blocks(); if (b) docref.place(b, x, y); },
    };
    const toolbar = {on() {}, show_font() {}, show_select() {}, show_brush() {}, show_sample() {}, set_sample() {}, change_custom_brush(num) { if (this.mode != this.modes.CUSTOM_BLOCK) this.mode = this.modes.CUSTOM_BLOCK; this.custom_block_index = this.fkeys[this.fkey_index][num]; }, fkeys: [[]], fkey_index: 0, f_key(n) { return this.fkeys[this.fkey_index][n]; }, brush_size: 1, custom_block_index: 176, mode: 0, modes: {HALF_BLOCK: 0, CUSTOM_BLOCK: 1, SHADING_BLOCK: 2, REPLACE_COLOR: 3, BLINK: 4, COLORIZE: 5}, colorize_fg: true, colorize_bg: true};
    const stubs = {
        electron: ghost(),
        "../senders": {on(name, fn) { sender_handlers[name] = fn; }, send() {}, send_sync() {}, msg_box() { return 0; }},
        "./ui/chat": chat,
        "../ui/ui": {toolbar, tools, statusbar: ghost(), zoom_in() {}, zoom_out() {}, actual_size() {}, get_canvas_zoom: () => ui_state.zoom},
        "./clipboard": clipboard,
        "../palette": palette,
        "./overlay": {Overlay: class {
            // Records what a tool draws so previews can be compared (see gen_stroke_oracle.js).
            constructor() { this.destroyed = false; this.rects = []; this.col = null; this.box = [0, 0, 0, 0]; overlays.current = this; }
            destroy() { this.destroyed = true; }
            update(x, y, w, h) { this.box = [x, y, w, h]; this.rects = []; this.half = toolbar.mode === toolbar.modes.HALF_BLOCK; }
            fill_style(font, col) { this.col = col; }
            fill_rect(x, y, w, h) { this.rects.push([this.box[0] + x, this.box[1] + y, w, h]); }
            background_color(font, col) { this.col = col; this.rects.push([...this.box]); }
            hide() {} show() {}
        }},
    };
    const original = Module._load;
    Module._load = function (request, parent, isMain) {
        if (request in stubs) return stubs[request];
        if (/senders$/.test(request)) return stubs["../senders"];
        return original.apply(this, arguments);
    };

    const L = require(path.join(app, "libtextmode", "libtextmode.js"));
    // The renderer needs a browser canvas; the editing code only needs these calls to succeed.
    const fake_render = {font: {width: 8, height: 16, draw_cursor() {}}, ice_color_collection: [], blink_off_collection: [], blink_on_collection: [], maximum_rows: 100};
    L.render = async () => fake_render;
    L.render_split = async () => fake_render;
    L.render_blocks = () => ghost();
    L.render_at = () => {};
    L.render_insert_column = L.render_delete_column = L.render_insert_row = L.render_delete_row = () => {};
    L.render_scroll_canvas_up = L.render_scroll_canvas_down = L.render_scroll_canvas_left = L.render_scroll_canvas_right = () => {};

    const doc = require(path.join(app, "document", "doc.js"));
    // The real keyboard.js: key presses become the same events the tools listen to.
    const keyboard = require(path.join(app, "document", "input", "keyboard.js"));
    keyboard.on("toggle_fg", (n) => palette.toggle_fg(n));
    keyboard.on("toggle_bg", (n) => palette.toggle_bg(n));
    toolbar.fkeys_listener = keyboard.on("change_fkeys", (n) => { toolbar.fkey_index = n; });
    const brushes = require(path.join(app, "document", "tools", "brushes.js"));
    docref = doc;
    const T = path.join(app, "document", "tools");
    // Same order as app/controller.js: handler order decides what happens when one tool switches
    // to another in the middle of a pointer event.
    const cursor = require(path.join(T, "cursor.js"));
    for (const f of ["select", "brush", "shifter", "line", "rectangle_filled", "rectangle_outline", "ellipse_filled", "ellipse_outline", "fill", "sample", "font"]) require(path.join(T, f + ".js"));
    const fontmod = require(path.join(T, "font.js"));
    const mouse = require(path.join(app, "document", "input", "mouse.js"));
    Module._load = original;
    // Rendering (fonts, canvases) is irrelevant to the cell edits under test.
    doc.ready = () => {};
    return {doc, brushes, toolbar, L, tools, mouse, palette, cursor, keyboard, clip_state, ui_state, dom_state, listeners, fontmod, sender_handlers, chat_log, ws, clock, overlays};
}

module.exports = {load};
