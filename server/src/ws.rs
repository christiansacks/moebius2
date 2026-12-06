//! Just enough HTTP and WebSocket (RFC 6455) for the collaboration server.

use crate::sha1::sha1;
use std::io::{self, Read, Write};

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_HEADER: usize = 16 * 1024;

pub fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

pub fn accept_key(key: &str) -> String {
    base64_encode(&sha1(format!("{key}{GUID}").as_bytes()))
}

#[derive(Debug)]
pub struct Request {
    pub method: String,
    /// Path without the query string, percent-escapes left as they came.
    pub path: String,
    pub headers: Vec<(String, String)>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    pub fn is_websocket_upgrade(&self) -> bool {
        self.header("upgrade")
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
            && self
                .header("connection")
                .is_some_and(|v| v.to_ascii_lowercase().contains("upgrade"))
            && self.header("sec-websocket-key").is_some()
    }
}

/// Read one HTTP request head (no body). Fails on oversized or malformed input.
pub fn read_request<R: Read>(r: &mut R) -> io::Result<Request> {
    let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_string());
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if r.read(&mut byte)? == 0 {
            return Err(bad("connection closed in request head"));
        }
        head.push(byte[0]);
        if head.len() > MAX_HEADER {
            return Err(bad("request head too large"));
        }
    }
    let text = String::from_utf8_lossy(&head).to_string();
    let mut lines = text.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    if method.is_empty() || !target.starts_with('/') {
        return Err(bad("bad request line"));
    }
    let path = target.split(['?', '#']).next().unwrap_or("/").to_string();
    let headers = lines
        .filter_map(|l| {
            l.split_once(':')
                .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        })
        .collect();
    Ok(Request {
        method: method.to_string(),
        path,
        headers,
    })
}

pub fn handshake_response(key: &str) -> String {
    format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n", accept_key(key))
}

pub const TEXT: u8 = 0x1;
pub const CLOSE: u8 = 0x8;
pub const PING: u8 = 0x9;
pub const PONG: u8 = 0xA;

/// Write one unmasked (server to client) frame.
pub fn write_frame<W: Write>(w: &mut W, opcode: u8, payload: &[u8]) -> io::Result<()> {
    let mut head = vec![0x80 | opcode];
    match payload.len() {
        n if n < 126 => head.push(n as u8),
        n if n <= 0xFFFF => {
            head.push(126);
            head.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            head.push(127);
            head.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    head.extend_from_slice(payload);
    w.write_all(&head)?;
    w.flush()
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Text(String),
    Ping(Vec<u8>),
    Pong,
    Close,
}

pub struct Reader<R> {
    r: R,
    max_message: usize,
    partial: Option<(u8, Vec<u8>)>,
}

impl<R: Read> Reader<R> {
    pub fn new(r: R, max_message: usize) -> Reader<R> {
        Reader {
            r,
            max_message,
            partial: None,
        }
    }

    /// Next event. Data messages are reassembled from fragments; binary frames are read as text.
    pub fn next_event(&mut self) -> io::Result<Event> {
        let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_string());
        loop {
            let mut h = [0u8; 2];
            self.r.read_exact(&mut h)?;
            let (fin, rsv, opcode) = (h[0] & 0x80 != 0, h[0] & 0x70, h[0] & 0x0f);
            let masked = h[1] & 0x80 != 0;
            let mut len = u64::from(h[1] & 0x7f);
            if rsv != 0 {
                return Err(bad("reserved bits set"));
            }
            if !masked {
                return Err(bad("client frame not masked"));
            }
            if len == 126 {
                let mut b = [0u8; 2];
                self.r.read_exact(&mut b)?;
                len = u64::from(u16::from_be_bytes(b));
            } else if len == 127 {
                let mut b = [0u8; 8];
                self.r.read_exact(&mut b)?;
                len = u64::from_be_bytes(b);
            }
            let control = opcode & 0x8 != 0;
            if control && (len > 125 || !fin) {
                return Err(bad("bad control frame"));
            }
            let held = self.partial.as_ref().map_or(0, |p| p.1.len());
            if len > self.max_message as u64 || held + len as usize > self.max_message {
                return Err(bad("message too large"));
            }
            let mut mask = [0u8; 4];
            self.r.read_exact(&mut mask)?;
            let mut payload = vec![0u8; len as usize];
            self.r.read_exact(&mut payload)?;
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= mask[i % 4];
            }
            match opcode {
                CLOSE => return Ok(Event::Close),
                PING => return Ok(Event::Ping(payload)),
                PONG => return Ok(Event::Pong),
                0x1 | 0x2 => {
                    if self.partial.is_some() {
                        return Err(bad("new message inside a fragmented one"));
                    }
                    if fin {
                        return text(payload).map(Event::Text);
                    }
                    self.partial = Some((opcode, payload));
                }
                0x0 => {
                    let Some((op, mut buf)) = self.partial.take() else {
                        return Err(bad("unexpected continuation"));
                    };
                    buf.extend(payload);
                    if fin {
                        return text(buf).map(Event::Text);
                    }
                    self.partial = Some((op, buf));
                }
                _ => return Err(bad("unknown opcode")),
            }
        }
    }
}

