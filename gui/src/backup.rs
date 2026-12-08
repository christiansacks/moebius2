//! Hourly timestamped backups (legacy `hourly_saver.js`).

use std::path::{Path, PathBuf};

/// `<folder>/<name> - YYYY-MM-DDTHHMMSS<ext>` (UTC).
pub fn filename(folder: &str, file: &str) -> PathBuf {
    let p = Path::new(file);
    let name = p
        .file_stem()
        .map_or_else(|| "Untitled".into(), |s| s.to_string_lossy().to_string());
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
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
}
