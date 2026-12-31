//! Adding and editing the Acid instrument through GB-1's controls.

use super::*;
use confu_modules::seq::{FILL, MUTE, PATTERN, SONG};

fn add_acid(d: &mut Driver) {
    d.key("Insert", Modifiers::NONE);
    d.frame(Vec::new());
    d.tap("AcidLove");
    d.frame(Vec::new());
    let session = d.app.session();
    let track = session.project().tracks().last().expect("the new track");
    assert_eq!(track.name, "Acid");
    assert_eq!(session.selection().track(), Some(track.seq));
}

#[test]
fn seq_initializes_newly_added_sequencer_inside_live() {
    let mut d = Driver::sized(vec2(1440.0, 900.0));
    d.tap(Text::ShowProject.name());
    d.frame(Vec::new());
    d.tap("Copy: A01 P1");
    d.frame(Vec::new());
    let pattern = d.app.session().cue().pattern;
    assert_ne!(pattern, PatternId(0));
    d.tap(&Text::AddRow.with("A02"));
    d.tap(Text::SongTab.name());
    d.tap(Text::SongModeOf.name());
    assert!(d.app.session().cue().song_mode);
    d.tap(Text::ShowProject.name());
    d.tap(Text::Play.name());
    assert!(d.hear(d.sixteenth() * 2) > 0.01);
    let tick = d.engine.position();
    let frame = d.engine.frame();
    d.loaded = None;

    add_acid(&mut d);
    let project = d.app.session().project();
    let track = project.tracks().last().unwrap();
    let slot = confu_song::slot_of(project, track.seq).unwrap() as usize;
    let patch = d.loaded.as_ref().expect("adding Acid swaps the graph");
    let carry = patch.carry.as_ref().expect("the swap is live");
    assert!(!carry.is_empty() && carry.iter().all(|&(_, to)| to != slot));
    let module = patch
        .modules
        .iter()
        .find(|module| module.slot == slot)
        .unwrap();
    assert_eq!(module.descriptor.id, "confu.seq");
    let expected = [pattern.0 as f32, 1.0, 0.0, 0.0];
    let state = |params: &[f32]| [PATTERN, SONG, MUTE, FILL].map(|index| params[index]);
    assert_eq!(
        state(&module.params),
        expected,
        "initial values in the load"
    );
    assert_eq!(state(d.engine.params(slot).unwrap()), expected);
    assert!(d.engine.playing());
    assert_eq!(d.engine.frame(), frame);
    assert_eq!(d.engine.position(), tick);
    d.hear(128);
    assert!(d.engine.position() > tick, "the running clock advances");
    let mut heads = confu_engine::status::Playheads::default();
    d.engine.playheads(&mut heads);
    let acid = heads
        .of(slot as u16)
        .expect("Acid has a playhead on its first block");
    let first = heads.as_slice().first().unwrap();
    assert_ne!(first.slot, acid.slot);
    assert_eq!((acid.pattern, acid.step), (first.pattern, first.step));
    assert!(acid.step > 0, "Acid joins the arrangement in progress");
}

#[test]
fn instruments_acid_saves_base_sound_separate_sequence() {
    let window = vec2(1600.0, 1100.0);
    let mut d = Driver::sized(window);
    add_acid(&mut d);

    let cutoff = descriptor("confu.acid")
        .unwrap()
        .params
        .iter()
        .find(|param| param.id == "cutoff")
        .unwrap();
    let value = |d: &Driver, label| d.node(label).numeric_value();
    let set = |d: &mut Driver, label, value| {
        d.assist(
            label,
            Action::SetValue,
            Some(ActionData::NumericValue(value)),
        );
        d.frame(Vec::new());
    };
    let choose = |d: &mut Driver, label: &str| {
        d.assist(label, Action::Click, None);
        d.frame(Vec::new());
    };
    let pick = |d: &mut Driver| {
        let at = d.pad(0);
        d.fingers(&[(1, Phase::Down, at)]);
        d.idle(400.0);
        d.fingers(&[(1, Phase::Up, at)]);
        d.frame(Vec::new());
        assert_eq!(d.picks(), [0]);
    };
    let sound = |d: &Driver, param| {
        let project = d.app.session().project();
        let track = &project.tracks()[d.track("Acid")];
        project.param(track.target, param)
    };
    let low = f64::from(cutoff.min);
    let high = f64::from(cutoff.max);
    let locked = Text::StepLockOf.with("Cutoff");
    assert!(d.on("Voicing: Circuit"));
    choose(&mut d, "Voicing: Original");
    set(&mut d, "Cutoff", high);
    assert_eq!(sound(&d, "cutoff"), Some(high));

    d.tap_at(d.pad(0));
    d.frame(Vec::new());
    pick(&mut d);
    assert_eq!(value(&d, &locked), Some(high));
    set(&mut d, &locked, low);
    assert_eq!(sound(&d, "cutoff"), Some(high));
    assert_eq!(d.step_at(0).unwrap().locks, [("cutoff".into(), low)]);
    assert_eq!(value(&d, &locked), Some(low));
    assert_eq!(d.node(&locked).description(), Some(Text::StepLocked.name()));
    choose(&mut d, Text::Done.name());
    assert_eq!(value(&d, "Cutoff"), Some(high));

    let project = Project::from_json(&d.app.session().project().to_json()).unwrap();
    let mut d = Driver::with(project, window);
    d.focus_track("Acid");
    d.tap(Text::InstrumentKey.name());
    d.frame(Vec::new());
    assert!(d.on("Voicing: Original"));
    assert_eq!(value(&d, "Cutoff"), Some(high));
    pick(&mut d);
    assert_eq!(value(&d, &locked), Some(low));
    let remove = Text::RemoveStepLock.name();
    d.tap(remove);
    d.frame(Vec::new());
    choose(&mut d, &Text::RemoveStepLockOf.with("Cutoff"));
    assert_eq!(value(&d, &locked), Some(high));
    assert!(d.step_at(0).unwrap().locks.is_empty());
    assert_eq!(sound(&d, "cutoff"), Some(high));

    assert!(d.on("Waveform: Saw"));
    choose(&mut d, "Waveform: Square");
    assert!(d.on("Waveform: Square"));
    assert_eq!(d.step_at(0).unwrap().locks, [("waveform".into(), 1.0)]);
    d.tap(remove);
    d.frame(Vec::new());
    choose(&mut d, &Text::RemoveStepLockOf.with("Waveform"));
    assert!(d.on("Waveform: Saw"));

    choose(&mut d, Text::Done.name());
    let scroll = d.centre("Cutoff") + vec2(70.0, 0.0);
    d.wheel(scroll, vec2(0.0, -690.0));
    d.frame(Vec::new());
    assert!(!d.on("Accent Note"));
    choose(&mut d, "Accent Note");
    assert!(d.on("Accent Note"));
    assert_eq!(sound(&d, "accented"), Some(1.0));
    pick(&mut d);
    assert!(!d.on("Accent Note"));
    choose(&mut d, "Accent Note");
    assert!(d.step_at(0).unwrap().accent);
    assert!(d.step_at(0).unwrap().locks.is_empty());
    assert_eq!(sound(&d, "accented"), Some(1.0));
}
