//! What the engine reports of the sound to a page's meters: each channel's
//! level, and the gain of what turns it down.

use confu_engine::{Engine, Patch};

use crate::engine::{EXACT_TEMPO, SR, render_sliced};

/// The kick through a mixer's third channel at `gain` dB. An LFO on the
/// second one cuts every block into pieces of 32 frames.
fn kick_in_a_mixer(gain: f32) -> Patch {
    Patch::from_json(
        &format!(
            r#"{{"tempo": {EXACT_TEMPO}, "modules": [
            {{"slot": 0, "type": "confu.seq", "data": [[1, 0, 1, 1, 0, 0.5]]}},
            {{"slot": 1, "type": "confu.drums"}},
            {{"slot": 2, "type": "confu.mixer", "params": {{"ch3_gain": {gain}}},
             "modulation": [{{"param": "ch2_gain", "sources": [{{"from": [3, "out"], "amount": 0.5}}]}}]}},
            {{"slot": 3, "type": "confu.lfo", "params": {{"rate": 4}}}}
        ],
        "cables": [
            {{"from": [0, "events"], "to": [1, "events"]}},
            {{"from": [1, "out"], "to": [2, "ch3"]}}
        ],
        "output": [2, "l"]}}"#
        ),
        &confu_modules::MODULES,
    )
    .unwrap()
}

#[test]
fn a_channel_level_is_its_loudest_sample_since_the_last_report() {
    use confu_engine::status::Levels;
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &kick_in_a_mixer(-6.0));
    let mut levels = Levels::default();
    e.play();
    let mut heard = 0;
    for _ in 0..60 {
        // About a thirtieth of a second, as a host reports.
        render_sliced(&mut e, 12 * 128, 128);
        e.take_levels(&mut levels);
        // The one channel playing is all the mixer puts out.
        let [l, r] = e.take_peak(2);
        let reported: Vec<_> = levels
            .as_slice()
            .iter()
            .map(|at| (at.slot, at.channel, at.clips, at.peak))
            .collect();
        if l.max(r) == 0.0 {
            assert_eq!(reported, [], "silence is left out");
        } else {
            assert_eq!(reported, [(2, 2, 0, l.max(r))]);
            heard += 1;
        }
    }
    assert!((10..60).contains(&heard), "the kick plays and rests");
}

#[test]
fn a_channel_counts_the_reports_that_reached_full_scale() {
    use confu_engine::status::Levels;
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &kick_in_a_mixer(12.0));
    let mut levels = Levels::default();
    e.play();
    let mut clips = 0;
    let mut last = 0.0;
    for _ in 0..60 {
        render_sliced(&mut e, 12 * 128, 128);
        e.take_levels(&mut levels);
        for at in levels.as_slice() {
            clips += u8::from(at.peak >= 1.0);
            assert_eq!((at.slot, at.channel, at.clips), (2, 2, clips));
            last = at.peak;
        }
    }
    assert!(clips > 1, "each loud report counts: {clips}");
    // It keeps the count while silent, so a page that skips a report sees it.
    e.stop();
    render_sliced(&mut e, 4 * SR as usize, 128);
    e.take_levels(&mut levels);
    e.take_levels(&mut levels);
    let kept: Vec<_> = levels
        .as_slice()
        .iter()
        .map(|at| (at.clips, at.peak))
        .collect();
    assert_eq!(kept, [(clips, 0.0)], "after {last}");
}

