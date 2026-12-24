use super::*;

/// Steps a sequencer of `length` steps plays of 48 from step `from` on,
/// every one of them set to `code`, with pattern 0 held over `fills`.
fn played(length: f32, code: Condition, fills: &[f32], from: u64, hold: bool) -> Vec<u64> {
    let mut seq = Seq::new();
    for i in 0..STEPS {
        assert!(seq.write_data(i, &[0.0, 1.0, 1.0, 0.0, 0.5, code.code()]));
    }
    assert!(seq.write_data(LENGTH_BASE, &[length]));
    assert!(seq.write_data(FILL_BASE, fills));
    let span = from * STEP_FRAMES..48 * STEP_FRAMES;
    let on = ons(&play(&mut seq, span, 512, |_| {
        let mut p = params();
        p[FILL] = f32::from(u8::from(hold));
        p
    }));
    on.iter().map(|f| f / STEP_FRAMES).collect()
}

/// A shorter track counts the loop of the longest one, wherever the song
/// starts; a hand on FILL adds to what is written.
#[test]
fn perform_record_held_effects_fills_play_by_themselves() {
    let fills = [32.0, 14.0, 15.0, 30.0];
    for length in [8.0, 16.0, 32.0] {
        let fill = |from, hold| played(length, Condition::Fill, &fills, from, hold);
        assert_eq!(fill(0, false), [14, 15, 30, 46, 47], "{length}");
        assert_eq!(fill(16, false), [30, 46, 47], "{length} from step 16");
        assert_eq!(fill(0, true).len(), 48, "{length}");
        let not = played(length, Condition::NotFill, &fills, 0, false);
        assert_eq!(not.len(), 48 - 5, "{length}");
        assert!(!not.contains(&14) && not.contains(&31));
    }
}

/// Written over with nothing, or with what is no fill, none play.
#[test]
fn perform_record_held_effects_no_fills_are_none() {
    let bad: [&[f32]; 7] = [
        &[0.0, 0.0],
        &[],
        &[16.0],
        &[65.0, 1.0],
        &[f32::NAN, 1.0],
        &[-3.0, 1.0],
        &[16.0, f32::NAN, 64.0, -1.0],
    ];
    for fills in bad {
        let fill = played(16.0, Condition::Fill, fills, 0, false);
        assert!(fill.is_empty(), "{fills:?}: {fill:?}");
    }
    assert!(!Seq::new().write_data(SONG_FILL_BASE + 1, &[16.0, 1.0]));
}

/// The loop counts from the step a pattern starts on, in a song and when
/// another pattern is cued.
#[test]
fn perform_record_held_effects_fills_start_with_their_pattern() {
    let mut seq = Seq::new();
    for i in 0..2 * STEPS {
        assert!(seq.write_data(i, &[0.0, 1.0, 1.0, 0.0, 0.5, Condition::Fill.code()]));
    }
    assert!(seq.write_data(LENGTH_BASE, &[8.0, 8.0]));
    assert!(seq.write_data(FILL_BASE + 1, &[16.0, 9.0]));
    let on = ons(&run(&mut seq, 48 * STEP_FRAMES, 512, |frame| {
        let mut p = params();
        p[PATTERN] = f32::from(u8::from(frame > 2 * STEP_FRAMES));
        p
    }));
    let steps: Vec<_> = on.iter().map(|f| f / STEP_FRAMES).collect();
    assert_eq!(steps, [17, 33], "it began on step 8");

    assert!(seq.write_data(SONG_BASE, &[0.0, 1.0]));
    assert!(seq.write_data(SONG_BASE + 1, &[1.0, 1.0]));
    let on = ons(&run(&mut seq, 48 * STEP_FRAMES, 512, |_| {
        let mut p = params();
        p[SONG] = 1.0;
        p
    }));
    let steps: Vec<_> = on.iter().map(|f| f / STEP_FRAMES).collect();
    assert_eq!(steps, [25], "its row begins on step 16");
}

/// A row says when FILL is held and when not, over its pattern, and leaves
/// the rest to it; at every rate, and not outside the song.
#[test]
fn a_songs_rows_hold_fill_over_their_patterns() {
    let steps = |rate: f32, song: bool| {
        let mut seq = Seq::new();
        for i in 0..STEPS {
            seq.write_data(i, &[0.0, 1.0, 1.0, 0.0, 0.5, Condition::Fill.code()]);
        }
        seq.write_data(FILL_BASE, &[16.0, 2.0, 12.0]);
        seq.write_data(SONG_BASE, &[0.0, 1.0]);
        seq.write_data(SONG_BASE + 1, &[0.0, 1.0]);
        let rows = [1.0, 4.0, 1.0, 1.0, 6.0, 0.0, 1.0, 12.0, 2.0];
        assert!(seq.write_data(SONG_FILL_BASE, &rows));
        let on = ons(&play(&mut seq, 0..32 * STEP_FRAMES, 512, |_| {
            let mut p = params();
            p[RATE] = rate;
            p[SONG] = f32::from(u8::from(song));
            p
        }));
        let at = on.iter().map(|f| *f as f64 / STEP_FRAMES as f64);
        at.collect::<Vec<_>>()
    };
    // Row 0 as its pattern; row 1 from its start on, off at 6, its own at 12.
    let own = [2.0, 12.0];
    let row = [16.0, 17.0, 18.0, 19.0, 20.0, 21.0, 28.0];
    assert_eq!(steps(1.0, true), [&own[..], &row[..]].concat());
    assert_eq!(steps(1.0, false), [2.0, 12.0, 18.0, 28.0], "no song");
    // At eighths: steps 0, 1 and 2 of row 1 are its sixteenths 0, 2 and 4.
    assert_eq!(steps(0.0, true), [4.0, 16.0, 18.0, 20.0]);

    let mut seq = Seq::new();
    let many = [0.0; 3 * (SONG_FILLS + 1)];
    assert!(!seq.write_data(SONG_FILL_BASE, &many));
    assert!(seq.write_data(SONG_FILL_BASE, &many[3..]));
}
