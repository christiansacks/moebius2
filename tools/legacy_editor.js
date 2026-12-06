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
    global.document = ghost();
    global.window = ghost();
    global.navigator = {userAgent: "node"};
    global.requestAnimationFrame = () => 0;

    const events = require("events");
    const tools = Object.assign(new events.EventEmitter(), {modes: {BRUSH: 0, ELLIPSE_FILLED: 1, ELLIPSE_OUTLINE: 2, FILL: 3, FONT: 4, LINE: 5, RECTANGLE_FILLED: 6, RECTANGLE_OUTLINE: 7, SAMPLE: 8, SELECT: 9, SHIFTER: 10}});
    const mouse = Object.assign(new events.EventEmitter(), {start: {x: 0, y: 0, half_y: 0}, started: false, buttons: {LEFT: 0, MIDDLE: 1, RIGHT: 2}, record_start() {}, escape() {}});
    const keyboard = new events.EventEmitter();
    const palette = {fg: 7, bg: 0, fg_rgb: undefined, bg_rgb: undefined, fg_idx: undefined, bg_idx: undefined, draw_colors() { return {fg: this.fg, bg: this.bg, fg_rgb: this.fg_rgb, bg_rgb: this.bg_rgb, fg_idx: this.fg_idx, bg_idx: this.bg_idx}; }, select_attribute() {}};
    const toolbar = {show_brush() {}, show_sample() {}, set_sample() {}, change_custom_brush() {}, brush_size: 1, custom_block_index: 176, mode: 0, modes: {HALF_BLOCK: 0, CUSTOM_BLOCK: 1, SHADING_BLOCK: 2, REPLACE_COLOR: 3, BLINK: 4, COLORIZE: 5}, colorize_fg: true, colorize_bg: true};
    const stubs = {
        electron: ghost(),
        "../senders": {on() {}, send() {}, send_sync() {}, msg_box() { return 0; }},
        "./ui/chat": ghost(),
        "../ui/ui": {toolbar, tools},
        "../input/mouse": mouse,
        "../input/keyboard": keyboard,
        "../palette": palette,
        "./overlay": {Overlay: class { destroy() {} update() {} fill_style() {} fill_rect() {} background_color() {} }},
    };
    const original = Module._load;
    Module._load = function (request, parent, isMain) {
        if (request in stubs) return stubs[request];
        if (/senders$/.test(request)) return stubs["../senders"];
        return original.apply(this, arguments);
    };

    const L = require(path.join(app, "libtextmode", "libtextmode.js"));
    // The renderer needs a browser canvas; the editing code only needs these calls to succeed.
    const fake_render = {font: {width: 8, height: 16}, ice_color_collection: [], blink_off_collection: [], blink_on_collection: [], maximum_rows: 100};
    L.render = async () => fake_render;
    L.render_at = () => {};
    L.render_insert_column = L.render_delete_column = L.render_insert_row = L.render_delete_row = () => {};
    L.render_scroll_canvas_up = L.render_scroll_canvas_down = L.render_scroll_canvas_left = L.render_scroll_canvas_right = () => {};

    const doc = require(path.join(app, "document", "doc.js"));
    const brushes = require(path.join(app, "document", "tools", "brushes.js"));
    const T = path.join(app, "document", "tools");
    for (const f of ["line", "rectangle_filled", "rectangle_outline", "ellipse_filled", "ellipse_outline", "fill"]) require(path.join(T, f + ".js"));
    Module._load = original;
    // Rendering (fonts, canvases) is irrelevant to the cell edits under test.
    doc.start_rendering = async () => {};
    doc.ready = () => {};
    return {doc, brushes, toolbar, L, tools, mouse, palette};
}

module.exports = {load};
