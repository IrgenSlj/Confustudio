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
    d.tap(Text::CopyPlaying.name());
    d.frame(Vec::new());
    let pattern = d.app.session().cue().pattern;
    assert_ne!(pattern, PatternId(0));
    d.tap(&Text::AddRow.with("A02"));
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
