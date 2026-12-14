//! Discord Rich Presence over the local IPC socket (legacy `discord.js`): shows "Pushing blocks"
//! while Discord is running. Everything fails silently when Discord is not there.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const CLIENT_ID: &str = "1582125893986418808";

pub struct Presence {
    stop: Arc<AtomicBool>,
}

impl Drop for Presence {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn frame(op: u32, json: &str) -> Vec<u8> {
    let mut v = Vec::with_capacity(8 + json.len());
    v.extend_from_slice(&op.to_le_bytes());
    v.extend_from_slice(&(json.len() as u32).to_le_bytes());
    v.extend_from_slice(json.as_bytes());
    v
}

trait Pipe: Read + Write {}
impl<T: Read + Write> Pipe for T {}

#[cfg(unix)]
fn open() -> Option<Box<dyn Pipe>> {
    use std::os::unix::net::UnixStream;
    let mut dirs: Vec<String> = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .collect();
    dirs.push("/tmp".into());
    for dir in dirs {
        // Discord may also live in a Flatpak or Snap sandbox
        for sub in ["", "app/com.discordapp.Discord/", "snap.discord/"] {
            for n in 0..10 {
                if let Ok(s) = UnixStream::connect(format!("{dir}/{sub}discord-ipc-{n}")) {
                    return Some(Box::new(s));
                }
            }
        }
    }
    None
}

#[cfg(windows)]
fn open() -> Option<Box<dyn Pipe>> {
    for n in 0..10 {
        if let Ok(f) = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!(r"\\.\pipe\discord-ipc-{n}"))
        {
            return Some(Box::new(f));
        }
    }
    None
}

fn run(stop: &AtomicBool) -> Option<()> {
    let mut pipe = open()?;
    pipe.write_all(&frame(
        0,
        &format!(r#"{{"v":1,"client_id":"{CLIENT_ID}"}}"#),
    ))
    .ok()?;
    let mut head = [0u8; 8];
    pipe.read_exact(&mut head).ok()?;
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    let mut body = vec![0u8; len];
    pipe.read_exact(&mut body).ok()?;
    let activity = format!(
        r#"{{"cmd":"SET_ACTIVITY","args":{{"pid":{},"activity":{{"details":"Pushing blocks","assets":{{"large_image":"default","large_text":"Moebius²"}}}}}},"nonce":"moebius2"}}"#,
        std::process::id()
    );
    pipe.write_all(&frame(1, &activity)).ok()?;
    // keep the connection open for as long as the presence should show
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    Some(())
}

pub fn start() -> Presence {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::spawn(move || {
        let _ = run(&flag);
    });
    Presence { stop }
}
