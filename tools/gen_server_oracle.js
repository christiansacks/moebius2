// Runs the legacy collaboration server (app/server.js) through scripted sessions with several
// websocket clients and records every message each client receives, plus the file the server
// saves at the end. The Rust test replays the same steps against its own joint logic.
//
// Usage: node tools/gen_server_oracle.js /path/to/moebius
const fs = require("fs");
const os = require("os");
const path = require("path");
const root = path.resolve(process.argv[2] || "");
const WebSocket = require(path.join(root, "node_modules", "ws"));
const L = require(path.join(root, "app", "libtextmode", "libtextmode.js"));
const server = require(path.join(root, "app", "server.js"));
const out = path.join(__dirname, "..", "server", "tests", "oracle");
fs.rmSync(out, {recursive: true, force: true});
fs.mkdirSync(out, {recursive: true});
const PORT = 28000 + Math.floor(Math.random() * 1000);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const A = {CONNECTED: 0, CURSOR: 4, SELECTION: 5, OPERATION: 7, DRAW: 9, CHAT: 10, STATUS: 11, SAUCE: 12, ICE_COLORS: 13, USE_9PX_FONT: 14, CHANGE_FONT: 15, SET_CANVAS_SIZE: 16, ROTATE: 18, FRAME_DRAW: 22, FRAME_ADD: 23, FRAME_DELETE: 24, FRAME_MOVE: 25, FRAME_META: 26, FRAME_CLONE: 27};
const block = (code, fg, bg, extra = {}) => ({code, fg, bg, ...extra});

async function run(name, {file_name, initial, pass = "", columns = 80, rows = 25, steps}) {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "m2srv-"));
    const file = path.join(dir, file_name);
    if (initial) fs.writeFileSync(file, initial);
    const joint_path = await server.start_joint({file, pass, quiet: true, server_port: PORT, columns, rows});
    const clients = {};
    const log = {};
    for (const step of steps) {
        if (step.connect !== undefined) {
            const ws = new WebSocket(`ws://localhost:${PORT}${joint_path}`);
            clients[step.connect] = ws;
            log[step.connect] = [];
            ws.on("message", (m) => log[step.connect].push(JSON.parse(m.toString())));
            await new Promise((res, rej) => { ws.on("open", res); ws.on("error", rej); });
        } else if (step.send) {
            clients[step.client].send(JSON.stringify(step.send));
        } else if (step.close !== undefined) {
            clients[step.close].close();
        }
        await sleep(70);
    }
    for (const ws of Object.values(clients)) ws.close();
    await sleep(70);
    server.end_joint(joint_path);
    const final = fs.readFileSync(file);
    fs.writeFileSync(path.join(out, `${name}.initial`), initial || Buffer.alloc(0));
    fs.writeFileSync(path.join(out, `${name}.final`), final);
    fs.writeFileSync(path.join(out, `${name}.json`), JSON.stringify({name, file_name, has_initial: !!initial, pass, columns, rows, steps, expected: log}, null, 1));
    fs.rmSync(dir, {recursive: true, force: true});
    console.log(`${name}: ${Object.values(log).reduce((n, l) => n + l.length, 0)} messages`);
}

const connect = (id) => ({connect: id});
const join = (id, nick, group, pass) => ({client: id, send: {type: A.CONNECTED, data: {nick, group, ...(pass !== undefined ? {pass} : {})}}});
const send = (id, type, data) => ({client: id, send: {type, data}});

