//! Replay the same decisions through each catalog on a project outside the examples.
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

struct Replay {
    catalog: usize,
    bytes: usize,
    calls: u32,
    wrong: usize,
    batch: Value,
    audio: Vec<u8>,
    refusal: Value,
}

fn replay(profile: &str) -> Replay {
    let dir = folder(&format!("catalog-{profile}"));
    let project = song();
    fs::write(dir.join("song.json"), project.to_json()).unwrap();
    let mut c = Client::start(
        &[
            "mcp",
            "--profile",
            profile,
            "--song",
            "song.json",
            "--grant",
            "read,edit,render,files.write",
        ],
        &dir,
    );
    let list = c.ask(&mcp(1, "tools/list", ""));
    let catalog = list.to_string().len();
    assert_eq!(at(&list, "result.ttlMs"), &Value::from(0.0));
    let mut calls = 0;
    let mut bytes = 0;
    let mut call = |name: &str, args: &str| {
        calls += 1;
        let reply = c.ask(&tool(calls + 1, name, args));
        let content = at(&reply, "result.content").as_array().unwrap();
        bytes += content.iter().map(|v| text(v, "text").len()).sum::<usize>();
        if name == "propose" {
            assert_eq!(content.len(), if profile == "guided" { 2 } else { 1 });
        }
        at(&reply, "result.structuredContent").clone()
    };
    let outline = call("outline", "{}");
    assert_eq!(text(&outline, "access.persistence"), "memory");
    assert_eq!(text(&outline, "access.output"), "root");
    assert_eq!(text(&outline, "access.profile"), profile);
    assert!(
        at(&outline, "access.unavailable")
            .as_array()
            .unwrap()
            .contains(&Value::from("import"))
    );
    assert!(!text(&outline, "sessionId").is_empty());
    let ask = r#"{"hit":{"expectedRevision":0,"song":0,"section":"Bridge","occurrence":2,"track":"Rim","scope":"occurrence","step":3,"edit":{"velocity":0.55}}}"#;
    let preview = call("propose", ask);
    let wrong = [
        ("target.row", 2.0),
        ("target.track", 1.0),
        ("target.step", 3.0),
    ]
    .iter()
    .filter(|(k, n)| at(&preview, k).as_f64() != Some(*n))
    .count();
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
    eprintln!(
        "{profile} catalog bytes {catalog}, tool text bytes {bytes}, calls {calls}, wrong targets {wrong}"
    );
    Replay {
        catalog,
        bytes,
        calls,
        wrong,
        batch,
        audio,
        refusal,
    }
}

#[test]
fn proto_mcp_profiles_resolve_render_and_undo_the_same_hit() {
    let a = replay("compact");
    let b = replay("guided");
    assert!(a.catalog < b.catalog);
    assert!(a.bytes < b.bytes);
    assert_eq!(a.calls, b.calls);
    assert_eq!((a.wrong, b.wrong), (0, 0));
    assert_eq!(a.batch, b.batch);
    assert_eq!(a.refusal, b.refusal);
    assert!(a.audio == b.audio);
}

#[test]
fn proto_mcp_profiles_same_read_only_boundary_and_help() {
    let dir = folder("catalog-read");
    let mut previous = None;
    for profile in ["compact", "guided"] {
        let mut c = Client::start(&["mcp", "--profile", profile], &dir);
        let got = c.ask(&tool(1, "outline", "{}"));
        let access = at(&got, "result.structuredContent.access");
        assert_eq!(text(access, "output"), "none");
        assert_eq!(at(access, "grants").to_string(), r#"["read"]"#);
        let got = c.ask(&tool(2, "find", r#"{"tool":"propose"}"#));
        let tool_help = at(&got, "result.structuredContent.tool");
        at(tool_help, "inputSchema.properties.hit");
        let denied = c.ask(&tool(
            3,
            "apply",
            r#"{"expectedRevision":0,"commands":[{"type":"setTempo","song":0,"tempo":112}]}"#,
        ));
        let refusal = at(&denied, "result.structuredContent.error");
        assert_eq!(text(refusal, "code"), "forbidden");
        if let Some(first) = previous {
            assert_eq!(refusal, &first);
        }
        previous = Some(refusal.clone());
        assert!(c.close().1);
    }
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
    for profile in ["compact", "guided"] {
        let mut c = Client::start(
            &[
                "mcp",
                "--profile",
                profile,
                "--song",
                "song.json",
                "--grant",
                "read,render",
            ],
            &dir,
        );
        let map = c.ask(&tool(1, "outline", "{}"));
        let missing = at(&map, "result.structuredContent.access.missingRecordings");
        assert_eq!(missing.to_string(), "[2]");
        let report = c.ask(&tool(2, "analyze", r#"{"frames":128}"#));
        assert_eq!(
            at(&report, "result.structuredContent.result.missingRecordings"),
            missing
        );
        assert!(c.close().1);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn proto_mcp_profiles_default_compact_reports_a_text_songs_import_limit() {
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
    assert_eq!(text(access, "profile"), "compact");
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

#[test]
fn proto_mcp_profiles_share_constraints_and_guide_the_reader_by_task() {
    let dir = folder("catalog-schema");
    let list = |profile: &str| {
        let mut c = Client::start(&["mcp", "--profile", profile], &dir);
        let discovery = c.ask(&mcp(1, "server/discover", ""));
        assert_eq!(at(&discovery, "result.ttlMs"), &Value::from(0.0));
        let reply = c.ask(&mcp(2, "tools/list", ""));
        let tools = at(&reply, "result.tools").as_array().unwrap().to_vec();
        assert!(c.close().1);
        tools
    };
    let compact = list("compact");
    let guided = list("guided");
    assert_eq!(compact.len(), guided.len());
    for (a, b) in compact.iter().zip(&guided) {
        for field in ["name", "inputSchema", "annotations"] {
            assert_eq!(at(a, field), at(b, field));
        }
        if text(b, "name") == "propose" {
            assert!(text(b, "title").starts_with("Edit"));
            assert!(text(b, "description").contains("occurrence"));
        }
    }
    fs::remove_dir_all(dir).unwrap();
}
