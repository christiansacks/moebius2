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
| ANSI encoder | next |
| BIN, XBin, Ctrl-A, TDF fonts, layers, `.mob` | planned |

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
```

## Licence

Apache-2.0. See `LICENSE` and `NOTICE`.
