//! Persistent settings, kept as JSON in the user's configuration directory. The names follow the
//! legacy `prefs.js` where an equivalent exists.

use libtextmode::json::{self, Value};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Prefs {
    pub tdf_dir: String,
    pub nick: String,
    pub group: String,
    pub use_numpad: bool,
    pub use_shift: bool,
    pub use_flashing_cursor: bool,
    pub hide_scrollbars: bool,
    pub unsaved_changes: bool,
    pub use_pixel_aliasing: bool,
    pub new_document_rows: usize,
    pub smallscale_guide: bool,
    pub chunked_undo: bool,
    /// Rows of margin kept around the cursor when the view follows it (0..=16).
    pub scroll_margin: usize,
    /// Seconds a file shared online is kept (legacy `retention`).
    pub retention: String,
    pub use_backup: bool,
    /// Also back up the shared canvas of a collaboration session you are connected to.
    pub backup_sessions: bool,
    pub backup_folder: String,
    pub discord: bool,
    /// Interface scale, 0.75..=2.0 in steps of 0.25.
    pub ui_scale: f32,
    /// Look for a newer release when the start screen opens.
    pub check_updates: bool,
    /// `release` or `beta` (see `update::Channel`).
    pub update_channel: String,
    /// `None` means the built-in defaults.
    pub fkeys: Option<Vec<[u8; 12]>>,
    pub default_fkeys: usize,
    pub server: String,
    pub last_dir: String,
    pub recent_files: Vec<String>,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            tdf_dir: String::new(),
            nick: "Anonymous".into(),
            group: String::new(),
            use_numpad: false,
            use_shift: true,
            use_flashing_cursor: false,
            hide_scrollbars: false,
            unsaved_changes: true,
            use_pixel_aliasing: false,
            new_document_rows: 25,
            smallscale_guide: false,
            chunked_undo: true,
            scroll_margin: 0,
            retention: "8035200".into(),
            use_backup: false,
            backup_sessions: true,
            backup_folder: String::new(),
            discord: false,
            ui_scale: 1.0,
            check_updates: true,
            update_channel: crate::update::Channel::default_for(env!("CARGO_PKG_VERSION"))
                .name()
                .to_string(),
            fkeys: None,
            default_fkeys: 5,
            server: "localhost".into(),
            last_dir: String::new(),
            recent_files: Vec::new(),
        }
    }
}

/// Nearest allowed interface scale.
pub fn clamp_scale(v: f32) -> f32 {
    ((v * 4.0).round() / 4.0).clamp(0.75, 2.0)
}

fn file_in(dir: &str) -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    }?;
    Some(base.join(dir).join("prefs.json"))
}

/// A file in the settings folder (next to `prefs.json`).
pub fn data_file(name: &str) -> Option<PathBuf> {
    Some(file()?.parent()?.join(name))
}

fn file() -> Option<PathBuf> {
    file_in("moebius2")
}

impl Prefs {
    pub fn parse(text: &str) -> Prefs {
        let mut p = Prefs::default();
        let Ok(v) = json::parse(text) else { return p };
        let s = |k: &str, out: &mut String| {
            if let Some(x) = v.get(k).and_then(Value::as_str) {
                *out = x.to_string();
            }
        };
        let b = |k: &str, out: &mut bool| {
            if let Some(x) = v.get(k).and_then(Value::as_bool) {
                *out = x;
            }
        };
        s("tdf_dir", &mut p.tdf_dir);
        s("nick", &mut p.nick);
        s("group", &mut p.group);
        s("server", &mut p.server);
        s("last_dir", &mut p.last_dir);
        s("retention", &mut p.retention);
        s("backup_folder", &mut p.backup_folder);
        b("chunked_undo", &mut p.chunked_undo);
        b("use_backup", &mut p.use_backup);
        b("backup_sessions", &mut p.backup_sessions);
        b("discord", &mut p.discord);
        b("check_updates", &mut p.check_updates);
        s("update_channel", &mut p.update_channel);
        b("use_numpad", &mut p.use_numpad);
        b("use_shift", &mut p.use_shift);
        b("use_flashing_cursor", &mut p.use_flashing_cursor);
        b("hide_scrollbars", &mut p.hide_scrollbars);
        b("unsaved_changes", &mut p.unsaved_changes);
        b("use_pixel_aliasing", &mut p.use_pixel_aliasing);
        b("smallscale_guide", &mut p.smallscale_guide);
        if let Some(list) = v.get("recent_files").and_then(Value::as_array) {
            p.recent_files = list
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect();
        }
        if let Some(n) = v.get("new_document_rows").and_then(Value::as_f64) {
            p.new_document_rows = (n as usize).clamp(1, 100_000);
        }
        if let Some(n) = v.get("ui_scale").and_then(Value::as_f64) {
            p.ui_scale = clamp_scale(n as f32);
        }
        if let Some(n) = v.get("scroll_margin").and_then(Value::as_f64) {
            p.scroll_margin = (n as usize).min(16);
        }
        if let Some(n) = v.get("default_fkeys").and_then(Value::as_f64) {
            p.default_fkeys = n as usize;
        }
        if let Some(sets) = v.get("fkeys").and_then(Value::as_array) {
            let parsed: Vec<[u8; 12]> = sets
                .iter()
                .filter_map(|set| {
                    let row = set.as_array()?;
                    let mut out = [32u8; 12];
                    for (i, c) in row.iter().take(12).enumerate() {
                        out[i] = c.as_f64()? as u8;
                    }
                    Some(out)
                })
                .collect();
            // Like the legacy app, a list of the old length (16) is replaced by the defaults.
            if parsed.len() > 16 {
                p.fkeys = Some(parsed);
            }
        }
        p
    }

