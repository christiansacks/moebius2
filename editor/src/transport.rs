//! A plain `ws://` client for the collaboration protocol, on the standard library only.
//!
//! [`Session`] ties a socket to an [`Editor`]: call [`Session::pump`] once per turn of the event
//! loop and it delivers incoming frames, runs the idle timers and sends whatever the editor
//! has queued.

use crate::Editor;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const DEFAULT_PORT: u16 = 8000;
const TEXT: u8 = 0x1;
const CLOSE: u8 = 0x8;
const PING: u8 = 0x9;
const PONG: u8 = 0xA;

/// What arrived from the server.
#[derive(Debug, PartialEq, Eq)]
pub enum NetEvent {
    Text(String),
    Closed,
}

/// Split `host[:port][/path]` the way the legacy client does (port defaults to 8000).
pub fn parse_server(server: &str) -> Option<(String, u16, String)> {
    let end = |s: &str, stops: &[char]| s.find(stops).unwrap_or(s.len());
    let host_end = end(server, &['/', ':']);
    let host = &server[..host_end];
    if host.is_empty() {
        return None;
    }
    let mut rest = &server[host_end..];
    let mut port = DEFAULT_PORT;
    if let Some(r) = rest.strip_prefix(':') {
        let digits = r.len() - r.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits > 0 {
            port = r[..digits].parse().ok()?;
        }
        rest = &r[digits..];
    }
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let path = &rest[..end(rest, &['/'])];
    Some((host.to_string(), port, path.to_string()))
}

/// JavaScript's `encodeURI` for the characters that can appear in a joint name.
fn encode_uri(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'();/?:@&=+$,#".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub struct Transport {
    writer: Arc<Mutex<TcpStream>>,
    rx: Receiver<NetEvent>,
    mask_state: u32,
}

impl Transport {
    /// Connect to `host[:port][/path]` and complete the WebSocket handshake.
    pub fn connect(server: &str) -> io::Result<Transport> {
        let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidInput, m.to_string());
        let (host, port, path) = parse_server(server).ok_or_else(|| bad("bad server address"))?;
        let mut stream = TcpStream::connect((encode_uri(&host).as_str(), port))?;
        stream.set_nodelay(true).ok();
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.subsec_nanos() | 1);
        let key = base64(&{
            let mut k = [0u8; 16];
            let mut s = seed;
            for b in &mut k {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                *b = s as u8;
            }
            k
        });
        write!(
            stream,
            "GET /{} HTTP/1.1\r\nHost: {}:{}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: {}\r\nSec-WebSocket-Version: 13\r\n\r\n",
            encode_uri(&path),
            host,
            port,
            key
        )?;
        // Read the response head byte by byte so nothing after it is consumed.
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if stream.read(&mut byte)? == 0 || head.len() > 16 * 1024 {
                return Err(bad("connection closed during handshake"));
            }
            head.push(byte[0]);
        }
        if !head.starts_with(b"HTTP/1.1 101") {
            return Err(bad("server refused the WebSocket upgrade"));
        }
        let writer = Arc::new(Mutex::new(stream.try_clone()?));
        let (tx, rx) = channel();
        let pong_writer = writer.clone();
        thread::spawn(move || {
            let mut stream = stream;
            let mut message: Vec<u8> = Vec::new();
            while let Ok((fin, opcode, payload)) = read_frame(&mut stream) {
                match opcode {
                    CLOSE => break,
                    PING => {
                        let f = frame(PONG, &payload, [1, 2, 3, 4]);
                        if pong_writer.lock().unwrap().write_all(&f).is_err() {
                            break;
                        }
                    }
                    PONG => {}
                    _ => {
                        message.extend_from_slice(&payload);
                        if fin {
                            let bytes = std::mem::take(&mut message);
                            if let Ok(t) = String::from_utf8(bytes) {
                                if tx.send(NetEvent::Text(t)).is_err() {
                                    return;
                                }
                            }
                        }
                    }
                }
            }
            let _ = tx.send(NetEvent::Closed);
        });
        Ok(Transport {
            writer,
            rx,
            mask_state: seed,
        })
    }

    pub fn send(&mut self, text: &str) -> io::Result<()> {
        self.mask_state ^= self.mask_state << 13;
        self.mask_state ^= self.mask_state >> 17;
        self.mask_state ^= self.mask_state << 5;
        let f = frame(TEXT, text.as_bytes(), self.mask_state.to_le_bytes());
        self.writer.lock().unwrap().write_all(&f)
    }

    /// Everything that has arrived since the last call.
    pub fn poll(&mut self) -> Vec<NetEvent> {
        self.rx.try_iter().collect()
    }

    /// Wait up to `timeout` for the next event.
    pub fn wait(&mut self, timeout: Duration) -> Option<NetEvent> {
        self.rx.recv_timeout(timeout).ok()
    }
}

