//! Static file serving for the optional web client (`--web`).

use std::fs;
use std::path::{Path, PathBuf};

pub fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Map a URL path onto a file below `root`; `None` for anything that could escape it.
pub fn resolve(root: &Path, url_path: &str) -> Option<PathBuf> {
    let decoded = percent_decode(url_path)?;
    if decoded.contains(['\0', '\\']) {
        return None;
    }
    let mut p = root.to_path_buf();
    for seg in decoded.split('/').filter(|s| !s.is_empty()) {
        if seg == ".." || seg == "." || seg.contains(':') {
            return None;
        }
        p.push(seg);
    }
    Some(p)
}

pub fn mime(path: &Path) -> &'static str {
    match path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        Some("ico") => "image/x-icon",
        Some("wasm") => "application/wasm",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

pub fn response(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
    let mut r = format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
    r.extend_from_slice(body);
    r
}

/// The HTTP response for `GET url_path`: the web client page for the joint's path, files from
/// `root`, fonts from `fonts_dir` under `/fonts/`, 404 otherwise.
pub fn serve(root: &Path, fonts_dir: &Path, joint_path: &str, url_path: &str) -> Vec<u8> {
    let not_found = || response("404 Not Found", "text/plain", b"Not Found");
    let lower = percent_decode(url_path).unwrap_or_default().to_lowercase();
    let file = if lower == joint_path {
        root.join("index.html")
    } else if lower == "/" {
        return not_found();
    } else if let Some(rest) = url_path.strip_prefix("/fonts/") {
        match resolve(fonts_dir, rest) {
            Some(p) => p,
            None => return not_found(),
        }
    } else {
        match resolve(root, url_path) {
            Some(p) => p,
            None => return not_found(),
        }
    };
    match fs::read(&file) {
        Ok(body) if file.is_file() => response("200 OK", mime(&file), &body),
        _ => not_found(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_to_leave_the_root() {
        let root = Path::new("/srv/www");
        assert_eq!(
            resolve(root, "/a/b.css"),
            Some(PathBuf::from("/srv/www/a/b.css"))
        );
        for bad in [
            "/../etc/passwd",
            "/a/%2e%2e/b",
            "/a%5c..%5cb",
            "/%00",
            "/C:/x",
            "/a/../../b",
            "/%zz",
        ] {
            assert!(resolve(root, bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn serves_files_and_the_joint_page() {
        let dir = std::env::temp_dir().join(format!("m2web{}", std::process::id()));
        fs::create_dir_all(dir.join("fonts")).unwrap();
        fs::write(dir.join("index.html"), "<p>hi").unwrap();
        fs::write(dir.join("style.css"), "a{}").unwrap();
        fs::write(dir.join("fonts/f.png"), [1, 2, 3]).unwrap();
        let get = |p: &str| {
            String::from_utf8_lossy(&serve(&dir, &dir.join("fonts"), "/art.ans", p)).to_string()
        };
        assert!(get("/Art.ans").starts_with("HTTP/1.1 200") && get("/Art.ans").ends_with("<p>hi"));
        assert!(get("/style.css").contains("text/css"));
        assert!(get("/fonts/f.png").contains("image/png"));
        assert!(get("/").starts_with("HTTP/1.1 404"));
        assert!(get("/missing").starts_with("HTTP/1.1 404"));
        assert!(get("/../x").starts_with("HTTP/1.1 404"));
        assert!(get("/fonts/../index.html").starts_with("HTTP/1.1 404"));
        fs::remove_dir_all(&dir).ok();
    }
}
