use moebius2_server::server::{Config, Server};
use std::path::PathBuf;
use std::time::Duration;

const HELP: &str = "moebius2-server - collaboration server for Moebius2

USAGE
  moebius2-server [options]

OPTIONS (also accepted as --name=value)
  --file <path>        document to serve; created if missing (default ./server.ans)
  --path <name>        URL path of the session (default: the file name)
  --pass <password>    password for named users (default: none)
  --server_port <n>    WebSocket port (default 8000)
  --host <address>     address to listen on (default 0.0.0.0)
  --columns <n> --rows <n>   size of a newly created document (default 80x25)
  --quiet              no log output
  --web                also serve the web client
  --web_port <n>       port for --web (default 80)
  --web_root <dir>     web client files (default ./server)
  --fonts_dir <dir>    fonts for the web client (default ./app/fonts)
  --backup_dir <dir>   where hourly backups go (default ./)
  --discord <url>      not supported; ignored with a warning
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut opts = std::collections::HashMap::<String, String>::new();
    let mut i = 0;
    while i < args.len() {
        let Some(name) = args[i].strip_prefix("--") else {
            eprintln!("unexpected argument: {}\n\n{HELP}", args[i]);
            std::process::exit(2);
        };
        if name == "help" {
            print!("{HELP}");
            return;
        }
        if let Some((k, v)) = name.split_once('=') {
            opts.insert(k.to_string(), v.to_string());
        } else if matches!(name, "quiet" | "web") {
            opts.insert(name.to_string(), "true".into());
        } else if let Some(v) = args.get(i + 1) {
            opts.insert(name.to_string(), v.clone());
            i += 1;
        } else {
            eprintln!("--{name} needs a value");
            std::process::exit(2);
        }
        i += 1;
    }
    let num = |k: &str, d: usize| -> usize {
        opts.get(k).map_or(d, |v| {
            v.parse().unwrap_or_else(|_| {
                eprintln!("--{k} must be a number");
                std::process::exit(2)
            })
        })
    };
    let mut config = Config::default();
    if let Some(f) = opts.get("file") {
        config.file = PathBuf::from(f);
    }
    // Like the legacy server, the joint is at "/" unless --path says otherwise, so clients can
    // connect with just host:port.
    config.path = opts.get("path").cloned().unwrap_or_else(|| "/".to_string());
    config.pass = opts.get("pass").cloned().unwrap_or_default();
    config.quiet = opts.contains_key("quiet");
    config.columns = num("columns", 80).clamp(1, 65535);
    config.rows = num("rows", 25).clamp(1, 65535);
    if let Some(d) = opts.get("backup_dir") {
        config.backup_dir = PathBuf::from(d);
    }
    if let Some(d) = opts.get("web_root") {
        config.web_root = PathBuf::from(d);
    }
    if let Some(d) = opts.get("fonts_dir") {
        config.fonts_dir = PathBuf::from(d);
    }
    config.autosave = Duration::from_secs(30);
    if opts.get("discord").is_some_and(|d| !d.is_empty()) {
        eprintln!("warning: Discord webhooks are not supported by this server; ignoring --discord");
    }
    let host = opts
        .get("host")
        .cloned()
        .unwrap_or_else(|| "0.0.0.0".into());
    let addr = format!("{host}:{}", num("server_port", 8000));
    let server = match Server::bind(&addr, config) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("could not start: {e}");
            std::process::exit(1);
        }
    };
    if opts.contains_key("web") {
        let web_addr = format!("{host}:{}", num("web_port", 80));
        match server.serve_web(&web_addr) {
            Ok(a) => println!("Started webserver on port {}", a.port()),
            Err(e) => {
                eprintln!("could not start the web server: {e}");
                std::process::exit(1);
            }
        }
    }
    println!("{}: started", server.path());
    if let Err(e) = server.run(true) {
        eprintln!("server error: {e}");
        std::process::exit(1);
    }
}
