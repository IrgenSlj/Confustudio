//! Recordings from files into a song, by an agent and by hand: found hits,
//! pads, a sound in the mix, and a saved file that still has them.

use std::path::Path;
use std::process::Command;

use crate::support::{Client, at, folder, text};
use confu_json::Value;
use confu_song::{Project, TrackKind};

const RATE: usize = 48_000;

/// Four strokes, half a second apart, as a WAV.
fn beat(path: &Path) {
    let mut seed = 1_u32;
    let pcm: Vec<f32> = (0..2 * RATE)
        .map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
            noise * 0.7 * (-((i % (RATE / 2)) as f32) / 2_000.0).exp()
        })
        .collect();
    let spec = confu_media::wav::Spec::new(RATE as u32, 1, confu_media::wav::Encoding::Pcm24);
    std::fs::write(path, confu_media::wav::write(spec, &pcm, &[]).unwrap()).unwrap();
}

fn save(project: &Project, path: &Path) {
    let file = confu_legacy::file::pack(confu_legacy::file::Kind::Song, project).unwrap();
    std::fs::write(path, file).unwrap();
}

fn tool(name: &str, arguments: &str) -> String {
    let meta = r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}"#;
    format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{{meta},"name":"{name}","arguments":{arguments}}}}}"#
    )
}

pub(super) fn confu(folder: &Path, args: &[&str]) -> Result<String, String> {
    let done = Command::new(env!("CARGO_BIN_EXE_confu"))
        .args(args)
        .current_dir(folder)
        .output()
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    if done.status.success() {
        Ok(text(done.stdout))
    } else {
        Err(text(done.stderr))
    }
}

/// The song in the file at `path`, and how many of its recordings it holds.
fn opened(path: &Path) -> (Project, usize) {
    let bytes = std::fs::read(path).unwrap();
    let project = confu_legacy::file::open(&bytes).unwrap().project;
    let held = confu_legacy::file::sounds(&bytes, &project);
    let whole = held.iter().filter(|s| s.open(&bytes).is_some()).count();
    (project, whole)
}

