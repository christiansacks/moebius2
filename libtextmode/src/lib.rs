//! Portable text-mode art core for Moebius².
//!
//! No UI, no I/O, no dependencies: everything here works on byte slices so the
//! same code can run in a desktop app, a command-line tool, a server or WebAssembly.

mod cp437_reverse;
mod cp437_table;
mod font_table;
mod palette_tables;

pub mod ansi;
pub mod ansi_encode;
pub mod ansimation;
pub mod binary_text;
pub mod blend;
pub mod ctrla;
pub mod document;
pub mod edit;
pub mod encodings;
pub mod formats;
pub mod icy;
pub mod json;
pub mod layers;
pub mod mob;
pub mod palette;
pub mod png;
pub mod render;
pub mod sauce;
pub mod tdf;
pub mod xbin;
pub mod zip;
pub mod zlib;
pub mod zstd;
