# Changelog

Versions are shared by every crate in the workspace.

## 2.0.0-beta.2 (2026-12-08)

- **Added:** "New Version Available" button on the start screen, with Preferences for turning the
  check off and choosing the Release or Beta update channel (a beta build defaults to Beta).

## 2.0.0-beta.1 (2026-12-08)

First public beta of the native Moebius²: an egui editor, a collaboration client and server, and a
command-line converter, all written in Rust. Same file formats, tools, key bindings and collaboration
protocol as the Electron 1.x app.

- **Added:** release packaging: `packaging/package.sh` and a tag-triggered release workflow that
  builds Linux (x86-64, arm64), Windows (64-bit and 32-bit) and macOS (universal) archives and opens a draft release.
  The editor has a window icon, and the Windows build embeds the icon and has no console window.
- **Changed:** the editor's executable is now `moebius2` (was `moebius2-gui`) and the command-line
  converter is `moebius2-cli` (was `moebius2`).
- **Added:** 32-bit Windows (`windows-x86`) and Linux arm64 builds.
- **Fixed:** `moebius2-server` served the joint at `/<file name>` unless `--path` was given, so a
  client connecting to plain `host:port` was refused. The default is now `/`, as in the legacy server.

## 0.2.0

Feature parity with the legacy JavaScript `libtextmode`, plus new front ends.

- **Added:** TheDraw fonts (`tdf`), layers and `.mob` files, editing operations, software rendering
  with PNG and APNG export, the `moebius2` command-line tool.
- **Added:** `.icy` (IcyDraw) reader for the v0 and v1 layouts, with a dependency-free Zstandard
  decoder (checksums verified).
- **Added:** ANSI animation (ansimation): frame detection and the stream writer with every reveal
  effect and differential frames.
- **Added:** `moebius2-wasm` (WebAssembly build with a C ABI) and a browser demo.
- **Added:** `moebius2-server`, a collaboration server compatible with the app's clients. Tested
  against scripted sessions recorded from the Node server, over real sockets, and with the real
  Moebius client (chat, drawing tools, 256 colours, canvas resize, two clients, animation mode).
- **Fixed (differs from the JS, documented in docs/DEVELOPMENT.md):** `.icy` cells above U+00FF map back to
  CP437; scroll-down stray row; single SAUCE record in XBin; the server ignores bad input instead of
  crashing.

## 0.1.0

First version: SAUCE, CP437, palettes, ANSI reader and writer, BIN, XBin, Ctrl-A.
