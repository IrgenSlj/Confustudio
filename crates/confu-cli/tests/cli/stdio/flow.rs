//! Clients that send faster than they read.
use super::{Client, at, folder, mcp, tool};
use std::io::Write as _;
use std::time::Duration;

/// More than the pipes, the queues and the reader hold between them.
const REQUESTS: u32 = 3000;

#[test]
fn proto_flow_waits_for_a_client_that_sends_before_it_reads() {
    let dir = folder("burst");
    for mode in ["serve", "mcp"] {
        let mut c = Client::start(&[mode], &dir);
        if mode == "serve" {
            c.ask(r#"{"id":"hi","method":"session.hello","params":{}}"#);
        } else {
            c.ask(&mcp(0, "server/discover", ""));
        }
        let mut input = c.input();
        let sender = std::thread::spawn(move || {
            let room = " ".repeat(400);
            for id in 1..=REQUESTS {
                let line = match mode {
                    "serve" => format!(
                        r#"{{"id":{id},"method":"doc.inspect","params":{{"path":"songs.0.name"}}}}"#
                    ),
                    _ => tool(id, "inspect", r#"{"path":"songs.0.name"}"#),
                };
                writeln!(input, "{line}{room}").expect("the server takes every request");
            }
        });
        std::thread::sleep(Duration::from_millis(300));
        assert!(!sender.is_finished(), "{mode} read on past a full output");
        for id in 1..=REQUESTS {
            assert_eq!(at(&c.read(), "id").as_f64(), Some(f64::from(id)), "{mode}");
        }
        sender.join().unwrap();
        let (rest, ok) = c.close();
        assert!(ok && rest.is_empty(), "{mode}: {rest:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// A backup tool or a sync folder may write the same song again.
#[test]
fn project_file_writer_accepts_the_same_song_under_a_new_date() {
    let dir = folder("touched");
    let path = dir.join("song.json");
    let song = confu_song::Project::factory().to_json();
    std::fs::write(&path, &song).unwrap();
    let args = [
        "mcp",
        "--song",
        "song.json",
        "--write",
        "--grant",
        "read,edit",
    ];
    let mut c = Client::start(&args, &dir);
    c.ask(&mcp(1, "server/discover", ""));
    let other = dir.join("other.json");
    std::fs::write(&other, &song).unwrap();
    let date = std::time::SystemTime::now() + Duration::from_secs(60);
    let file = std::fs::File::options().write(true).open(&other).unwrap();
    file.set_modified(date).unwrap();
    std::fs::rename(other, &path).unwrap();
    let edit = r#"{"expectedRevision":0,"commands":[{"type":"setTrackMidiChannel","track":0,"channel":10}]}"#;
    let reply = c.ask(&tool(2, "apply", edit));
    let revision = at(&reply, "result.structuredContent.revision");
    assert_eq!(revision.as_f64(), Some(1.0));
    assert!(c.close().1);
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains(r#""midiChannel":10"#));
    std::fs::remove_dir_all(dir).unwrap();
}
