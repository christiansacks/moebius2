//! Sockets, threads, persistence: the part of the server that talks to the outside world.

use crate::joint::{Joint, Out, Target};
use crate::{signal, web, ws};
use libtextmode::document::{Document, EncodeOptions};
use libtextmode::formats::{self, Format};
use libtextmode::json::Value;
use libtextmode::layers::{make_layer, Animation, Frame};
use std::collections::HashMap;
use std::fs;
use std::io::{self, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const MAX_MESSAGE: usize = 16 * 1024 * 1024;
/// How long a connection may stay silent before it has joined.
const PRE_JOIN_TIMEOUT: Duration = Duration::from_secs(30);
const AUTOSAVE: Duration = Duration::from_secs(30);
const BACKUP: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Clone)]
pub struct Config {
    pub file: PathBuf,
    /// URL path of the joint, lower-case with a leading slash. Empty means "from the file name".
    pub path: String,
    pub pass: String,
    pub quiet: bool,
    pub columns: usize,
    pub rows: usize,
    pub backup_dir: PathBuf,
    pub web_root: PathBuf,
    pub fonts_dir: PathBuf,
    pub autosave: Duration,
    pub backup_every: Duration,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            file: PathBuf::from("./server.ans"),
            path: String::new(),
            pass: String::new(),
            quiet: false,
            columns: 80,
            rows: 25,
            backup_dir: PathBuf::from("./"),
            web_root: PathBuf::from("./server"),
            fonts_dir: PathBuf::from("./app/fonts"),
            autosave: AUTOSAVE,
            backup_every: BACKUP,
        }
    }
}

type Writer = Arc<Mutex<TcpStream>>;

struct Runtime {
    joint: Joint,
    writers: HashMap<usize, Writer>,
}

pub struct Server {
    shared: Arc<Shared>,
    listener: TcpListener,
}

struct Shared {
    rt: Mutex<Runtime>,
    config: Config,
    path: String,
    host: String,
    stop: AtomicBool,
}

fn format_of(file: &Path) -> Format {
    Format::from_path(file)
}

pub fn new_document(config: &Config) -> Document {
    let mut doc = Document::new(config.columns, config.rows);
    doc.date = formats::today();
    if format_of(&config.file) == Format::Mob {
        let mut layer = make_layer("Background", config.columns, config.rows);
        layer.data = doc.data.iter().map(|b| Some(*b)).collect();
        doc.layers = vec![layer.clone()];
        doc.animation = Some(Animation {
            fps: 8.0,
            frames: vec![Frame {
                delay_ms: 0.0,
                reveal: "inchworm".into(),
                scene_break: Some(Value::Bool(true)),
                layers: vec![layer],
            }],
        });
    }
    doc
}

fn encode(doc: &Document, file: &Path) -> io::Result<Vec<u8>> {
    let options = EncodeOptions {
        date: formats::today(),
        ..Default::default()
    };
    formats::write(doc, format_of(file), &options).map_err(|e| io::Error::other(e.to_string()))
}

/// Write via a temporary file so a crash never leaves a half-written document.
fn write_atomic(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut tmp = file.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, file)
}

fn timestamp(secs: u64) -> String {
    let d = formats::date_from_unix(secs);
    let t = secs % 86_400;
    format!(
        "{}-{}-{} {:02}:{:02}:{:02}",
        &d[..4],
        &d[4..6],
        &d[6..],
        t / 3600,
        t / 60 % 60,
        t % 60
    )
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn hostname() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .or_else(|_| fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()))
        .unwrap_or_else(|_| "localhost".into())
}

impl Shared {
    fn log(&self, ip: Option<&str>, text: &str) {
        if !self.config.quiet {
            match ip {
                Some(ip) => println!(
                    "{} {}{}: ({ip}) {text}",
                    timestamp(now_secs()),
                    self.host,
                    self.path
                ),
                None => println!(
                    "{} {}{}: {text}",
                    timestamp(now_secs()),
                    self.host,
                    self.path
                ),
            }
        }
    }

    fn save(&self, rt: &mut Runtime) {
        match encode(&rt.joint.doc, &self.config.file)
            .and_then(|b| write_atomic(&self.config.file, &b))
        {
            Ok(()) => {}
            Err(e) => self.log(
                None,
                &format!("could not save {}: {e}", self.config.file.display()),
            ),
        }
    }
}

fn send(writer: &Writer, text: &str) -> bool {
    let Ok(mut s) = writer.lock() else {
        return false;
    };
    if ws::write_frame(&mut *s, ws::TEXT, text.as_bytes()).is_err() {
        let _ = s.shutdown(std::net::Shutdown::Both);
        return false;
    }
    true
}