    pub fn to_json(&self) -> String {
        let s = |x: &str| Value::Str(x.to_string());
        let mut o = vec![
            ("tdf_dir".to_string(), s(&self.tdf_dir)),
            ("nick".into(), s(&self.nick)),
            ("group".into(), s(&self.group)),
            ("server".into(), s(&self.server)),
            ("last_dir".into(), s(&self.last_dir)),
            ("retention".into(), s(&self.retention)),
            ("backup_folder".into(), s(&self.backup_folder)),
            ("chunked_undo".into(), Value::Bool(self.chunked_undo)),
            ("use_backup".into(), Value::Bool(self.use_backup)),
            ("backup_sessions".into(), Value::Bool(self.backup_sessions)),
            ("discord".into(), Value::Bool(self.discord)),
            ("check_updates".into(), Value::Bool(self.check_updates)),
            ("update_channel".into(), s(&self.update_channel)),
            ("ui_scale".into(), Value::Num(self.ui_scale as f64)),
            (
                "scroll_margin".into(),
                Value::Num(self.scroll_margin as f64),
            ),
            ("use_numpad".into(), Value::Bool(self.use_numpad)),
            ("use_shift".into(), Value::Bool(self.use_shift)),
            (
                "use_flashing_cursor".into(),
                Value::Bool(self.use_flashing_cursor),
            ),
            ("hide_scrollbars".into(), Value::Bool(self.hide_scrollbars)),
            ("unsaved_changes".into(), Value::Bool(self.unsaved_changes)),
            (
                "use_pixel_aliasing".into(),
                Value::Bool(self.use_pixel_aliasing),
            ),
            (
                "smallscale_guide".into(),
                Value::Bool(self.smallscale_guide),
            ),
            (
                "new_document_rows".into(),
                Value::Num(self.new_document_rows as f64),
            ),
            (
                "default_fkeys".into(),
                Value::Num(self.default_fkeys as f64),
            ),
        ];
        o.push((
            "recent_files".into(),
            Value::Arr(
                self.recent_files
                    .iter()
                    .map(|f| Value::Str(f.clone()))
                    .collect(),
            ),
        ));
        if let Some(sets) = &self.fkeys {
            let rows = sets
                .iter()
                .map(|r| Value::Arr(r.iter().map(|c| Value::Num(f64::from(*c))).collect()))
                .collect();
            o.push(("fkeys".into(), Value::Arr(rows)));
        }
        json::write(&Value::Obj(o))
    }

    pub fn load() -> Prefs {
        // "moebius2-rs" was the folder name before the repository was renamed
        file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .or_else(|| file_in("moebius2-rs").and_then(|f| std::fs::read_to_string(f).ok()))
            .map_or_else(Prefs::default, |t| Prefs::parse(&t))
    }

    pub fn save(&self) {
        let Some(f) = file() else { return };
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, self.to_json());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ui_scale_snaps_to_steps_and_range() {
        assert_eq!(clamp_scale(1.1), 1.0);
        assert_eq!(clamp_scale(1.2), 1.25);
        assert_eq!(clamp_scale(0.1), 0.75);
        assert_eq!(clamp_scale(9.0), 2.0);
        let p = Prefs::parse(r#"{"ui_scale": 1.5}"#);
        assert_eq!(p.ui_scale, 1.5);
        assert_eq!(Prefs::parse(&p.to_json()).ui_scale, 1.5);
        assert_eq!(Prefs::default().ui_scale, 1.0);
    }

    use super::*;

    #[test]
    fn round_trip() {
        let mut p = Prefs {
            nick: "x".into(),
            use_numpad: true,
            new_document_rows: 50,
            ..Prefs::default()
        };
        let mut sets = vec![[32u8; 12]; 20];
        sets[3][4] = 200;
        p.fkeys = Some(sets);
        let q = Prefs::parse(&p.to_json());
        assert_eq!(q.nick, "x");
        assert!(q.use_numpad);
        assert_eq!(q.new_document_rows, 50);
        assert_eq!(q.fkeys.unwrap()[3][4], 200);
    }

    #[test]
    fn short_fkey_list_is_ignored() {
        let q = Prefs::parse(r#"{"fkeys": [[1,2,3]]}"#);
        assert!(q.fkeys.is_none());
    }
}
