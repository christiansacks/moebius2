//! Share Online: paste the document to the 16colo.rs service and open the gallery page it returns
//! (legacy `doc.share_online`).

use libtextmode::json;
use std::sync::mpsc::{channel, Receiver};

/// The key the legacy app uses for the paste service.
const API_KEY: &str = "mirebitqv2ualog65ifv2p1a5076soh9";

pub fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn escape(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Upload in the background; the receiver yields the gallery URL or an error message.
pub fn share(
    bytes: Vec<u8>,
    extension: &'static str,
    filename: String,
    retention: String,
) -> Receiver<Result<String, String>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let url = format!(
            "https://api.16colo.rs/v1/paste?key={API_KEY}&extension={extension}&retention={}&filename={}",
            escape(&retention),
            escape(&filename)
        );
        let body = format!("file={}", base64(&bytes));
        let result = ureq::post(&url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .send(body)
            .map_err(|e| e.to_string())
            .and_then(|mut r| r.body_mut().read_to_string().map_err(|e| e.to_string()))
            .and_then(|text| {
                let v = json::parse(&text).map_err(|_| "unexpected reply".to_string())?;
                v.get("results")
                    .and_then(|r| r.get("gallery"))
                    .and_then(json::Value::as_str)
                    .map(str::to_string)
                    .ok_or_else(|| "the service did not return a link".to_string())
            });
        let _ = tx.send(result);
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard_examples() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn filenames_are_escaped() {
        assert_eq!(escape("my art.ans"), "my%20art.ans");
    }
}
