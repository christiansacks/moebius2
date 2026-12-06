// Loads the wasm build and converts a tiny ANSI file through the C ABI.
// Usage: node tools/wasm_smoke.js target/wasm32-unknown-unknown/release/moebius2_wasm.wasm
const fs = require("fs");
const assert = require("assert");
(async () => {
    const {instance} = await WebAssembly.instantiate(fs.readFileSync(process.argv[2]), {});
    const x = instance.exports;
    const put = (bytes) => { const p = x.m2_alloc(bytes.length); new Uint8Array(x.memory.buffer, p, bytes.length).set(bytes); return [p, bytes.length]; };
    const enc = (s) => put(new TextEncoder().encode(s));
    const read = (p, n) => Buffer.from(new Uint8Array(x.memory.buffer, p, n));
    const input = put(Buffer.from("\x1b[1;31mHello\x1b[0m world\r\n", "latin1"));

    let [ie, il] = enc("ans"), [oe, ol] = enc("png"), [d, dl] = enc("20260101");
    assert.strictEqual(x.m2_convert(...input, ie, il, oe, ol, d, dl, 0), 0);
    const png = read(x.m2_result_ptr(), x.m2_result_len());
    assert.strictEqual(png.subarray(1, 4).toString(), "PNG");

    assert.strictEqual(x.m2_info(...input, ie, il, 0), 0);
    const info = JSON.parse(read(x.m2_result_ptr(), x.m2_result_len()).toString());
    assert.strictEqual(info.columns, 80);

    const bad = put(Buffer.from("junk"));
    const [ce, cl] = enc("icy");
    assert.strictEqual(x.m2_info(...bad, ce, cl, 0), 1);
    assert.ok(x.m2_error_len() > 0);
    console.log(`wasm ok: png ${png.length} bytes, info ${JSON.stringify(info)}`);
})();
