//! Command logic for the `moebius2` tool, kept in a library so tests can call it in-process.

use libtextmode::document::{Document, EncodeOptions};
use libtextmode::formats::{self, Format};
use std::io::Write;
use std::path::Path;

pub const USAGE: &str = "\
moebius2-cli - convert, render and inspect text-mode art files

USAGE
  moebius2-cli convert [options] <input> <output>
  moebius2-cli info <input>
  moebius2-cli --help | --version

The format of each file comes from its extension:
  .ans (default)  ANSI           .bin  Binary Text       .xb   XBin
  .msg            Ctrl-A         .mob  Moebius native    .png/.apng  image (output only)
  .icy            IcyDraw (input only)

CONVERT OPTIONS
  --columns <n>    force the canvas width when reading an ANSI file
  --utf8           write ANSI as UTF-8 text (no SAUCE)
  --no-sauce       leave the SAUCE record out
  --16-colours     flatten 256-colour / true-colour cells to the 16-colour form
  --ice            write the SAUCE iCE-colours flag (and render iCE colours in PNGs)
";

fn load(path: &str, columns: Option<usize>) -> Result<Document, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    formats::read(&bytes, Format::from_path(Path::new(path)), columns)
        .map_err(|e| format!("{path}: {e}"))
}

pub fn convert(args: &[String]) -> Result<(), String> {
    let (mut columns, mut utf8, mut no_sauce, mut flat, mut ice) =
        (None, false, false, false, false);
    let mut files = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--columns" => {
                let v = it.next().ok_or("--columns needs a number")?;
                columns = Some(
                    v.parse::<usize>()
                        .ok()
                        .filter(|n| (1..=1000).contains(n))
                        .ok_or("--columns must be between 1 and 1000")?,
                );
            }
            "--utf8" => utf8 = true,
            "--no-sauce" => no_sauce = true,
            "--16-colours" | "--16-colors" => flat = true,
            "--ice" => ice = true,
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            _ => files.push(a.clone()),
        }
    }
    let [input, output] = files.as_slice() else {
        return Err("convert needs an input and an output file".into());
    };
    let mut doc = load(input, columns)?;
    if flat {
        doc.extended_colors = Some(false);
    }
    if ice {
        doc.ice_colors = true;
    }
    let options = EncodeOptions {
        save_without_sauce: no_sauce,
        utf8,
        date: formats::today(),
    };
    let bytes = formats::write(&doc, Format::from_path(Path::new(output)), &options)
        .map_err(|e| format!("{output}: {e}"))?;
    std::fs::write(output, bytes).map_err(|e| format!("cannot write {output}: {e}"))
}

pub fn info(args: &[String], out: &mut impl Write) -> Result<(), String> {
    let [input] = args else {
        return Err("info needs one input file".into());
    };
    let doc = load(input, None)?;
    let mut lines = vec![
        format!("size        {} x {}", doc.columns, doc.rows),
        format!("title       {}", doc.title),
        format!("author      {}", doc.author),
        format!("group       {}", doc.group),
        format!(
            "font        {}{}",
            doc.font_name,
            if doc.use_9px_font { " (9 pixel)" } else { "" }
        ),
        format!("iCE colours {}", if doc.ice_colors { "yes" } else { "no" }),
        format!(
            "colours     {}",
            if doc.has_extended_colors() {
                "extended (256 / true colour)"
            } else {
                "16"
            }
        ),
    ];
    if !doc.comments.is_empty() {
        lines.push(format!(
            "comments    {}",
            doc.comments.replace('\n', "\n            ")
        ));
    }
    if !doc.layers.is_empty() {
        lines.push(format!("layers      {}", doc.layers.len()));
    }
    if let Some(a) = &doc.animation {
        lines.push(format!(
            "animation   {} frames at {} fps",
            a.frames.len(),
            a.fps
        ));
    }
    for l in lines {
        writeln!(out, "{l}").map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Run one command line (without the program name). Output goes to `out`.
pub fn run(args: &[String], out: &mut impl Write) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("convert") => convert(&args[1..]),
        Some("info") => info(&args[1..], out),
        Some("--version" | "-V") => {
            writeln!(out, "moebius2-cli {}", env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())
        }
        Some("--help" | "-h") | None => write!(out, "{USAGE}").map_err(|e| e.to_string()),
        Some(other) => Err(format!("unknown command {other}; try --help")),
    }
}