#[test]
fn a_group_reports_the_level_it_puts_out() {
    use confu_engine::status::Levels;
    let patch = Patch::from_json(
        &format!(
            r#"{{"tempo": {EXACT_TEMPO}, "modules": [
            {{"slot": 0, "type": "confu.seq", "data": [[0, 0, 1, 1, 0, 0.5]]}},
            {{"slot": 1, "type": "confu.drums"}},
            {{"slot": 2, "type": "confu.mixer", "params": {{"ch1_bus": 1}}}},
            {{"slot": 3, "type": "confu.group", "params": {{"gain": -9, "pan": 0.4}}}}
        ],
        "cables": [
            {{"from": [0, "events"], "to": [1, "events"]}},
            {{"from": [1, "out"], "to": [2, "ch1"]}},
            {{"from": [2, "bus_a_l"], "to": [3, "l"]}},
            {{"from": [2, "bus_a_r"], "to": [3, "r"]}}
        ],
        "output": [3, "l", "r"]}}"#
        ),
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
    e.play();
    render_sliced(&mut e, 40 * 128, 128);
    let mut levels = Levels::default();
    e.take_levels(&mut levels);
    let [channel, group] = levels.as_slice() else {
        panic!("a channel and its group: {levels:?}");
    };
    assert_eq!((channel.slot, channel.channel), (2, 0));
    assert_eq!((group.slot, group.channel), (3, 0));
    let [l, r] = e.take_peak(3);
    assert!(r > l, "it is balanced to the right");
    assert_eq!(group.peak, r);
    assert!(channel.peak > group.peak, "each after its own fader");
}

#[test]
fn before_the_fader_a_level_ignores_fader_pan_and_mute() {
    use confu_engine::status::Levels;
    // A kick on a channel that is down, panned and muted, into a group and
    // a return that are down too; and the same with every fader at rest.
    let patch = |strip: &str, group: &str, ret: f32| {
        Patch::from_json(
            &format!(
                r#"{{"tempo": {EXACT_TEMPO}, "modules": [
                {{"slot": 0, "type": "confu.seq", "data": [[0, 0, 1, 1, 0, 0.5]]}},
                {{"slot": 1, "type": "confu.drums"}},
                {{"slot": 2, "type": "confu.mixer", "params": {strip}}},
                {{"slot": 3, "type": "confu.group", "params": {group}}},
                {{"slot": 4, "type": "confu.master", "params": {{"return_a": {ret}}}}}
            ],
            "cables": [
                {{"from": [0, "events"], "to": [1, "events"]}},
                {{"from": [1, "out"], "to": [2, "ch1"]}},
                {{"from": [1, "out"], "to": [3, "l"]}},
                {{"from": [1, "out"], "to": [3, "r"]}},
                {{"from": [1, "out"], "to": [4, "return_a_l"]}},
                {{"from": [1, "out"], "to": [4, "return_a_r"]}}
            ],
            "output": [4, "l", "r"]}}"#
            ),
            &confu_modules::MODULES,
        )
        .unwrap()
    };
    let low = patch(
        r#"{"ch1_gain": -40, "ch1_pan": 0.7, "ch1_mute": 1}"#,
        r#"{"gain": -40, "pan": -0.7, "mute": 1}"#,
        0.01,
    );
    let heard = |e: &mut Engine| {
        let mut levels = Levels::default();
        e.seek(0.0);
        e.play();
        render_sliced(e, 40 * 128, 128);
        e.take_levels(&mut levels);
        let [kick, _] = e.take_peak(1);
        let peaks: Vec<_> = levels
            .as_slice()
            .iter()
            .map(|at| (at.slot, at.peak))
            .collect();
        (kick, peaks)
    };
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &low);
    let (kick, after) = heard(&mut e);
    assert!(kick > 0.1);
    assert_eq!(after.len(), 1, "two are muted: {after:?}");
    assert!(
        (after[0].1 - kick * 0.01).abs() < 1e-4,
        "the return is down"
    );

    e.stop();
    e.reset();
    e.set_prefader(true);
    let (kick, before) = heard(&mut e);
    assert_eq!(before, [(2, kick), (3, kick), (4, kick)]);

    // A song loaded later is measured the same way.
    e.load(&patch("{}", "{}", 1.0));
    let (kick, before) = heard(&mut e);
    assert_eq!(before, [(2, kick), (3, kick), (4, kick)]);
    e.stop();
    e.reset();
    e.set_prefader(false);
    let (_, after) = heard(&mut e);
    assert_eq!(after.len(), 3);
    assert_ne!(after[0], before[0], "after the fader again");
}

