//! Hourly timestamped backups (legacy `hourly_saver.js`).

use std::path::{Path, PathBuf};

/// Replace what no file system accepts everywhere (a `host:port` server name has a colon, which
/// Windows refuses in a file name).
fn safe(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect()
}

/// The file whose name and format an hourly backup takes, or `None` when this window should not be
/// backed up now. A connected session is saved under the server's name, as `.mob` when the shared
/// document is an animation (ANSI would keep one frame only).
pub fn source_file(
    session: Option<bool>,
    include_sessions: bool,
    animated: bool,
    server: &str,
    path: Option<&str>,
) -> Option<String> {
    match session {
        // not connected (any more): the canvas may be stale, so do not file it under the server
        Some(false) => None,
        Some(true) if !include_sessions => None,
        Some(true) => Some(format!("{server}.{}", if animated { "mob" } else { "ans" })),
        None => Some(path.unwrap_or("Untitled.ans").to_string()),
    }
}

/// `<folder>/<name> - YYYY-MM-DDTHHMMSS<ext>` (UTC).
pub fn filename(folder: &str, file: &str) -> PathBuf {
    let p = Path::new(file);
    let name = safe(
        &p.file_stem()
            .map_or_else(|| "Untitled".into(), |s| s.to_string_lossy().to_string()),
    );
    let ext = p
        .extension()
        .map(|e| format!(".{}", safe(&e.to_string_lossy())))
        .unwrap_or_default();
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let day = libtextmode::formats::date_from_unix(secs);
    let t = secs % 86400;
    let date = format!("{}-{}-{}", &day[0..4], &day[4..6], &day[6..8]);
    Path::new(folder).join(format!(
        "{name} - {date}T{:02}{:02}{:02}{ext}",
        t / 3600,
        t % 3600 / 60,
        t % 60
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_carry_a_timestamp_and_keep_the_extension() {
        let f = filename("/b", "/x/art.ans");
        let n = f.file_name().unwrap().to_string_lossy().to_string();
        assert!(n.starts_with("art - 20") && n.ends_with(".ans"), "{n}");
        assert_eq!(n.len(), "art - 2026-12-08T071500.ans".len());
    }

    #[test]
    fn server_names_are_safe_file_names() {
        let n = filename("/b", "moebius.erb.pw:8000.mob")
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        assert!(
            n.starts_with("moebius.erb.pw_8000 - 20") && n.ends_with(".mob"),
            "{n}"
        );
        assert!(!n.contains(':'), "{n}");
    }

    #[test]
    fn what_gets_backed_up() {
        let f = |session, inc, anim, path| source_file(session, inc, anim, "srv:8000", path);
        // a local document keeps its own name, or Untitled
        assert_eq!(
            f(None, true, false, Some("/x/a.ans")).as_deref(),
            Some("/x/a.ans")
        );
        assert_eq!(f(None, false, false, None).as_deref(), Some("Untitled.ans"));
        // a connected session: ANSI, or MOB when it is an animation
        assert_eq!(
            f(Some(true), true, false, None).as_deref(),
            Some("srv:8000.ans")
        );
        assert_eq!(
            f(Some(true), true, true, None).as_deref(),
            Some("srv:8000.mob")
        );
        // the sessions option off, or the connection lost: nothing
        assert_eq!(f(Some(true), false, true, None), None);
        assert_eq!(f(Some(false), true, true, None), None);
        // the sessions option never affects local documents
        assert!(f(None, false, true, Some("/x/a.mob")).is_some());
    }
}