fn text(bytes: Vec<u8>) -> io::Result<String> {
    String::from_utf8(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid UTF-8"))
}

/// Build a masked client frame (used by tests and the demo client).
pub fn client_frame(opcode: u8, fin: bool, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut f = vec![(if fin { 0x80 } else { 0 }) | opcode];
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn rfc_6455_example_accept_key() {
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn base64_padding() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn parses_an_upgrade_request() {
        let raw = b"GET /Art?x=1 HTTP/1.1\r\nHost: h\r\nUpgrade: WebSocket\r\nConnection: keep-alive, Upgrade\r\nSec-WebSocket-Key: abc\r\n\r\n";
        let req = read_request(&mut Cursor::new(&raw[..])).unwrap();
        assert_eq!(req.path, "/Art");
        assert!(req.is_websocket_upgrade());
        assert!(read_request(&mut Cursor::new(&b"GET /x HTTP/1.1\r\nHost: h\r\n"[..])).is_err());
        assert!(read_request(&mut Cursor::new(&b"nonsense\r\n\r\n"[..])).is_err());
    }

    #[test]
    fn frames_round_trip_at_all_length_classes() {
        for n in [0usize, 5, 125, 126, 300, 65535, 65536, 70000] {
            let payload: Vec<u8> = (0..n).map(|i| b'a' + (i % 26) as u8).collect();
            let mut rd = Reader::new(
                Cursor::new(client_frame(TEXT, true, &payload, [1, 2, 3, 4])),
                1 << 20,
            );
            assert_eq!(
                rd.next_event().unwrap(),
                Event::Text(String::from_utf8(payload.clone()).unwrap())
            );
            let mut out = Vec::new();
            write_frame(&mut out, TEXT, &payload).unwrap();
            assert_eq!(out[0], 0x81);
            assert!(out.ends_with(&payload));
        }
    }

    #[test]
    fn fragments_are_reassembled_around_a_ping() {
        let mut bytes = client_frame(TEXT, false, b"hel", [9, 8, 7, 6]);
        bytes.extend(client_frame(PING, true, b"p", [1, 1, 1, 1]));
        bytes.extend(client_frame(0, true, b"lo", [5, 5, 5, 5]));
        let mut rd = Reader::new(Cursor::new(bytes), 1024);
        assert_eq!(rd.next_event().unwrap(), Event::Ping(b"p".to_vec()));
        assert_eq!(rd.next_event().unwrap(), Event::Text("hello".into()));
    }

    #[test]
    fn rejects_protocol_violations() {
        let unmasked = [0x81, 0x01, b'x'];
        assert!(Reader::new(Cursor::new(&unmasked[..]), 1024)
            .next_event()
            .is_err());
        let too_big = client_frame(TEXT, true, &[b'x'; 100], [0; 4]);
        assert!(Reader::new(Cursor::new(too_big), 50).next_event().is_err());
        let bad_utf8 = client_frame(TEXT, true, &[0xff, 0xfe], [0; 4]);
        assert!(Reader::new(Cursor::new(bad_utf8), 50).next_event().is_err());
        let rsv = [0xC1, 0x80, 0, 0, 0, 0];
        assert!(Reader::new(Cursor::new(&rsv[..]), 50).next_event().is_err());
        let lone_cont = client_frame(0, true, b"x", [0; 4]);
        assert!(Reader::new(Cursor::new(lone_cont), 50)
            .next_event()
            .is_err());
        assert_eq!(
            Reader::new(Cursor::new(client_frame(CLOSE, true, b"", [0; 4])), 50)
                .next_event()
                .unwrap(),
            Event::Close
        );
    }
}
