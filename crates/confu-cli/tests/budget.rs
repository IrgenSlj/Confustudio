//! How soon the command line's server answers, on this machine's clock.

mod support;

use support::{Client, folder, text, until_done};

/// A cancel takes effect within 100 ms, whatever the job is doing, and
/// leaves no file.
#[test]
fn pattern_e3_a_cancel_takes_effect_within_100_ms() {
    let dir = folder("cancel");
    // As long a sample as a song holds, near enough.
    let long = vec![0.25_f32; (8 << 20) / 4 - 1024];
    let spec = confu_media::wav::Spec::new(48_000, 2, confu_media::wav::Encoding::Pcm24);
    let long = confu_media::wav::write(spec, &long, &[]).unwrap();
    std::fs::write(dir.join("take.wav"), long).unwrap();
    let mut c = Client::start(&["serve"], &dir);
    c.ask(r#"{"id":1,"method":"session.hello","params":{"client":"test"}}"#);
    for (method, params) in [
        ("render", r#"{"path":"a.wav","seconds":600}"#),
        ("export", r#"{"path":"b.wav","tail":600}"#),
        ("analyze", r#"{"seconds":600}"#),
        ("import", r#"{"path":"take.wav"}"#),
        ("import", r#"{"path":"take.wav","hits":1}"#),
    ] {
        let asked = c.ask(&format!(
            r#"{{"id":2,"method":"{method}","params":{params}}}"#
        ));
        let job = text(&asked, "result.job");
        std::thread::sleep(std::time::Duration::from_millis(5));
        let pressed = std::time::Instant::now();
        c.ask(&format!(
            r#"{{"id":3,"method":"jobs.cancel","params":{{"job":"{job}"}}}}"#
        ));
        let (_, done) = until_done(&mut c, &job);
        let took = pressed.elapsed().as_millis();
        assert!(took < 100, "{method}: {took} ms");
        let state = text(&done, "result.state");
        assert!(
            state == "cancelled" || (method == "import" && state == "succeeded"),
            "{method}: {state}"
        );
    }
    assert!(c.close().1);
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(left, ["take.wav"]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Neither does the longest recording there is hold a cancel up, coming in
/// or played, nor an agent's next edit, which is saved with it.
#[test]
fn pattern_e3_the_longest_recording_holds_nothing_up() {
    let dir = folder("long");
    let mut x = 1_u32;
    let long: Vec<f32> = (0..2 * 239 * 48_000)
        .map(|i| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (x >> 8) as f32 / (1 << 23) as f32 - 1.0;
            noise * 0.8 * (-((i % 48_000) as f32) / 9_000.0).exp()
        })
        .collect();
    let spec = confu_media::wav::Spec::new(48_000, 2, confu_media::wav::Encoding::Pcm24);
    let long = confu_media::wav::write(spec, &long, &[]).unwrap();
    std::fs::write(dir.join("take.wav"), long).unwrap();
    let song = confu_song::Project::factory();
    let track = song.tracks().last().unwrap().seq;
    let song = confu_legacy::file::pack(confu_legacy::file::Kind::Song, &song).unwrap();
    std::fs::write(dir.join("song.confu"), song).unwrap();

    let mut c = Client::start(&["serve", "--song", "song.confu", "--write"], &dir);
    c.ask(r#"{"id":1,"method":"session.hello","params":{"client":"test"}}"#);
    let mut told = String::new();
    let mut stop = |c: &mut Client, method: &str, params: &str, after: u64| {
        let asked = c.ask(&format!(
            r#"{{"id":2,"method":"{method}","params":{params}}}"#
        ));
        let job = text(&asked, "result.job");
        std::thread::sleep(std::time::Duration::from_millis(after));
        let pressed = std::time::Instant::now();
        c.ask(&format!(
            r#"{{"id":3,"method":"jobs.cancel","params":{{"job":"{job}"}}}}"#
        ));
        until_done(c, &job);
        let took = pressed.elapsed().as_millis();
        told += &format!("{method} after {after} ms: {took} ms\n");
        took
    };
    let import = r#"{"path":"take.wav","hits":0}"#;
    let mut slowest = 0;
    for after in [5, 100, 300, 600, 1000] {
        slowest = slowest.max(stop(&mut c, "import", import, after));
    }
    let asked = c.ask(r#"{"id":2,"method":"import","params":{"path":"take.wav"}}"#);
    let (_, made) = until_done(&mut c, &text(&asked, "result.job"));
    let recording = support::at(&made, "result.result.recording");
    let mut edits = Vec::new();
    for edit in [
        format!(
            r#"{{"id":4,"method":"doc.load","params":{{"expectedRevision":0,"track":{track},"recording":{recording}}}}}"#
        ),
        r#"{"id":5,"method":"doc.execute","params":{"expectedRevision":1,"command":{"type":"setTempo","song":0,"tempo":99}}}"#.into(),
    ] {
        let pressed = std::time::Instant::now();
        let done = c.ask(&edit);
        edits.push(pressed.elapsed().as_millis());
        assert!(done.get("result").is_some(), "{done}");
    }
    for after in [5, 100, 300] {
        slowest = slowest.max(stop(&mut c, "analyze", r#"{"seconds":600}"#, after));
    }
    assert!(c.close().1);
    assert!(slowest < 100, "{told}");
    assert!(edits[1] < 1_500, "{edits:?} ms");
    std::fs::remove_dir_all(dir).unwrap();
}