/// Every module that turns the sound down reports by how much, and only
/// while it does: a compressor doing nothing is left out.
/// Coalition tells each band's cut apart: the band whose knob is up, and
/// nothing of one whose knob is at rest.
#[test]
fn a_multiband_reports_each_bands_own_cut() {
    use confu_engine::status::Gains;
    let cuts = |[low, high]: [f32; 2]| {
        let patch = Patch::from_json(
            &format!(
                r#"{{"tempo": {EXACT_TEMPO}, "modules": [
                {{"slot": 0, "type": "confu.osc", "params": {{"freq": 60}}}},
                {{"slot": 1, "type": "confu.multiband", "params": {{"low": {low}, "high": {high}}}}}
            ],
            "cables": [
                {{"from": [0, "out"], "to": [1, "l"]}},
                {{"from": [0, "out"], "to": [1, "r"]}}
            ],
            "output": [1, "l", "r"]}}"#
            ),
            &confu_modules::MODULES,
        )
        .unwrap();
        let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
        e.play();
        render_sliced(&mut e, SR as usize / 2, 128);
        let mut gains = Gains::default();
        e.gains(&mut gains);
        gains.cuts(1)
    };
    let [low, mid, high] = cuts([1.0, 0.0]);
    assert!(low >= 2 && [mid, high] == [0, 0], "{low} {mid} {high}");
    let [low, mid, high] = cuts([0.0, 1.0]);
    assert!(high >= 2 && [low, mid] == [0, 0], "{low} {mid} {high}");
    assert_eq!(cuts([0.0, 0.0]), [0; 3], "at rest");
}

#[test]
fn what_turns_the_sound_down_reports_its_gain() {
    use confu_engine::status::Gains;
    let patch = Patch::from_json(
        &format!(
            r#"{{"tempo": {EXACT_TEMPO}, "modules": [
            {{"slot": 0, "type": "confu.seq", "data": [[0, 0, 1, 1, 0, 0.5]]}},
            {{"slot": 1, "type": "confu.drums"}},
            {{"slot": 2, "type": "confu.compressor", "params": {{"suppress": 0}}}},
            {{"slot": 3, "type": "confu.compressor", "params": {{"suppress": 1}}}},
            {{"slot": 4, "type": "confu.limiter", "params": {{"ceiling": -12}}}}
        ],
        "cables": [
            {{"from": [0, "events"], "to": [1, "events"]}},
            {{"from": [1, "out"], "to": [2, "l"]}},
            {{"from": [1, "out"], "to": [2, "r"]}},
            {{"from": [1, "out"], "to": [3, "l"]}},
            {{"from": [1, "out"], "to": [3, "r"]}},
            {{"from": [1, "out"], "to": [4, "l"]}},
            {{"from": [1, "out"], "to": [4, "r"]}}
        ],
        "output": [4, "l", "r"]}}"#
        ),
        &confu_modules::MODULES,
    )
    .unwrap();
    let mut e = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
    let mut gains = Gains::default();
    e.gains(&mut gains);
    assert!(gains.as_slice().is_empty(), "before a sound");
    e.play();
    render_sliced(&mut e, 10 * 128, 128);
    e.gains(&mut gains);
    let slots: Vec<_> = gains.as_slice().iter().map(|g| g.slot).collect();
    assert_eq!(slots, [3, 4], "{gains:?}");
    for at in gains.as_slice() {
        assert_eq!(at.gain, e.display_gain(at.slot.into()));
        assert!((0.0..1.0).contains(&at.gain), "{at:?}");
        assert_eq!(gains.of(at.slot), at.gain);
    }
    assert_eq!(gains.of(2), 1.0);
    assert_eq!(gains.cuts(3), [0; 3], "it has one band");
    // In silence they let go, the limiter's slow stage last.
    e.stop();
    render_sliced(&mut e, 4 * SR as usize, 128);
    e.gains(&mut gains);
    for slot in [3, 4] {
        assert!(gains.of(slot) > 0.999, "{}", gains.of(slot));
    }
}
