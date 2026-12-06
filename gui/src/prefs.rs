//! Small persistent settings (currently the TDF font folder), kept in a JSON file in the user's
//! configuration directory.

use libtextmode::json::{self, Value};
use std::path::PathBuf;

#[derive(Debug, Clone, Default)]
pub struct Prefs {
    pub tdf_dir: String,
}

fn file() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    }?;
    Some(base.join("moebius2-rs").join("prefs.json"))
}

impl Prefs {
    pub fn load() -> Prefs {
        let mut p = Prefs::default();
        if let Some(text) = file().and_then(|f| std::fs::read_to_string(f).ok()) {
            if let Ok(v) = json::parse(&text) {
                if let Some(s) = v.get("tdf_dir").and_then(Value::as_str) {
                    p.tdf_dir = s.to_string();
                }
            }
        }
        p
    }

    pub fn save(&self) {
        let Some(f) = file() else { return };
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let v = Value::Obj(vec![("tdf_dir".into(), Value::Str(self.tdf_dir.clone()))]);
        let _ = std::fs::write(f, json::write(&v));
    }
}