fn dispatch(rt: &Runtime, sender: &Writer, out: Vec<Out>) {
    for o in out {
        match o.to {
            Target::Sender => {
                send(sender, &o.text);
            }
            Target::Conn(id) => {
                if let Some(w) = rt.writers.get(&id) {
                    send(w, &o.text);
                }
            }
        }
    }
}

fn plain(stream: &mut TcpStream, status: &str, body: &str) {
    let _ = stream.write_all(&web::response(status, "text/plain", body.as_bytes()));
}

fn serve_connection(shared: Arc<Shared>, stream: TcpStream) {
    let ip = stream
        .peer_addr()
        .map(|a| a.ip().to_string())
        .unwrap_or_default();
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut buffered = BufReader::new(read_half);
    let Ok(req) = ws::read_request(&mut buffered) else {
        return;
    };
    let lower = percent_path(&req.path);
    let mut stream = stream;
    if !req.is_websocket_upgrade() || lower != shared.path {
        // Like the legacy server, unknown paths are simply dropped.
        if req.is_websocket_upgrade() {
            return;
        }
        plain(&mut stream, "404 Not Found", "Not Found");
        return;
    }
    let key = req
        .header("sec-websocket-key")
        .unwrap_or_default()
        .to_string();
    if stream
        .write_all(ws::handshake_response(&key).as_bytes())
        .is_err()
    {
        return;
    }
    // Until a connection has joined it may sit idle for only a short while, so silent sockets
    // cannot pile up threads and buffers; the limit is lifted once the join is accepted.
    let _ = stream.set_read_timeout(Some(PRE_JOIN_TIMEOUT));
    let writer: Writer = Arc::new(Mutex::new(stream));
    let mut reader = ws::Reader::new(buffered, MAX_MESSAGE);
    let mut id: Option<usize> = None;
    loop {
        match reader.next_event() {
            Ok(ws::Event::Text(text)) => {
                let Ok(mut rt) = shared.rt.lock() else { break };
                let reply = rt.joint.handle(id, &text);
                if let Some(new_id) = reply.joined {
                    id = Some(new_id);
                    rt.writers.insert(new_id, writer.clone());
                    if let Ok(s) = writer.lock() {
                        let _ = s.set_read_timeout(None);
                    }
                }
                dispatch(&rt, &writer, reply.out);
                for l in rt.joint.take_logs() {
                    shared.log(Some(&ip), &l);
                }
            }
            Ok(ws::Event::Ping(p)) => {
                if let Ok(mut s) = writer.lock() {
                    let _ = ws::write_frame(&mut *s, ws::PONG, &p);
                }
            }
            Ok(ws::Event::Pong) => {}
            Ok(ws::Event::Close) => {
                if let Ok(mut s) = writer.lock() {
                    let _ = ws::write_frame(&mut *s, ws::CLOSE, &[]);
                }
                break;
            }
            Err(_) => break,
        }
    }
    if let Some(my) = id {
        if let Ok(mut rt) = shared.rt.lock() {
            rt.writers.remove(&my);
            let out = rt.joint.leave(my);
            dispatch(&rt, &writer, out);
            for l in rt.joint.take_logs() {
                shared.log(Some(&ip), &l);
            }
        }
    }
    let _ = writer.lock().map(|s| s.shutdown(std::net::Shutdown::Both));
}

fn percent_path(p: &str) -> String {
    web::percent_decode(p)
        .unwrap_or_else(|| p.to_string())
        .to_lowercase()
}

fn housekeeping(shared: Arc<Shared>) {
    let mut last_save = Instant::now();
    let mut last_backup = Instant::now();
    let mut last_backup_bytes: Option<Vec<u8>> = None;
    while !shared.stop.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(200));
        if last_save.elapsed() >= shared.config.autosave {
            last_save = Instant::now();
            if let Ok(mut rt) = shared.rt.lock() {
                if rt.joint.take_dirty() {
                    shared.save(&mut rt);
                }
            }
        }
        if last_backup.elapsed() >= shared.config.backup_every {
            last_backup = Instant::now();
            let Ok(rt) = shared.rt.lock() else { continue };
            let Ok(bytes) = encode(&rt.joint.doc, &shared.config.file) else {
                continue;
            };
            drop(rt);
            if last_backup_bytes.as_ref() == Some(&bytes) {
                continue;
            }
            let stem = shared
                .config
                .file
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let ext = shared
                .config
                .file
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default();
            let ts = timestamp(now_secs())
                .replace(' ', "T")
                .replace([':', '-'], "");
            let ts = format!("{}-{}-{}T{}", &ts[..4], &ts[4..6], &ts[6..8], &ts[9..]);
            let name = shared.config.backup_dir.join(format!("{stem} - {ts}{ext}"));
            if fs::write(&name, &bytes).is_ok() {
                shared.log(None, &format!("saved backup as {}", name.display()));
                last_backup_bytes = Some(bytes);
            }
        }
    }
}

