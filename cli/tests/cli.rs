//! Runs the command logic in-process (spawning the binary would not work under the qemu runners
//! the cross-architecture CI jobs use).

use std::path::{Path, PathBuf};

fn run(args: &[&str]) -> Result<String, String> {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let mut out = Vec::new();
    moebius2_cli::run(&args, &mut out)?;
    Ok(String::from_utf8_lossy(&out).to_string())
}

fn corpus(name: &str) -> String {
    let p: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../libtextmode/tests/corpus")
        .join(name);
    p.to_string_lossy().to_string()
}

fn out_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("moebius2-cli-test-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn converts_ansi_through_every_format_and_keeps_the_art() {
    let dir = out_dir("formats");
    let mut previous = corpus("syn_colours_16.ans");
    for ext in ["bin", "xb", "msg", "mob", "ans"] {
        let out = dir.join(format!("art.{ext}")).to_string_lossy().to_string();
        run(&["convert", &previous, &out])
            .unwrap_or_else(|e| panic!("convert to .{ext} failed: {e}"));
        assert!(std::fs::metadata(&out).unwrap().len() > 0);
        previous = out;
    }
    let text = String::from_utf8_lossy(&std::fs::read(&previous).unwrap()).to_string();
    assert!(
        text.contains('R') && text.contains('G') && text.contains('Y'),
        "{text:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn renders_png() {
    let dir = out_dir("png");
    let out = dir.join("art.png").to_string_lossy().to_string();
    run(&["convert", &corpus("syn_colours_16.ans"), &out]).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(&bytes[1..4], b"PNG");
    let img = libtextmode::png::decode(&bytes).unwrap();
    assert!(img.width >= 8 * 80 && img.height >= 16);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn info_and_columns_option() {
    let dir = out_dir("cols");
    let target = dir.join("wide.ans").to_string_lossy().to_string();
    run(&[
        "convert",
        "--columns",
        "132",
        &corpus("syn_override_132.ans"),
        &target,
    ])
    .unwrap();
    let info = run(&["info", &target]).unwrap();
    assert!(info.contains("size        132 x"), "{info}");
    assert!(run(&["info", &corpus("syn_colours_16.ans")])
        .unwrap()
        .contains("font        IBM VGA"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn errors_are_reported() {
    assert!(run(&["convert", "/no/such/file.ans", "/tmp/x.ans"])
        .unwrap_err()
        .contains("cannot read"));
    assert!(run(&["convert", "--columns", "0", "a", "b"]).is_err());
    assert!(run(&["convert", "--columns"]).is_err());
    assert!(run(&["convert", "--wat", "a", "b"])
        .unwrap_err()
        .contains("unknown option"));
    assert!(run(&["convert", "only-one"]).is_err());
    assert!(run(&["bogus"]).is_err());
    assert!(run(&["info"]).is_err());
}

#[test]
fn help_and_version() {
    assert!(run(&["--help"]).unwrap().contains("USAGE"));
    assert!(run(&[]).unwrap().contains("convert"));
    assert!(run(&["--version"]).unwrap().starts_with("moebius2-cli "));
}

#[test]
fn utf8_and_flat_colour_options() {
    let dir = out_dir("opts");
    let target = dir.join("t.ans").to_string_lossy().to_string();
    run(&["convert", "--utf8", &corpus("syn_colour_256.ans"), &target]).unwrap();
    assert!(String::from_utf8(std::fs::read(&target).unwrap()).is_ok());
    run(&[
        "convert",
        "--16-colours",
        &corpus("syn_colour_256.ans"),
        &target,
    ])
    .unwrap();
    let text = String::from_utf8_lossy(&std::fs::read(&target).unwrap()).to_string();
    assert!(
        !text.contains("38;5;") && !text.contains("48;5;"),
        "{text:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn converts_odd_width_xbin() {
    let dir = out_dir("odd-xbin");
    let input = dir.join("in.xb");
    let output = dir.join("out.xb");
    let file = b"XBIN\x1a\x03\x00\x01\x00\x10\x00A\x07B\x17C\x27";
    std::fs::write(&input, file).unwrap();
    run(&["convert", input.to_str().unwrap(), output.to_str().unwrap()]).unwrap();
    let doc = libtextmode::xbin::parse(&std::fs::read(&output).unwrap()).unwrap();
    assert_eq!((doc.columns, doc.rows), (3, 1));
    assert_eq!(doc.data, libtextmode::xbin::parse(file).unwrap().data);
    let bin = dir.join("out.bin");
    assert!(
        run(&["convert", input.to_str().unwrap(), bin.to_str().unwrap()])
            .unwrap_err()
            .contains("odd number of columns")
    );
    let _ = std::fs::remove_dir_all(dir);
}
