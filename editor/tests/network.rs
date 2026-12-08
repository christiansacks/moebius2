//! The collaboration client against the real (Rust) server over real sockets.

use libtextmode::document::Document;
use moebius2_editor::{Editor, Ext, Session};
use moebius2_server::server::{Config, Server};
use std::time::{Duration, Instant};

fn pump_until(
    a: &mut (Editor, Session),
    b: &mut (Editor, Session),
    start: Instant,
    mut done: impl FnMut(&mut Editor, &mut Editor) -> bool,
) {
    for _ in 0..1500 {
        let now = start.elapsed().as_millis() as u64;
        a.1.pump(&mut a.0, now);
        b.1.pump(&mut b.0, now);
        if done(&mut a.0, &mut b.0) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out");
}

#[test]
fn two_editors_share_a_drawing_through_the_server() {
    let dir = std::env::temp_dir().join(format!("m2ed-net-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let config = Config {
        file: dir.join("art.ans"),
        quiet: true,
        columns: 10,
        rows: 4,
        backup_dir: dir.clone(),
        web_root: dir.join("www"),
        fonts_dir: dir.join("fonts"),
        ..Default::default()
    };
    let server = Server::bind("127.0.0.1:0", config).unwrap();
    let addr = server.local_addr().unwrap();
    let stop = server.stopper();
    let handle = std::thread::spawn(move || server.run(false).unwrap());
    let url = format!("127.0.0.1:{}/art.ans", addr.port());
    let start = Instant::now();

    let mut ea = Editor::new(Document::new(80, 25));
    let sa = Session::connect(&mut ea, &url, "alice", "grp", "").unwrap();
    let mut eb = Editor::new(Document::new(80, 25));
    let sb = Session::connect(&mut eb, &url, "bob", "grp", "").unwrap();
    let (mut a, mut b) = ((ea, sa), (eb, sb));

    pump_until(&mut a, &mut b, start, |x, y| {
        x.doc.columns == 10
            && y.doc.columns == 10
            && x.collab.as_ref().unwrap().users.len() == 2
            && y.collab.as_ref().unwrap().users.len() == 2
    });
    assert_eq!((a.0.doc.columns, a.0.doc.rows), (10, 4));

    a.0.start_undo();
    a.0.change_data(3, 2, 65, 14, 1, None, true, Ext::NONE);
    pump_until(&mut a, &mut b, start, |_, y| {
        y.at(3, 2).is_some_and(|c| c.code == 65)
    });
    let cell = b.0.at(3, 2).unwrap();
    assert_eq!((cell.fg, cell.bg), (14, 1));

    // Chat from bob reaches alice.
    b.0.collab.as_mut().unwrap().chat("hello");
    pump_until(&mut a, &mut b, start, |x, _| {
        x.collab
            .as_ref()
            .unwrap()
            .notes
            .iter()
            .any(|n| n.name == "chat.chat")
    });

    // A joint that does not exist is refused.
    let mut ec = Editor::new(Document::new(80, 25));
    assert!(Session::connect(&mut ec, "127.0.0.1:1/none", "c", "g", "").is_err());
    assert!(ec
        .take_notes()
        .iter()
        .any(|n| n.name == "doc.unable_to_connect"));

    stop();
    handle.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
