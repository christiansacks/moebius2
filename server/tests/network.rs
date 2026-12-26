//! End-to-end tests over real sockets: handshake, relaying, hardening against bad input, saving on
//! shutdown and the web client. Everything runs in-process (no child binaries).

use libtextmode::formats::{self, Format};
use libtextmode::json::{self, Value};
use moebius2_server::server::{Config, Server};
use moebius2_server::ws;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::thread::{self, JoinHandle};
use std::time::Duration;

struct Running {
    addr: SocketAddr,
    dir: PathBuf,
    file: PathBuf,
    stop: Box<dyn Fn() + Send + Sync>,
    handle: Option<JoinHandle<()>>,
}

impl Running {
    fn start(name: &str, tweak: impl FnOnce(&mut Config)) -> Running {
        let dir = std::env::temp_dir().join(format!("m2net-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("art.ans");
        let mut config = Config {
            file: file.clone(),
            quiet: true,
            columns: 10,
            rows: 4,
            backup_dir: dir.clone(),
            web_root: dir.join("www"),
            fonts_dir: dir.join("fonts"),
            ..Default::default()
        };
        tweak(&mut config);
        let server = Server::bind("127.0.0.1:0", config).unwrap();
        let addr = server.local_addr().unwrap();
        let stop = Box::new(server.stopper());
        let handle = Some(thread::spawn(move || server.run(false).unwrap()));
        Running {
            addr,
            dir,
            file,
            stop,
            handle,
        }
    }

    fn shutdown(&mut self) {
        (self.stop)();
        if let Some(h) = self.handle.take() {
            h.join().unwrap();
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.shutdown();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

struct Client {
    s: TcpStream,
}

impl Client {
    fn connect(addr: SocketAddr, path: &str) -> Client {
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n").unwrap();
        let mut head = Vec::new();
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            s.read_exact(&mut b).expect("handshake response");
            head.push(b[0]);
        }
        let head = String::from_utf8(head).unwrap();
        assert!(head.starts_with("HTTP/1.1 101"), "{head}");
        assert!(head.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="), "{head}");
        Client { s }
    }

    fn send_raw(&mut self, opcode: u8, payload: &[u8]) {
        self.s
            .write_all(&ws::client_frame(opcode, true, payload, [7, 1, 9, 3]))
            .unwrap();
    }

    fn send(&mut self, ty: u32, data: &str) {
        self.send_raw(
            ws::TEXT,
            format!("{{\"type\":{ty},\"data\":{data}}}").as_bytes(),
        );
    }

    /// Next frame as (opcode, payload); `None` on EOF, reset, or timeout.
    fn frame(&mut self) -> Option<(u8, Vec<u8>)> {
        let mut h = [0u8; 2];
        self.s.read_exact(&mut h).ok()?;
        let mut len = usize::from(h[1] & 0x7f);
        if len == 126 {
            let mut b = [0u8; 2];
            self.s.read_exact(&mut b).ok()?;
            len = usize::from(u16::from_be_bytes(b));
        } else if len == 127 {
            let mut b = [0u8; 8];
            self.s.read_exact(&mut b).ok()?;
            len = u64::from_be_bytes(b) as usize;
        }
        let mut p = vec![0u8; len];
        self.s.read_exact(&mut p).ok()?;
        Some((h[0] & 0x0f, p))
    }

    fn msg(&mut self) -> Option<Value> {
        loop {
            match self.frame()? {
                (ws::TEXT, p) => return json::parse(&String::from_utf8(p).unwrap()).ok(),
                (ws::CLOSE, _) => return None,
                _ => {}
            }
        }
    }

    fn expect(&mut self, ty: f64) -> Value {
        let m = self.msg().expect("a message");
        assert_eq!(
            m.get("type").and_then(Value::as_f64),
            Some(ty),
            "{}",
            json::write(&m)
        );
        m.get("data").cloned().unwrap_or(Value::Null)
    }

    fn quiet(&mut self) -> bool {
        self.s
            .set_read_timeout(Some(Duration::from_millis(250)))
            .unwrap();
        let r = self.frame().is_none();
        self.s
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        r
    }
}

fn join(c: &mut Client, nick: &str) -> Value {
    c.send(0, &format!("{{\"nick\":\"{nick}\",\"group\":\"g\"}}"));
    c.expect(0.0)
}

#[test]
fn two_users_draw_chat_and_the_document_is_saved_on_shutdown() {
    let mut srv = Running::start("flow", |_| {});
    let mut a = Client::connect(srv.addr, "/ART.ans");
    let hello = join(&mut a, "alice");
    assert_eq!(hello.get("id").and_then(Value::as_f64), Some(0.0));
    let mut b = Client::connect(srv.addr, "/art.ans");
    let hello = join(&mut b, "bob");
    assert_eq!(
        hello
            .get("users")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(1)
    );
    a.expect(2.0); // JOIN bob

    a.send(9, r#"{"x":3,"y":1,"block":{"code":65,"fg":4,"bg":1}}"#);
    let d = b.expect(9.0);
    assert_eq!(d.get("x").and_then(Value::as_f64), Some(3.0));
    b.send(10, r#"{"id":1,"nick":"bob","group":"g","text":"hi"}"#);
    assert_eq!(
        a.expect(10.0).get("text").and_then(Value::as_str),
        Some("hi")
    );

    drop(b);
    assert_eq!(a.expect(3.0).get("id").and_then(Value::as_f64), Some(1.0)); // LEAVE
    srv.shutdown();
    let saved = formats::read(&fs::read(&srv.file).unwrap(), Format::Ansi, None).unwrap();
    assert_eq!(saved.data[13].code, 65);
}

#[test]
fn ping_is_answered_and_close_is_echoed() {
    let srv = Running::start("ping", |_| {});
    let mut c = Client::connect(srv.addr, "/art.ans");
    c.send_raw(ws::PING, b"abc");
    assert_eq!(c.frame(), Some((ws::PONG, b"abc".to_vec())));
    c.send_raw(ws::CLOSE, b"");
    assert_eq!(c.frame().map(|f| f.0), Some(ws::CLOSE));
}

#[test]
fn unknown_paths_and_plain_http() {
    let srv = Running::start("paths", |_| {});
    let mut c = TcpStream::connect(srv.addr).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(c, "GET / HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let mut body = String::new();
    c.read_to_string(&mut body).unwrap();
    assert!(body.starts_with("HTTP/1.1 404"), "{body}");

    let mut c = TcpStream::connect(srv.addr).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(c, "GET /nope HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: abc\r\n\r\n").unwrap();
    let mut rest = Vec::new();
    assert_eq!(
        c.read_to_end(&mut rest).unwrap(),
        0,
        "unknown joint path is dropped like the legacy server"
    );
}

#[test]
fn password_is_enforced_for_named_users_only() {
    let srv = Running::start("pass", |c| c.pass = "secret".into());
    let mut bad = Client::connect(srv.addr, "/art.ans");
    bad.send(0, r#"{"nick":"eve","group":"","pass":"nope"}"#);
    bad.expect(1.0);
    bad.send(9, r#"{"x":0,"y":0,"block":{"code":66,"fg":1,"bg":1}}"#);
    assert!(bad.quiet(), "a refused client must not be able to draw");
    let mut ok = Client::connect(srv.addr, "/art.ans");
    ok.send(0, r#"{"nick":"al","group":"","pass":"secret"}"#);
    ok.expect(0.0);
    let mut guest = Client::connect(srv.addr, "/art.ans");
    guest.send(0, "{}");
    guest.expect(0.0);
    ok.expect(2.0); // the guest's arrival is announced
                    // A guest joined without the password, so it may watch but not change anything.
    guest.send(9, r#"{"x":0,"y":0,"block":{"code":66,"fg":1,"bg":1}}"#);
    guest.send(10, r#"{"id":2,"nick":"eve","text":"hi"}"#);
    guest.send(16, r#"{"columns":10,"rows":10}"#);
    assert!(
        ok.quiet(),
        "a guest must not be able to draw, chat or resize"
    );
}

#[test]
fn bad_input_never_takes_the_server_down() {
    let srv = Running::start("hostile", |_| {});
    let mut a = Client::connect(srv.addr, "/art.ans");
    join(&mut a, "alice");
    let mut watcher = Client::connect(srv.addr, "/art.ans");
    join(&mut watcher, "watcher");
    a.expect(2.0);

    // Not joined yet: ignored, and spoofed server-only codes are never relayed.
    let mut lurker = Client::connect(srv.addr, "/art.ans");
    lurker.send(9, r#"{"x":0,"y":0,"block":{"code":88,"fg":1,"bg":1}}"#);
    lurker.send(2, r#"{"id":9,"nick":"fake"}"#);
    lurker.send(10, r#"{"id":0,"nick":"x","text":"spoof"}"#);
    // Garbage from a joined client: bad JSON, wrong types, out-of-range ids, huge numbers.
    a.send_raw(ws::TEXT, b"{not json");
    a.send_raw(ws::TEXT, b"[]");
    a.send(10, r#"{"id":99999,"nick":1,"text":5}"#);
    a.send(11, r#"{"id":-4,"status":"x"}"#);
    a.send(9, r#"{"x":-1,"y":0,"block":{"code":65,"fg":1,"bg":1}}"#);
    a.send(9, r#"{"x":1e300,"y":0,"block":{"code":65,"fg":1,"bg":1}}"#);
    a.send(9, r#"{"x":1,"y":1,"block":{"code":"A","fg":1,"bg":1}}"#);
    a.send(16, r#"{"columns":4000000000,"rows":4000000000}"#);
    a.send(16, r#"{"columns":0,"rows":0}"#);
    a.send(3, r#"{"id":1}"#);
    assert!(watcher.quiet(), "nothing above may reach other users");
    // A real message afterwards still works.
    a.send(
        10,
        r#"{"id":0,"nick":"alice","group":"g","text":"still here"}"#,
    );
    assert_eq!(
        watcher.expect(10.0).get("text").and_then(Value::as_str),
        Some("still here")
    );

    // An unmasked frame and an oversized one only end that connection.
    let mut rude = Client::connect(srv.addr, "/art.ans");
    rude.s.write_all(&[0x81, 0x02, b'h', b'i']).unwrap();
    assert!(rude.frame().is_none());
    let mut c = Client::connect(srv.addr, "/art.ans");
    join(&mut c, "carol");
    assert_eq!(
        a.expect(2.0).get("nick").and_then(Value::as_str),
        Some("carol")
    );
}

#[test]
fn autosave_writes_changes_without_waiting_for_shutdown() {
    let srv = Running::start("autosave", |c| c.autosave = Duration::from_millis(300));
    let mut a = Client::connect(srv.addr, "/art.ans");
    join(&mut a, "alice");
    a.send(9, r#"{"x":0,"y":0,"block":{"code":90,"fg":2,"bg":0}}"#);
    for _ in 0..40 {
        thread::sleep(Duration::from_millis(100));
        let doc = formats::read(&fs::read(&srv.file).unwrap(), Format::Ansi, None).unwrap();
        if doc.data[0].code == 90 {
            return;
        }
    }
    panic!("autosave never wrote the change");
}

#[test]
fn web_client_is_served_on_its_own_port() {
    let srv_dir = std::env::temp_dir().join(format!("m2net-web-{}", std::process::id()));
    let _ = fs::remove_dir_all(&srv_dir);
    fs::create_dir_all(srv_dir.join("www")).unwrap();
    fs::write(srv_dir.join("www/index.html"), "<h1>client</h1>").unwrap();
    let config = Config {
        file: srv_dir.join("w.ans"),
        quiet: true,
        web_root: srv_dir.join("www"),
        backup_dir: srv_dir.clone(),
        ..Default::default()
    };
    let server = Server::bind("127.0.0.1:0", config).unwrap();
    let web = server.serve_web("127.0.0.1:0").unwrap();
    let stop = server.stopper();
    let h = thread::spawn(move || server.run(false).unwrap());
    let get = |p: &str| {
        let mut s = TcpStream::connect(web).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(s, "GET {p} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    };
    assert!(get("/w.ans").contains("<h1>client</h1>"));
    assert!(get("/").starts_with("HTTP/1.1 404"));
    assert!(get("/../w.ans").starts_with("HTTP/1.1 404"));
    stop();
    h.join().unwrap();
    let _ = fs::remove_dir_all(&srv_dir);
}
