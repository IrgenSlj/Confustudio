//! The `.confu` file (E1): what goes in comes out, the same song is the
//! same bytes, and anything else is refused with a reason.

use std::path::Path;

use confu_legacy::file::{self, Kind, MIMETYPE, Opened};
use confu_media::zip::{Archive, Writer};
use confu_song::{Project, TrackKind, VERSION};

/// Every frozen save there is, the songs of the first version too.
fn saves() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let mut all = Vec::new();
    for folder in ["project", "legacy/songs"] {
        for entry in std::fs::read_dir(root.join(folder)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "json") {
                let text = std::fs::read_to_string(&path).unwrap();
                all.push((path.display().to_string(), text));
            }
        }
    }
    all.sort();
    all
}

/// An archive of `entries`, in order.
fn zip(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = Writer::new();
    for (name, text) in entries {
        writer.add(name, text.as_bytes()).unwrap();
    }
    writer.finish().unwrap()
}

#[test]
fn pattern_e1_every_save_goes_into_a_file_and_back_unchanged() {
    let mut opened = 0;
    for (name, text) in saves() {
        // A few of them are there to be refused.
        let Ok(project) = confu_legacy::open(&text) else {
            assert!(file::open(text.as_bytes()).is_err(), "{name}");
            continue;
        };
        let plain = file::open(text.as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(plain.project == project && !plain.newer, "{name} as it is");
        let packed = file::pack(Kind::Song, &project).unwrap();
        assert!(
            file::open(&packed).unwrap().project == project,
            "{name} packed"
        );
        assert_eq!(
            packed,
            file::pack(Kind::Song, &project).unwrap(),
            "{name}: equal bytes"
        );
        opened += 1;
    }
    assert!(opened > 12, "{opened} saves");
}

/// The first bytes name the format, and the manifest says what is inside
/// without the song being read.
#[test]
fn pattern_e1_a_file_says_what_it_is() {
    let project = Project::factory();
    let packed = file::pack(Kind::Song, &project).unwrap();
    assert_eq!(&packed[38..38 + MIMETYPE.len()], MIMETYPE.as_bytes());
    let archive = Archive::read(&packed).unwrap();
    let names: Vec<_> = archive.entries().iter().map(|e| e.name).collect();
    assert_eq!(names, ["mimetype", "manifest.json", "song.json"]);
    let manifest = std::str::from_utf8(archive.get("manifest.json").unwrap()).unwrap();
    let manifest = confu_json::parse(manifest).unwrap();
    let says = |key: &str| manifest.get(key).cloned();
    let text = |s: &str| Some(confu_json::Value::from(s));
    let number = |n: f64| Some(confu_json::Value::Number(n));
    assert_eq!(says("kind"), text("song"));
    assert_eq!(says("formatVersion"), number(f64::from(VERSION)));
    assert_eq!(says("minReader"), number(19.0));
    assert_eq!(says("title"), text(&project.songs()[0].name));
    assert_eq!(says("tempo"), number(project.songs()[0].tempo));
}

#[test]
fn pattern_e1_a_cut_or_changed_file_never_opens_as_another_song() {
    let project = Project::factory();
    let packed = file::pack(Kind::Song, &project).unwrap();
    for end in 0..packed.len() {
        assert!(file::open(&packed[..end]).is_err(), "cut at {end}");
    }
    // A zip has a few bytes that mean nothing, such as a file's attributes.
    let mut passed = 0;
    for at in (0..packed.len()).step_by(7) {
        let mut changed = packed.clone();
        changed[at] ^= 0x10;
        if let Ok(opened) = file::open(&changed) {
            assert!(opened.project == project, "changed at {at}");
            passed += 1;
        }
    }
    assert!(passed < 8, "{passed} changes passed");
}

#[test]
fn pattern_e1_another_kind_of_file_is_refused_by_name() {
    let song = Project::factory().to_json();
    let why = |bytes: &[u8]| file::open(bytes).unwrap_err().to_string();
    let kit = r#"{"kind":"kit"}"#;
    for (bytes, reason) in [
        (
            b"RIFF\0\0\0\0WAVE".to_vec(),
            "This is not a CONFUstudio song or track.",
        ),
        (b"{}".to_vec(), "This is not a CONFUstudio song or track."),
        (
            br#"{"version":99,"minReader":99}"#.to_vec(),
            "song: saved by a newer version; needs format 99",
        ),
        (
            zip(&[("song.json", &song)]),
            "This is not a CONFUstudio song or track.",
        ),
        (
            zip(&[
                ("mimetype", MIMETYPE),
                ("manifest.json", kit),
                ("song.json", &song),
            ]),
            "This file holds a kit, not a song or a track.",
        ),
        (
            zip(&[
                ("mimetype", MIMETYPE),
                ("manifest.json", r#"{"kind":"song"}"#),
            ]),
            "The file has no song in it.",
        ),
    ] {
        assert_eq!(why(&bytes), reason);
    }
    // What a later version adds beside the song does not stop it.
    let more = zip(&[
        ("mimetype", MIMETYPE),
        ("manifest.json", r#"{"kind":"song","licence":"CC0-1.0"}"#),
        ("song.json", &song),
        ("view.json", "{}"),
    ]);
    assert!(file::open(&more).unwrap().project == Project::factory());
}

/// A newer build's song opens where its `minReader` allows, marked.
#[test]
fn pattern_e1_a_newer_file_opens_and_says_so() {
    let song = Project::factory().to_json();
    let now = format!(r#""version":{VERSION}"#);
    assert_eq!(song.matches(&now).count(), 1);
    let song = song.replace(&now, r#""version":99"#);
    let opened = file::open(song.as_bytes()).unwrap();
    assert!(opened.newer && opened.project == Project::factory());
}

/// A track goes out as the song of it alone and comes back as a track.
#[test]
fn project_track_file_holds_the_track_alone() {
    let song = Project::full_track();
    for track in song.tracks() {
        let alone = song.alone(track.seq).unwrap();
        let opened = file::open(&file::pack(Kind::Track, &alone).unwrap()).unwrap();
        assert_eq!(opened.kind, Kind::Track);
        assert!(opened.project == alone, "{}", track.name);
    }
}

/// The first version's track files open as its own reader took them.
#[test]
fn project_track_file_of_the_first_version_opens() {
    let open = |text: &str| file::open(text.as_bytes());
    let rhino = r#"{"format":"confustudio-track","version":1,"name":"Rhino",
        "machine":{"kind":"melodic","root":-1,"rows":[0,1,2],"gate":0.75},
        "module":"confu.mono","moduleVersion":1,"params":{"glide":1e9,"gone":1}}"#;
    let Opened { kind, project, .. } = open(rhino).unwrap();
    let [track] = project.tracks() else {
        panic!("one track");
    };
    assert_eq!((kind, track.name.as_str()), (Kind::Track, "Rhino"));
    let TrackKind::Melodic { root, rows, gate } = &track.kind else {
        panic!("{:?}", track.kind);
    };
    assert_eq!(
        (*root, rows.as_slice(), *gate),
        (-1.0, &[0.0, 1.0, 2.0][..], 0.75)
    );
    assert_eq!(
        project
            .topology()
            .voice(track.target)
            .unwrap()
            .instrument
            .module,
        "confu.mono"
    );
    let glide = project.param(track.target, "glide").unwrap();
    assert!(glide > 0.0 && glide < 1e9, "{glide}");
    assert_eq!(project.param(track.target, "gone"), None);

    let snare = r#"{"format":"confustudio-track","version":1,"name":"Snare",
        "machine":{"kind":"drum","note":1},"module":"confu.drums","params":{}}"#;
    let project = open(snare).unwrap().project;
    assert_eq!(project.tracks()[0].kind, TrackKind::Drum { note: 1 });

    for (from, to) in [
        ("confu.mono", "confu.nothing"),
        ("confu.mono", "confu.echo"),
        ("confu.mono", "confu.drums"),
        ("melodic", "other"),
    ] {
        assert!(open(&rhino.replace(from, to)).is_err(), "{to}");
    }
}
