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

    const toolbar = {brush_size: 1, custom_block_index: 176, mode: 0, modes: {HALF_BLOCK: 0, CUSTOM_BLOCK: 1, SHADING_BLOCK: 2, REPLACE_COLOR: 3, BLINK: 4, COLORIZE: 5}, colorize_fg: true, colorize_bg: true};
    const stubs = {
        electron: ghost(),
        "../senders": {on() {}, send() {}, send_sync() {}},
        "./ui/chat": ghost(),
        "../ui/ui": {toolbar, tools: {on() {}, modes: {}}},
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
    Module._load = original;
    // Rendering (fonts, canvases) is irrelevant to the cell edits under test.
    doc.start_rendering = async () => {};
    doc.ready = () => {};
    return {doc, brushes, toolbar, L};
}

module.exports = {load};
