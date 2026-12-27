//! What an MCP client is told and may do, on a project outside the examples.
use super::{Client, Value, at, folder, mcp, text, tool};
use confu_song::{Command, Project, Row};
use std::fs;

fn song() -> Project {
    let mut project = Project::factory();
    let pattern = project.patterns()[0].id;
    let song = project.songs()[0].id;
    for command in [
        Command::SetTrackName {
            track: 1,
            name: "Rim".into(),
        },
        Command::RenamePattern {
            pattern,
            name: "Bridge".into(),
        },
        Command::SetRows {
            song,
            rows: vec![Row::new(pattern, 1), Row::new(pattern, 1)],
        },
    ] {
        command.admit(&mut project).unwrap();
    }
    project
}

#[test]
fn proto_mcp_profiles_resolve_render_and_undo_a_named_hit() {
    let dir = folder("catalog");
    let project = song();
    fs::write(dir.join("song.json"), project.to_json()).unwrap();
    let mut c = Client::start(
        &[
            "mcp",
            "--song",
            "song.json",
            "--grant",
            "read,edit,render,files.write",
        ],
        &dir,
    );
    let list = c.ask(&mcp(1, "tools/list", ""));
    assert_eq!(at(&list, "result.ttlMs"), &Value::from(0.0));
    let mut call = |name: &str, args: &str| {
        let reply = c.ask(&tool(2, name, args));
        assert_eq!(at(&reply, "result.content").as_array().unwrap().len(), 1);
        at(&reply, "result.structuredContent").clone()
    };
    let outline = call("outline", "{}");
    assert_eq!(text(&outline, "access.persistence"), "memory");
    assert_eq!(text(&outline, "access.output"), "root");
    assert!(
        at(&outline, "access.unavailable")
            .as_array()
            .unwrap()
            .contains(&Value::from("import"))
    );
    assert!(!text(&outline, "sessionId").is_empty());
    let ask = r#"{"hit":{"expectedRevision":0,"song":0,"section":"Bridge","occurrence":2,"track":"Rim","scope":"occurrence","step":3,"edit":{"velocity":0.55}}}"#;
    let preview = call("propose", ask);
    for (key, n) in [
        ("target.row", 2.0),
        ("target.track", 1.0),
        ("target.step", 3.0),
    ] {
        assert_eq!(at(&preview, key), &Value::from(n), "{key}");
    }
    let batch = at(&preview, "batch").clone();
    assert_eq!(
        at(&call("apply", &batch.to_string()), "revision"),
        &Value::from(1.0)
    );
    assert_eq!(
        text(&call("outline", r#"{"since":0}"#), "changes.0.commands.2"),
        "editStep"
    );
    let refusal = call("propose", ask);
    assert_eq!(text(&refusal, "error.code"), "stale_revision");
    let export = r#"{"path":"mix.wav","bits":32,"tail":0}"#;
    assert_eq!(text(&call("export", export), "state"), "succeeded");
    let audio = fs::read(dir.join("mix.wav")).unwrap();
    let undo = call("undo", r#"{"expectedRevision":1}"#);
    assert_eq!(at(&undo, "revision"), &Value::from(2.0));
    assert_eq!(at(&call("inspect", "{}"), "value"), &project.to_value());
    assert_eq!(text(&call("export", export), "state"), "succeeded");
    assert!(audio != fs::read(dir.join("mix.wav")).unwrap());
    assert!(c.close().1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn proto_mcp_profiles_read_only_until_granted_more() {
    let dir = folder("catalog-read");
    let mut c = Client::start(&["mcp"], &dir);
    let got = c.ask(&tool(1, "outline", "{}"));
    let access = at(&got, "result.structuredContent.access");
    assert_eq!(text(access, "output"), "none");
    assert_eq!(at(access, "grants").to_string(), r#"["read"]"#);
    let denied = c.ask(&tool(
        2,
        "apply",
        r#"{"expectedRevision":0,"commands":[{"type":"setTempo","song":0,"tempo":112}]}"#,
    ));
    let refusal = at(&denied, "result.structuredContent.error");
    assert_eq!(text(refusal, "code"), "forbidden");
    assert!(c.close().1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn proto_mcp_profiles_warn_on_missing_media_in_the_map_and_audio_result() {
    let dir = folder("catalog-media");
    let mut project = song();
    Command::SetRecording {
        recording: 2,
        value: Some(confu_song::SampleRef {
            hash: "b".repeat(64),
            name: "take".into(),
            bytes: 4016,
        }),
    }
    .admit(&mut project)
    .unwrap();
    fs::write(dir.join("song.json"), project.to_json()).unwrap();
    let args = ["mcp", "--song", "song.json", "--grant", "read,render"];
    let mut c = Client::start(&args, &dir);
    let map = c.ask(&tool(1, "outline", "{}"));
    let missing = at(&map, "result.structuredContent.access.missingRecordings");
    assert_eq!(missing.to_string(), "[2]");
    let report = c.ask(&tool(2, "analyze", r#"{"frames":128}"#));
    assert_eq!(
        at(&report, "result.structuredContent.result.missingRecordings"),
        missing
    );
    assert!(c.close().1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn proto_mcp_profiles_report_a_text_songs_import_limit() {
    let dir = folder("catalog-save");
    fs::write(dir.join("song.json"), song().to_json()).unwrap();
    let mut c = Client::start(
        &[
            "mcp",
            "--song",
            "song.json",
            "--write",
            "--grant",
            "read,render,assets.import",
        ],
        &dir,
    );
    let response = c.ask(&tool(1, "inspect", r#"{"path":"songs.0.name"}"#));
    let access = at(&response, "result.structuredContent.access");
    assert_eq!(text(access, "persistence"), "song");
    assert!(
        at(access, "unavailable")
            .as_array()
            .unwrap()
            .contains(&Value::from("import"))
    );
    assert!(c.close().1);
    fs::remove_dir_all(dir).unwrap();
}