impl Server {
    /// Load (or create) the document and open the listening socket.
    pub fn bind(addr: &str, config: Config) -> io::Result<Server> {
        let file_name = config
            .file
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let path = if config.path.is_empty() {
            format!("/{}", file_name.to_lowercase())
        } else {
            format!("/{}", config.path.trim_start_matches('/').to_lowercase())
        };
        let (doc, created) = if config.file.exists() {
            let bytes = fs::read(&config.file)?;
            (
                formats::read(&bytes, format_of(&config.file), None)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?,
                false,
            )
        } else {
            let doc = new_document(&config);
            write_atomic(&config.file, &encode(&doc, &config.file)?)?;
            (doc, true)
        };
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        let host = hostname();
        let joint = Joint::new(doc, &config.pass);
        let shared = Arc::new(Shared {
            rt: Mutex::new(Runtime {
                joint,
                writers: HashMap::new(),
            }),
            config,
            path,
            host,
            stop: AtomicBool::new(false),
        });
        if created {
            shared.log(
                None,
                &format!("created new file: {}", shared.config.file.display()),
            );
        }
        let mode = if shared.rt.lock().is_ok_and(|r| r.joint.animation_mode()) {
            " (animation mode)"
        } else {
            ""
        };
        shared.log(None, &format!("started{mode}"));
        Ok(Server { shared, listener })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    pub fn path(&self) -> &str {
        &self.shared.path
    }

    /// A handle that makes `run` return.
    pub fn stopper(&self) -> impl Fn() + Send + Sync + 'static {
        let shared = self.shared.clone();
        move || shared.stop.store(true, Ordering::SeqCst)
    }

    /// Serve until stopped (or Ctrl-C when `handle_signals`), then save the document.
    pub fn run(self, handle_signals: bool) -> io::Result<()> {
        if handle_signals {
            signal::install();
        }
        let shared = self.shared.clone();
        let hk = thread::spawn({
            let s = shared.clone();
            move || housekeeping(s)
        });
        while !shared.stop.load(Ordering::SeqCst)
            && !(handle_signals && signal::shutdown_requested())
        {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let s = shared.clone();
                    thread::spawn(move || serve_connection(s, stream));
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(25))
                }
                Err(e) => return Err(e),
            }
        }
        shared.stop.store(true, Ordering::SeqCst);
        if let Ok(mut rt) = shared.rt.lock() {
            for w in rt.writers.values() {
                if let Ok(mut s) = w.lock() {
                    let _ = ws::write_frame(&mut *s, ws::CLOSE, &[]);
                    let _ = s.shutdown(std::net::Shutdown::Both);
                }
            }
            rt.writers.clear();
            shared.save(&mut rt);
        }
        let _ = hk.join();
        Ok(())
    }

    /// Serve the web client and the page for the joint's path on a second port.
    pub fn serve_web(&self, addr: &str) -> io::Result<SocketAddr> {
        let listener = TcpListener::bind(addr)?;
        let local = listener.local_addr()?;
        listener.set_nonblocking(true)?;
        let shared = self.shared.clone();
        thread::spawn(move || {
            while !shared.stop.load(Ordering::SeqCst) && !signal::shutdown_requested() {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let s = shared.clone();
                        thread::spawn(move || {
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                            let mut rd = BufReader::new(stream.try_clone().expect("clone"));
                            if let Ok(req) = ws::read_request(&mut rd) {
                                let body = if req.method == "GET" || req.method == "HEAD" {
                                    web::serve(
                                        &s.config.web_root,
                                        &s.config.fonts_dir,
                                        &s.path,
                                        &req.path,
                                    )
                                } else {
                                    web::response(
                                        "405 Method Not Allowed",
                                        "text/plain",
                                        b"Method Not Allowed",
                                    )
                                };
                                let _ = stream.write_all(&body);
                            }
                        });
                    }
                    Err(_) => thread::sleep(Duration::from_millis(25)),
                }
            }
        });
        Ok(local)
    }
}
