# moebius2-rs

A portable Rust core for [Moebius²](https://github.com/christiansacks/moebius): an ANSI / ASCII
art editor. This repository is the start of a possible rewrite. It is a **private experiment**.

The aim is a dependency-free library that holds everything that isn't UI (file formats, SAUCE,
colour handling, layers, fonts), so the same code can later power a desktop app, a command-line
converter, a server and a WebAssembly build.

## Status

| Module | State |
| --- | --- |
| `sauce` | Read/write SAUCE records, with tests |
| `encodings` | CP437 <-> Unicode, checked against the JS implementation |
| `palette` | EGA, C64 and 256-colour palettes, checked against the JS implementation |
| `ansi` reader | Parser, column detection and 256/true-colour support; matches the JS parser on a 51-file corpus |
| `ansi_encode` | Legacy 16-colour, extended (256/true-colour) and UTF-8 export, plus the SAUCE trailer; matches the JS encoder on 204 outputs (4 variants x 51 files) |
| `binary_text`, `xbin`, `ctrla` | Readers and writers for BIN, XBin (incl. compression, fonts, palettes) and Ctrl-A; checked against the JS on 150 generated files plus hand-built edge cases |
| `layers`, `blend`, `mob`, `edit`, `json`, `zlib` | Layer compositing and blend modes, `.mob` files (own JSON + zlib, no dependencies), flips / rotate / insert / delete / scroll / resize, collaboration wire format; checked against the JS on 79 generated files and 38 operation cases |
| `tdf` | TheDraw font files: parser, font index, glyph-to-cells conversion; checked on 18 synthetic fonts (including malformed ones) |
| `render`, `png`, `font_table` | Software renderer (8/9 px cells, iCE and blink frames, true colour, C64 background) and PNG writer/reader; the 60 bitmap fonts from the legacy app are built in. Checked by pixel-level unit tests and by eye on the app's own artwork (the JS renderer needs a browser canvas, so it cannot serve as an oracle) |
| `formats`, CLI (`moebius2`) | Format dispatch by extension and a command-line tool: `convert` between ANSI / BIN / XBin / Ctrl-A / `.mob` / PNG, and `info` |
| `icy`, `zstd` | IcyDraw reader (v0 and v1 layouts) with a dependency-free Zstandard decoder (checked on 56 frames from node's zstd, checksums verified); 24 generated `.icy` files match the JS reader |
| `ansimation` | ESC[2J-separated frame detection and the stream writer with all reveal effects (instant, wipes, diagonal, starburst, scramble, checkerboard, inchworm, diff frames); 10 detection cases and 31 byte-exact streams match the JS |
| `png` APNG | `.apng` export: blink-off and blink-on frames, 300 ms each, looping (as the app's export); validated structurally and with ffprobe |
| `moebius2-wasm` | WebAssembly build with a dependency-free C ABI (`m2_alloc`, `m2_convert`, `m2_info`, `m2_result_*`, `m2_error_*`; extensions as text, SAUCE date passed in because wasm has no clock). A CI job builds the real `.wasm` and runs it under node (`tools/wasm_smoke.js`) |
| `web/` | Single-page browser demo (drop a file, see info and a rendered preview, save as any output format). CI uploads it with the wasm as the `browser-demo` artifact; serve that folder with any static server, e.g. `python3 -m http.server` |
| `moebius2-server` | Collaboration server, std only (own SHA-1, WebSocket framing, HTTP head parser, signal handling). Wire-compatible with the legacy Node server: 4 scripted multi-client sessions recorded from it (101 messages plus the saved documents) replay identically against the Rust joint logic; 7 real-socket tests and a run against the `ws` client library (`tools/server_smoke.js`) cover the transport. See `docs/server-protocol.md`. Run `cargo run -p moebius2-server -- --file art.ans --server_port 8000` |
| `.icy` writing | not planned: the legacy app has no writer either |

## Target platforms

CI builds and tests every target below. "Run" means the tests execute; "build" means it compiles.

| Platform | CI |
| --- | --- |
| Linux x86-64, Windows x86-64, macOS (Apple Silicon) | run |
| Windows 32-bit (`i686-pc-windows-msvc`) | run (native, under WOW64) |
| Linux arm64 / Raspberry Pi 64-bit | run (qemu) |
| Linux armv7 / Raspberry Pi 32-bit | run (qemu) |
| Linux 32-bit x86 | run |
| macOS Intel, Windows arm64, WebAssembly | build |

Rust itself needs Windows 10 or later for the standard Windows targets.

## Intentional differences from the JS parser

The parser reproduces the legacy behaviour, quirks included, so that existing art loads the same way
(for example `ESC[2J` and `ESC[K` are ignored, an empty parameter counts as `1`, and a jump like
`ESC[40;1H` only grows the canvas by one row per character drawn). A few things differ on purpose:

* A SAUCE record whose file size is `0` means "the whole file before the record", as the spec says.
  The JS code treats it as 128 bytes by mistake (`filesize = bytes.length = 128`).
* True-colour components above 255 are clamped to 255; the JS version keeps the raw number.
* A SAUCE file size larger than the file is clamped, instead of reading past the end.
* A cursor jump far beyond the buffer fills the gap with blanks; the JS version leaves undefined holes.
* A SAUCE title, author or group longer than its field is truncated; the JS writer throws a `RangeError`.
* Comments made only of blank lines write no comment block; the JS writer writes an empty one.
* XBin files are written with a single SAUCE record; the JS writer accidentally embedded a second one inside the cell data.
* XBin files with too little cell data read the missing cells as blanks; the JS leaves `undefined` holes.
* 46 font names in the legacy lookup table point at font files the app never shipped (for example `IBM VGA 720`); those fall back to IBM VGA instead of failing.
* `.icy` cells above U+00FF map back to CP437 (full block U+2588 becomes 219). The JS reader passed a string to the numeric lookup, so every such cell became code 0 and IcyDraw artwork lost its graphics.
* SAUCE dates use UTC; the JS used the local time zone.
* `.mob` files are compressed with the crate's own deflate (valid zlib, slightly larger than JS output).
* `scroll_canvas_down` no longer leaves a stray extra row behind the canvas, and insert/delete outside the canvas are no-ops (the JS wrote past the end).
* The 9-pixel font flag is read from bit 2 only, like the JS reader (the SAUCE spec uses two bits).

## Development

```
cargo test --workspace
cargo fmt --all
cargo clippy --all-targets --workspace -- -D warnings
```

### Fixtures

The tests compare the port against the original JavaScript implementation. The fixtures in
`libtextmode/tests/fixtures/` are generated from it:

```
node tools/gen_fixtures.js /path/to/moebius/app/libtextmode
python3 tools/gen_tables.py     # regenerates the Rust lookup tables from the fixtures
node tools/gen_ansi_oracle.js /path/to/moebius     # parser corpus + expected cell dumps
node tools/gen_encode_oracle.js /path/to/moebius   # encoder outputs for 4 variants per file
node tools/gen_formats_oracle.js /path/to/moebius  # BIN / XBin / Ctrl-A files and reader dumps
node tools/gen_doc_oracle.js /path/to/moebius      # .mob files, layer blending, edit operations
node tools/gen_tdf_oracle.js /path/to/moebius      # synthetic TheDraw fonts + index
node tools/gen_icy_oracle.js /path/to/moebius      # IcyDraw files (v0, v1, zstd)
node tools/gen_anim_oracle.js /path/to/moebius     # ansimation detection + streams
node tools/gen_server_oracle.js /path/to/moebius   # scripted sessions against the legacy server
node tools/server_smoke.js /path/to/moebius target/debug/moebius2-server   # ws client vs the Rust server
python3 tools/gen_font_table.py /path/to/moebius   # built-in fonts + name lookup
```

## Licence

Apache-2.0. See `LICENSE` and `NOTICE`.

## Command-line tool

```sh
cargo run -p moebius2-cli -- convert art.ans art.png          # render
cargo run -p moebius2-cli -- convert art.ans art.apng         # blinking animation
cargo run -p moebius2-cli -- convert art.ans art.xb           # any supported format pair
cargo run -p moebius2-cli -- convert --utf8 art.ans art.txt   # UTF-8 text
cargo run -p moebius2-cli -- convert --columns 132 wide.ans out.ans
cargo run -p moebius2-cli -- info art.ans
```

### Collaboration server: differences from the legacy server

* Messages from a connection that has not joined are ignored (the legacy server let any socket edit the document).
* `JOIN`, `LEAVE` and `REFUSED` are server-only; clients cannot forge them.
* Bad JSON, wrong field types, out-of-range or negative coordinates, bogus ids and absurd canvas sizes are ignored instead of crashing the process. `CHAT` and `STATUS` act on the sender's own connection, not on a client-supplied id.
* Frames over 16 MiB close the connection.
* `FRAME_CLONE` is checked against the real canvas size and relayed in compressed form (the legacy server relayed the payload after expanding it in place). `SET_CANVAS_SIZE` also resizes animation frames and extra layers.
* Changes are autosaved every 30 s as well as on shutdown and in the hourly backups; saves go through a temporary file.
* Log timestamps are UTC. Discord webhooks and TLS are not supported (use a reverse proxy for TLS).