(async () => {
    await run("basic_ans", {file_name: "basic.ans", columns: 20, rows: 6, steps: [
        connect(0), join(0, "alice", "grp"),
        connect(1), join(1, "bob", ""),
        connect(2), {client: 2, send: {type: A.CONNECTED, data: {}}},
        send(0, A.DRAW, {x: 3, y: 2, block: block(65, 4, 1)}),
        send(0, A.DRAW, {x: 4, y: 2, block: block(66, 7, 0, {fg_rgb: {r: 10, g: 20, b: 30}, fg_idx: 99})}),
        send(1, A.DRAW, {x: 100, y: 2, block: block(67, 1, 1)}),
        send(1, A.DRAW, {x: 19, y: 5, block: block(219, 15, 8, {bg_rgb: {r: 1, g: 2, b: 3}})}),
        send(1, A.CHAT, {id: 1, nick: "bob", group: "", text: "hello there"}),
        send(0, A.CHAT, {id: 0, nick: "alice2", group: "g2", text: "renamed"}),
        send(0, A.STATUS, {id: 0, status: 1}),
        send(1, A.STATUS, {id: 1, status: 2}),
        send(0, A.SAUCE, {title: "T", author: "A", group: "G", comments: "line1\nline2"}),
        send(1, A.ICE_COLORS, {value: true}),
        send(0, A.USE_9PX_FONT, {value: true}),
        send(1, A.CHANGE_FONT, {font_name: "IBM EGA"}),
        send(0, A.CURSOR, {id: 0, x: 1, y: 2}),
        send(1, A.SELECTION, {id: 1, x: 1, y: 1}),
        send(0, A.OPERATION, {id: 0, x: 0, y: 0, columns: 2, rows: 1, blocks: []}),
        send(1, A.ROTATE, {id: 1}),
        send(0, 99, {anything: [1, 2, 3]}),
        send(0, A.SET_CANVAS_SIZE, {columns: 30, rows: 8}),
        send(0, A.DRAW, {x: 25, y: 7, block: block(90, 12, 3)}),
        send(2, A.DRAW, {x: 0, y: 0, block: block(71, 2, 0)}),
        connect(3), join(3, "carol", "late"),
        send(3, A.CHAT, {id: 3, nick: "carol", group: "late", text: "i am late"}),
        send(1, 5 + 16, {value: 1}),
        {close: 1},
        send(0, A.SET_CANVAS_SIZE, {columns: 10, rows: 4}),
        connect(4), join(4, "dave", "d"),
        {close: 0},
        send(3, A.CHAT, {id: 3, nick: "carol", group: "late", text: "alone"}),
    ]});

    await run("password", {file_name: "pw.ans", pass: "secret", columns: 10, rows: 3, steps: [
        connect(0), join(0, "mallory", "", "wrong"),
        connect(1), join(1, "alice", "", "secret"),
        connect(2), join(2, "nopass", ""),
        connect(3), {client: 3, send: {type: A.CONNECTED, data: {}}},
        send(1, A.DRAW, {x: 1, y: 1, block: block(65, 7, 0)}),
        send(1, A.CHAT, {id: 0, nick: "alice", group: "", text: "only members"}),
    ]});

    const seed = L.new_document({columns: 12, rows: 5});
    for (let i = 0; i < seed.data.length; i++) seed.data[i] = {code: 32 + (i % 90), fg: i % 16, bg: (i * 3) % 8};
    seed.data[7] = {code: 65, fg: 7, bg: 0, fg_rgb: {r: 255, g: 0, b: 128}, fg_idx: 200};
    seed.title = "Seeded"; seed.author = "Me"; seed.group = "Grp"; seed.comments = "hi";
    const seeded = path.join(os.tmpdir(), "m2-seed.ans");
    L.write_file(seed, seeded);
    await run("existing_ans", {file_name: "seeded.ans", initial: fs.readFileSync(seeded), steps: [
        connect(0), join(0, "alice", "grp"),
        send(0, A.DRAW, {x: 0, y: 0, block: block(88, 9, 1)}),
        connect(1), join(1, "bob", ""),
    ]});

    const cells = (n, f) => Array.from({length: n}, (_, i) => f(i));
    const frame_doc = (columns, rows, f) => L.compress({columns, rows, data: cells(columns * rows, f)});
    await run("animation", {file_name: "anim.mob", columns: 10, rows: 4, steps: [
        connect(0), join(0, "alice", "grp"),
        connect(1), join(1, "bob", ""),
        connect(2), {client: 2, send: {type: A.CONNECTED, data: {}}},
        send(0, A.DRAW, {x: 1, y: 1, block: block(65, 7, 0)}),
        send(0, A.FRAME_ADD, {after_idx: 0, scene_break: true}),
        send(0, A.FRAME_ADD, {after_idx: 1, scene_break: false}),
        send(0, A.FRAME_ADD, {after_idx: 7, scene_break: false}),
        send(1, A.FRAME_DRAW, {frame_idx: 1, x: 2, y: 2, block: block(66, 3, 4)}),
        send(1, A.FRAME_DRAW, {frame_idx: 2, x: 9, y: 3, block: block(67, 1, 2, {bg_rgb: {r: 5, g: 6, b: 7}})}),
        send(1, A.FRAME_DRAW, {frame_idx: 9, x: 0, y: 0, block: block(68, 1, 2)}),
        send(1, A.FRAME_DRAW, {frame_idx: 1, x: 10, y: 0, block: block(68, 1, 2)}),
        send(0, A.FRAME_META, {frame_idx: 1, delay_ms: 250, reveal: "wipe_down", scene_break: false}),
        send(0, A.FRAME_META, {frame_idx: 2, delay_ms: -5, reveal: "diagonal", scene_break: true}),
        send(0, A.FRAME_META, {frame_idx: 0, scene_break: false}),
        send(0, A.FRAME_META, {frame_idx: 9, delay_ms: 5}),
        send(1, A.FRAME_MOVE, {from: 2, drop_before: 0}),
        send(1, A.FRAME_MOVE, {from: 1, drop_before: 2}),
        send(1, A.FRAME_MOVE, {from: 1, drop_before: 1}),
        send(1, A.FRAME_MOVE, {from: 0, drop_before: 3}),
        send(0, A.FRAME_DELETE, {frame_idx: 0}),
        send(0, A.FRAME_DELETE, {frame_idx: 3}),
        send(0, A.FRAME_CLONE, {after_idx: 1, delay_ms: 40, frame_doc: frame_doc(10, 4, (i) => block(48 + (i % 10), i % 16, (i >> 2) % 8))}),
        send(0, A.FRAME_CLONE, {after_idx: 50, delay_ms: 40, frame_doc: frame_doc(10, 4, () => block(1, 1, 1))}),
        send(0, A.CHAT, {id: 0, nick: "alice", group: "grp", text: "animating"}),
        send(0, A.SAUCE, {title: "Anim", author: "me", group: "g", comments: ""}),
        connect(3), join(3, "carol", ""),
        connect(4), {client: 4, send: {type: A.CONNECTED, data: {}}},
        send(0, A.FRAME_DELETE, {frame_idx: 1}),
    ]});
    process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