fn read_frame(r: &mut impl Read) -> io::Result<(bool, u8, Vec<u8>)> {
    let mut h = [0u8; 2];
    r.read_exact(&mut h)?;
    let len = match h[1] & 0x7F {
        126 => {
            let mut b = [0u8; 2];
            r.read_exact(&mut b)?;
            u16::from_be_bytes(b) as usize
        }
        127 => {
            let mut b = [0u8; 8];
            r.read_exact(&mut b)?;
            u64::from_be_bytes(b) as usize
        }
        n => n as usize,
    };
    if len > 64 * 1024 * 1024 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    let mut mask = [0u8; 4];
    let masked = h[1] & 0x80 != 0;
    if masked {
        r.read_exact(&mut mask)?;
    }
    let mut payload = vec![0u8; len];
    r.read_exact(&mut payload)?;
    if masked {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
    }
    Ok((h[0] & 0x80 != 0, h[0] & 0x0F, payload))
}

/// A masked client frame.
fn frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut f = vec![0x80 | opcode];
    match payload.len() {
        n if n < 126 => f.push(0x80 | n as u8),
        n if n <= 0xFFFF => {
            f.push(0x80 | 126);
            f.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            f.push(0x80 | 127);
            f.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    f.extend_from_slice(&mask);
    f.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    f
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |a, (i, b)| a | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// An editor's connection to a collaboration server.
pub struct Session {
    transport: Transport,
    closed: bool,
}

impl Session {
    /// Join `server` (`host[:port][/path]`). On failure the editor gets a
    /// `doc.unable_to_connect` note and the error is returned.
    pub fn connect(
        editor: &mut Editor,
        server: &str,
        nick: &str,
        group: &str,
        pass: &str,
    ) -> io::Result<Session> {
        editor.collab_connect(nick, group);
        match Transport::connect(server) {
            Ok(transport) => {
                if let Some(c) = editor.collab.as_mut() {
                    c.open(pass);
                }
                let mut s = Session {
                    transport,
                    closed: false,
                };
                s.send_queued(editor);
                Ok(s)
            }
            Err(e) => {
                editor.collab_note("doc.unable_to_connect", vec![]);
                Err(e)
            }
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// One turn of the event loop: deliver what arrived, run timers, send what is queued.
    pub fn pump(&mut self, editor: &mut Editor, now_ms: u64) {
        editor.collab_set_time(now_ms);
        for ev in self.transport.poll() {
            match ev {
                NetEvent::Text(t) => editor.collab_receive(&t),
                NetEvent::Closed => {
                    if !self.closed {
                        self.closed = true;
                        editor.collab_closed();
                    }
                }
            }
        }
        editor.collab_tick(now_ms);
        editor.flush_deferred();
        self.send_queued(editor);
    }

    fn send_queued(&mut self, editor: &mut Editor) {
        let Some(c) = editor.collab.as_mut() else {
            return;
        };
        for text in std::mem::take(&mut c.sent) {
            if self.transport.send(&text).is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_addresses_parse_like_the_legacy_client() {
        let p = |s| parse_server(s);
        assert_eq!(p("localhost"), Some(("localhost".into(), 8000, "".into())));
        assert_eq!(
            p("a.b:9000/room"),
            Some(("a.b".into(), 9000, "room".into()))
        );
        assert_eq!(
            p("a.b/room/extra"),
            Some(("a.b".into(), 8000, "room".into()))
        );
        assert_eq!(p("a.b:/x"), Some(("a.b".into(), 8000, "x".into())));
        assert_eq!(p(""), None);
    }

    #[test]
    fn base64_matches_rfc_examples() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }
}
