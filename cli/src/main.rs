//! `moebius2-cli`: convert, render and inspect text-mode art files.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match moebius2_cli::run(&args, &mut std::io::stdout()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("moebius2-cli: {e}");
            ExitCode::from(1)
        }
    }
}
