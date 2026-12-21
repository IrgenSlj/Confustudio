//! The lower-left tab switches the track strip into a playable surface.

use super::*;

#[test]
fn track_pads_play_their_own_roots_and_voices() {
    let phone = vec2(375.0, 812.0);
    let mut d = Driver::sized(phone);
    let tab = "Track pad play mode";
    let at = d.centre(tab);
    assert!((0.0..phone.x).contains(&at.x) && (0.0..phone.y).contains(&at.y));
    let left = d.node(tab).bounds().unwrap();
    let right = d.node(Text::ShowSequencer.name()).bounds().unwrap();
    assert!(((left.x1 - left.x0) - (right.x1 - right.x0)).abs() < 0.01);
    assert!(left.x0 >= 0.0, "the whole tab fits on the phone");
    assert!(!d.on(tab));

    let tracks = d.app.session().project().tracks();
    let drum = tracks.iter().find(|t| t.voice().is_some()).unwrap();
    let melodic = tracks
        .iter()
        .find(|t| matches!(t.kind, confu_song::TrackKind::Melodic { root, .. } if root != 0.0))
        .unwrap();
    let (drum_name, drum_seq, drum_pitch) =
        (drum.name.clone(), drum.seq, drum.voice().unwrap() as f32);
    let confu_song::TrackKind::Melodic { root, .. } = melodic.kind else {
        unreachable!()
    };
    let (melody_name, melody_seq) = (melodic.name.clone(), melodic.seq);
    let slot = |seq| {
        d.loaded
            .as_ref()
            .unwrap()
            .midi
            .iter()
            .find(|r| r.track == seq)
            .unwrap()
            .slot as u16
    };
    let (drum_slot, melody_slot) = (slot(drum_seq), slot(melody_seq));
    d.tap(&drum_name);
    let focused = d.app.session().selection().track();
    assert_eq!(focused, Some(drum_seq));
    assert!(d.sent().is_empty());

    d.tap(tab);
    d.frame(Vec::new());
    assert!(d.on(tab));
    let (drum_at, melody_at) = (d.centre(&drum_name), d.centre(&melody_name));
    d.fingers(&[(1, Phase::Down, drum_at), (2, Phase::Down, melody_at)]);
    let notes = d.sent();
    assert!(
        matches!(notes.as_slice(), [(a, true, p, _), (b, true, q, _)]
        if (*a, *p, *b, *q) == (drum_slot, drum_pitch, melody_slot, root as f32))
    );
    assert!(d.hear(4096) > 0.001);
    assert!(!d.playing());
    assert_eq!(d.app.session().selection().track(), focused);
    d.fingers(&[(1, Phase::Up, drum_at)]);
    assert_eq!(d.sent(), [(drum_slot, false, drum_pitch, 0.0)]);
    d.fingers(&[(2, Phase::Cancel, melody_at)]);
    assert_eq!(d.sent(), [(melody_slot, false, root as f32, 0.0)]);

    d.assist(&melody_name, Action::Click, None);
    assert!(matches!(d.sent().as_slice(), [(slot, true, pitch, _)]
        if (*slot, *pitch) == (melody_slot, root as f32)));
    d.idle(400.0);
    assert_eq!(d.sent(), [(melody_slot, false, root as f32, 0.0)]);
    assert_eq!(d.app.session().selection().track(), focused);

    d.fingers(&[(3, Phase::Down, melody_at)]);
    assert!(matches!(d.sent().as_slice(), [(_, true, _, _)]));
    d.tap(tab);
    d.frame(Vec::new());
    assert!(!d.on(tab));
    d.fingers(&[(3, Phase::Up, melody_at)]);
    assert_eq!(d.sent(), [(melody_slot, false, root as f32, 0.0)]);
    assert_eq!(d.app.session().selection().track(), focused);
    d.tap(&melody_name);
    assert_eq!(d.app.session().selection().track(), Some(melody_seq));
    assert!(d.sent().is_empty());
    assert!(!d.can_undo());
}
