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
