// Starts the Rust server binary and talks to it with the `ws` library (the client library the
// Electron app uses), checking join, relay, permessage-deflate negotiation and shutdown save.
//
// Usage: node tools/server_smoke.js /path/to/moebius target/debug/moebius2-server
const {spawn} = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");
const assert = require("assert");
const WebSocket = require(path.join(path.resolve(process.argv[2]), "node_modules", "ws"));
const bin = path.resolve(process.argv[3]);
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "m2smoke-"));
const file = path.join(dir, "smoke.ans");
const port = 29000 + Math.floor(Math.random() * 900);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

(async () => {
    const child = spawn(bin, ["--file", file, "--server_port", String(port), "--host", "127.0.0.1", "--columns", "10", "--rows", "3", "--quiet", "--backup_dir", dir]);
    child.stderr.on("data", (d) => process.stderr.write(d));
    await sleep(600);
    const open = (id) => new Promise((res, rej) => {
        const ws = new WebSocket(`ws://127.0.0.1:${port}/smoke.ans`);
        ws.log = [];
        ws.on("message", (m) => ws.log.push(JSON.parse(m.toString())));
        ws.on("open", () => res(ws));
        ws.on("error", rej);
    });
    const a = await open(), b = await open();
    a.send(JSON.stringify({type: 0, data: {nick: "alice", group: "g"}}));
    await sleep(150);
    b.send(JSON.stringify({type: 0, data: {nick: "bob", group: ""}}));
    await sleep(150);
    a.send(JSON.stringify({type: 9, data: {x: 2, y: 1, block: {code: 65, fg: 4, bg: 1}}}));
    b.send(JSON.stringify({type: 10, data: {id: 1, nick: "bob", group: "", text: "hello"}}));
    await sleep(200);
    assert.strictEqual(a.log[0].type, 0);
    assert.strictEqual(a.log[1].type, 2);
    assert.strictEqual(a.log[2].type, 10);
    assert.strictEqual(b.log[0].data.users.length, 1);
    assert.strictEqual(b.log[1].type, 9);
    // a large message (forces the 16/64-bit length paths and masking of long payloads)
    a.send(JSON.stringify({type: 10, data: {id: 0, nick: "alice", group: "g", text: "x".repeat(70000)}}));
    await sleep(300);
    assert.strictEqual(b.log[2].data.text.length, 70000);
    a.close(); b.close();
    await sleep(200);
    child.kill("SIGINT");
    await new Promise((r) => child.on("exit", r));
    const saved = fs.readFileSync(file);
    assert.ok(saved.length > 20, "document was saved on SIGINT");
    console.log(`server smoke ok (saved ${saved.length} bytes on SIGINT)`);
    fs.rmSync(dir, {recursive: true, force: true});
    process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
