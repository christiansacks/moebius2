//! "Remember password" for collaboration servers. A server password is a shared room key rather
//! than an account credential, so it is kept in a small file of its own next to the preferences
//! (`server_passwords.json`), readable by the owner only where the platform allows, and never in
//! `prefs.json`. It is **not encrypted**: anything running as the same user can read it.

use libtextmode::json::{self, Value};
use std::path::{Path, PathBuf};

fn file() -> Option<PathBuf> {
    crate::prefs::data_file("server_passwords.json")
}

/// Servers are matched ignoring case and surrounding spaces.
fn key(server: &str) -> String {
    server.trim().to_lowercase()
}

fn parse(text: &str) -> Vec<(String, String)> {
    match json::parse(text) {
        Ok(Value::Obj(o)) => o
            .into_iter()
            .filter_map(|(k, v)| v.as_str().map(|p| (k, p.to_string())))
            .collect(),
        _ => Vec::new(),
    }
}

fn serialize(entries: &[(String, String)]) -> String {
    json::write(&Value::Obj(
        entries
            .iter()
            .map(|(k, p)| (k.clone(), Value::Str(p.clone())))
            .collect(),
    ))
}

/// Write `text` to `path` through a temporary file, with owner-only permissions on Unix.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    #[cfg(unix)]
    {
        // a leftover temporary file may already exist with looser permissions
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

fn read_all(path: &Path) -> Vec<(String, String)> {
    std::fs::read_to_string(path)
        .map(|t| parse(&t))
        .unwrap_or_default()
}

fn load_from(path: &Path, server: &str) -> Option<String> {
    let k = key(server);
    read_all(path)
        .into_iter()
        .find(|(s, _)| *s == k)
        .map(|e| e.1)
}

fn save_to(path: &Path, server: &str, pass: &str) -> std::io::Result<()> {
    let k = key(server);
    let mut all = read_all(path);
    all.retain(|(s, _)| *s != k);
    if !k.is_empty() && !pass.is_empty() {
        all.push((k, pass.to_string()));
    }
    write_private(path, &serialize(&all))
}

/// The remembered password for `server`.
pub fn load(server: &str) -> Option<String> {
    load_from(&file()?, server)
}

/// Remember `pass` for `server` (an empty password forgets it).
pub fn save(server: &str, pass: &str) {
    if let Some(f) = file() {
        let _ = save_to(&f, server, pass);
    }
}

/// Forget the password for `server`.
pub fn forget(server: &str) {
    if let Some(f) = file() {
        if load_from(&f, server).is_some() {
            let _ = save_to(&f, server, "");
        }
    }
}

/// The state behind a "Remember password" checkbox next to a Server and a Password field: the
/// checkbox, and filling the password in when the server typed has one saved. The password is
/// only filled in, and later cleared again, for a server that has one: it never follows a
/// different server name.
#[derive(Default)]
pub struct Remembered {
    pub remember: bool,
    looked_up: Option<String>,
    filled: bool,
}

impl Remembered {
    /// Call every frame with the current field contents.
    pub fn sync(&mut self, server: &str, pass: &mut String) {
        let k = key(server);
        if self.looked_up.as_deref() == Some(k.as_str()) {
            return;
        }
        self.looked_up = Some(k);
        match load(server) {
            Some(p) => {
                *pass = p;
                self.remember = true;
                self.filled = true;
            }
            None => {
                if self.filled {
                    pass.clear();
                }
                self.remember = false;
                self.filled = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("m2pw{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("server_passwords.json")
    }

    #[test]
    fn saves_loads_and_forgets_per_server() {
        let f = temp("a");
        assert_eq!(load_from(&f, "a:8000"), None);
        save_to(&f, "A:8000 ", "one").unwrap();
        save_to(&f, "b:8000", "two").unwrap();
        assert_eq!(
            load_from(&f, "a:8000").as_deref(),
            Some("one"),
            "case and spaces"
        );
        assert_eq!(load_from(&f, "b:8000").as_deref(), Some("two"));
        assert_eq!(
            load_from(&f, "c:8000"),
            None,
            "never another server's password"
        );
        save_to(&f, "a:8000", "uno").unwrap();
        assert_eq!(
            load_from(&f, "a:8000").as_deref(),
            Some("uno"),
            "replaced, not duplicated"
        );
        save_to(&f, "a:8000", "").unwrap();
        assert_eq!(load_from(&f, "a:8000"), None, "empty forgets");
        assert_eq!(load_from(&f, "b:8000").as_deref(), Some("two"));
        let _ = std::fs::remove_dir_all(f.parent().unwrap());
    }

    #[test]
    fn passwords_with_odd_characters_survive() {
        let f = temp("b");
        let pw = "p\"w\\ \u{e9}\u{1F600}\n\t/";
        save_to(&f, "s", pw).unwrap();
        assert_eq!(load_from(&f, "s").as_deref(), Some(pw));
        let _ = std::fs::remove_dir_all(f.parent().unwrap());
    }

    #[test]
    fn a_damaged_file_reads_as_empty() {
        let f = temp("c");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, "not json {").unwrap();
        assert_eq!(load_from(&f, "s"), None);
        save_to(&f, "s", "x").unwrap();
        assert_eq!(load_from(&f, "s").as_deref(), Some("x"));
        let _ = std::fs::remove_dir_all(f.parent().unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let f = temp("d");
        // a loose temporary file left behind must not leak the new contents
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f.with_extension("json.tmp"), "x").unwrap();
        std::fs::set_permissions(
            f.with_extension("json.tmp"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        save_to(&f, "s", "secret").unwrap();
        let mode = std::fs::metadata(&f).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(f.parent().unwrap());
    }
}
