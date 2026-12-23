//! The `.confu` file (E1): what goes in comes out, the same song is the
//! same bytes, and anything else is refused with a reason.

use std::path::Path;

use confu_legacy::file::{self, MIMETYPE};
use confu_media::zip::{Archive, Writer};
use confu_song::{Project, VERSION};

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
        let packed = file::pack(&project).unwrap();
        assert!(
            file::open(&packed).unwrap().project == project,
            "{name} packed"
        );
        assert_eq!(packed, file::pack(&project).unwrap(), "{name}: equal bytes");
        opened += 1;
    }
    assert!(opened > 12, "{opened} saves");
}

/// The first bytes name the format, and the manifest says what is inside
/// without the song being read.
#[test]
fn pattern_e1_a_file_says_what_it_is() {
    let project = Project::factory();
    let packed = file::pack(&project).unwrap();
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
    let packed = file::pack(&project).unwrap();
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
    let track = r#"{"kind":"track"}"#;
    for (bytes, reason) in [
        (
            b"RIFF\0\0\0\0WAVE".to_vec(),
            "This is not a CONFUstudio song.",
        ),
        (b"{}".to_vec(), "This is not a CONFUstudio song."),
        (
            br#"{"version":99,"minReader":99}"#.to_vec(),
            "song: saved by a newer version; needs format 99",
        ),
        (
            zip(&[("song.json", &song)]),
            "This is not a CONFUstudio song.",
        ),
        (
            zip(&[
                ("mimetype", MIMETYPE),
                ("manifest.json", track),
                ("song.json", &song),
            ]),
            "This file holds a track, not a song.",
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