#[test]
fn proto_an_agent_cuts_a_beat_into_a_kit_and_hears_it() {
    let dir = folder("beat");
    beat(&dir.join("beat.wav"));
    save(&Project::factory(), &dir.join("song.confu"));
    let grant = "read,edit,render,files.write,assets.import";
    let args = ["mcp", "--song", "song.confu", "--grant", grant, "--write"];
    let mut c = Client::start(&args, &dir);
    let mut call = |name: &str, arguments: &str| {
        let reply = c.ask(&tool(name, arguments));
        let result = at(&reply, "result");
        assert!(result.get("isError").is_none(), "{name}: {reply}");
        at(result, "structuredContent").clone()
    };

    let made = call("import", r#"{"path":"beat.wav","hits":0.5}"#);
    let starts = at(&made, "result.starts");
    let found: Vec<f64> = (starts.as_array().unwrap().iter())
        .map(|v| v.as_f64().unwrap())
        .collect();
    let near = |(i, at): (usize, &f64)| (at - (i * RATE / 2) as f64).abs() < 96.0;
    assert!(
        found.len() == 4 && found.iter().enumerate().all(near),
        "{found:?}"
    );
    let recording = at(&made, "result.recording");
    assert_eq!(text(recording, "name"), "beat");

    let track = Project::factory().tracks().last().unwrap().seq;
    let loaded = call(
        "load",
        &format!(
            r#"{{"expectedRevision":0,"track":{track},"recording":{recording},"starts":{starts}}}"#
        ),
    );
    assert_eq!(at(&loaded, "pads").as_array().unwrap().len(), 4);
    // Only the last pad, on the first step.
    let step = format!(
        r#"{{"expectedRevision":1,"commands":[{{"type":"setSteps","track":{track},"pattern":0,"steps":[{{"velocity":1,"chance":1,"condition":0,"ratchet":1,"micro":0,"locks":{{}},"note":3}}]}}]}}"#
    );
    call("apply", &step);
    let ears = call("analyze", r#"{"seconds":1}"#);
    let sources = at(&ears, "result.sources").as_array().unwrap();
    let kit = sources.iter().find(|source| {
        at(source, "tracks")
            .as_array()
            .unwrap()
            .iter()
            .any(|t| at(t, "track").as_f64() == Some(f64::from(track)))
    });
    let peak = at(kit.unwrap(), "peakDb").as_f64().unwrap();
    assert!(peak > -40.0, "the kit is heard: {peak}");
    call("render", r#"{"path":"mix.wav","seconds":1}"#);
    assert!(c.close().1);

    let (project, held) = opened(&dir.join("song.confu"));
    assert_eq!((project.recordings().len(), held), (1, 1), "saved with it");
    confu(&dir, &["export", "song.confu", "--tail", "0"]).unwrap();
    // Opened again, the recording is there without the WAV.
    std::fs::remove_file(dir.join("beat.wav")).unwrap();
    let mut c = Client::start(&args, &dir);
    let ears = c.ask(&tool("analyze", r#"{"seconds":1}"#));
    assert!(at(&ears, "result").get("isError").is_none(), "{ears}");
    assert!(c.close().1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn takes_load_from_the_command_line() {
    let dir = folder("load");
    for name in ["beat.wav", "kick.wav"] {
        beat(&dir.join(name));
    }
    let snare = [0.5_f32; 480];
    let spec = confu_media::wav::Spec::new(44_100, 1, confu_media::wav::Encoding::Pcm16);
    let snare = confu_media::wav::write(spec, &snare, &[]).unwrap();
    std::fs::write(dir.join("snare.wav"), snare).unwrap();
    let factory = Project::factory();
    save(&factory, &dir.join("song.confu"));
    let last = factory.tracks().last().unwrap();
    let number = last.seq.to_string();
    let pads = |project: &Project| -> Vec<(Option<u32>, u32)> {
        let track = project.tracks().iter().find(|t| t.seq == last.seq).unwrap();
        let sound = project.sound_of(track.target).unwrap();
        let regions = project.sounds()[&sound].regions.iter();
        regions.map(|r| (r.pad, r.start)).collect()
    };
    for (args, want) in [
        (&["beat.wav"][..], &[(None, 0)][..]),
        (
            &["beat.wav", "--equal", "2"],
            &[(Some(0), 0), (Some(1), 48_000)],
        ),
        (
            &["beat.wav", "--at", "0,900,5000"],
            &[(Some(0), 0), (Some(1), 900), (Some(2), 5000)],
        ),
        (&["kick.wav", "snare.wav"], &[(Some(0), 0), (Some(1), 0)]),
        (
            &["kick.wav", "snare.wav", "--pad", "7"],
            &[(Some(7), 0), (Some(8), 0)],
        ),
    ] {
        let whole = [
            &["load", "song.confu", &number][..],
            args,
            &["--out", "new.confu"],
        ]
        .concat();
        let said = confu(&dir, &whole).unwrap();
        let (project, held) = opened(&dir.join("new.confu"));
        let found = pads(&project);
        assert_eq!(found.len(), want.len(), "{args:?}: {found:?}");
        for (&(pad, start), &(on, at)) in found.iter().zip(want) {
            assert!(pad == on && start.abs_diff(at) <= 96, "{args:?}: {found:?}");
        }
        assert_eq!(held, project.recordings().len(), "{args:?}");
        let said = confu_json::parse(&said).unwrap();
        let told = at(&said, "pads").as_array().unwrap().len();
        assert_eq!(told, want.iter().filter(|w| w.0.is_some()).count());
    }
    // By its name, into the song itself.
    let name = last.name.to_lowercase();
    confu(
        &dir,
        &["load", "song.confu", &name, "beat.wav", "--hits", "0.5"],
    )
    .unwrap();
    let (project, _) = opened(&dir.join("song.confu"));
    assert_eq!(pads(&project).len(), 4);
    assert_eq!(project.tracks().last().unwrap().kind, TrackKind::Kit);

    for (args, says) in [
        (&["song.confu", "nobody", "beat.wav"][..], "no track nobody"),
        (&["song.confu", &number], "name a WAV"),
        (&["song.confu", &number, "none.wav"], "none.wav"),
        (&["song.confu", &number, "beat.wav", "--at", "0,x"], "--at"),
        (&["song.confu", &number, "beat.wav", "--pad", "64"], ""),
        (
            &[
                "song.confu",
                &number,
                "kick.wav",
                "snare.wav",
                "--equal",
                "2",
            ],
            "one recording",
        ),
        (
            &["song.confu", &number, "beat.wav", "--out", "a.json"],
            "holds no recordings",
        ),
    ] {
        let before = std::fs::read(dir.join("song.confu")).unwrap();
        let why = confu(&dir, &[&["load"][..], args].concat()).unwrap_err();
        assert!(why.contains(says), "{args:?}: {why}");
        assert!(std::fs::read(dir.join("song.confu")).unwrap() == before);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Text has no room for a recording, so an agent whose edits are saved
/// there is told before it loads one.
#[test]
fn a_song_saved_as_text_takes_no_recording() {
    let dir = folder("text");
    beat(&dir.join("beat.wav"));
    std::fs::write(dir.join("song.json"), Project::factory().to_json()).unwrap();
    let args = [
        "mcp",
        "--song",
        "song.json",
        "--grant",
        "render,assets.import",
    ];
    for (write, refused) in [(&["--write"][..], true), (&[], false)] {
        let mut c = Client::start(&[&args[..], write].concat(), &dir);
        let reply = c.ask(&tool("import", r#"{"path":"beat.wav"}"#));
        let error = at(&reply, "result").get("isError");
        assert_eq!(error == Some(&Value::Bool(true)), refused, "{reply}");
        assert!(c.close().1);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
