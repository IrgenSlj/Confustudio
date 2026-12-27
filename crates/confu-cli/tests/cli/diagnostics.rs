use crate::{load::confu, support::folder};

#[test]
fn capture_measure_reports_control_and_plays_recordings() {
    let dir = folder("measure");
    let report = confu(&dir, &["measure"]).unwrap();
    let reading = |name| {
        report
            .lines()
            .find(|line| line.trim_start().starts_with(name))
            .unwrap()
    };
    let lfo = reading("confu.lfo ");
    assert!(lfo.contains("control") && lfo.ends_with("ok"), "{lfo}");
    for source in ["confu.sampler ", "confu.deck "] {
        let line = reading(source);
        assert!(line.contains("recording") && line.ends_with("ok"), "{line}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
