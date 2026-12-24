use super::*;
use confu_sdk::EventQueue;

mod fills;

const SR: f64 = 48_000.0;
/// At 187.5 BPM a frame is exactly 1/16 tick and a 1/16 step is 3840
/// frames.
const TEMPO: f64 = 187.5;
const STEP_FRAMES: u64 = 3_840;

fn params() -> Vec<f32> {
    PARAMS.iter().map(|p| p.default).collect()
}

/// Plays `frames` in blocks of `block`; returns (absolute frame, event).
fn run(
    seq: &mut Seq,
    frames: u64,
    block: u64,
    params_at: impl FnMut(u64) -> Vec<f32>,
) -> Vec<(u64, EventKind)> {
    play(seq, 0..frames, block, params_at)
}

/// Plays from `span.start`, as after a seek there.
fn play(
    seq: &mut Seq,
    span: core::ops::Range<u64>,
    block: u64,
    mut params_at: impl FnMut(u64) -> Vec<f32>,
) -> Vec<(u64, EventKind)> {
    let mut out = Vec::new();
    let mut q = EventQueue::new();
    let mut frame = span.start;
    while frame < span.end {
        let n = block.min(span.end - frame);
        let transport = Transport {
            playing: true,
            tempo: TEMPO,
            sample_rate: SR,
            frame,
            restarted: frame == span.start,
            ..Transport::default()
        };
        q.clear();
        let p = params_at(frame);
        seq.process(&mut ProcessContext {
            connected_inputs: 0,
            frames: n as usize,
            params: &p,
            events: &[],
            events_out: &mut q,
            transport: &transport,
            inputs: &[],
            outputs: &mut [],
        });
        q.sort();
        out.extend(
            q.as_slice()
                .iter()
                .map(|e| (frame + u64::from(e.offset), e.kind)),
        );
        frame += n;
    }
    out
}

#[test]
fn recording_uses_rendered_short_lane_decisions_at_sample_boundaries() {
    for block in [127, 128, 257] {
        let mut seq = Seq::new();
        run(&mut seq, 5 * STEP_FRAMES, block, |frame| {
            let mut p = params();
            p[LENGTH] = 3.0;
            if frame > 0 {
                p[PATTERN] = 2.0;
            }
            p
        });
        // A step is a quarter of a beat.
        let on = |steps: f64| seq.record_target(steps * PPQ / 4.0);
        let step = |steps| on(steps).map(|p| (p.pattern, p.step));
        assert_eq!(step(0.0), Some((0, 0)));
        // Nearest step: just ahead of a step is that step.
        assert_eq!(step(0.5), Some((0, 0)));
        assert_eq!(step(0.51), Some((0, 1)));
        assert_eq!(step(1.0), Some((0, 1)));
        assert_eq!(step(2.9), Some((2, 0)));
        assert_eq!(step(3.0), Some((2, 0)));
        assert_eq!(step(4.1), Some((2, 1)));
        // The step after the last block's end is known, later ones are not.
        assert_eq!(step(4.9), Some((2, 2)));
        assert_eq!(step(7.0), None);
        assert_eq!(step(-0.1), None, "before the first");
        let placed = on(3.75).expect("a step");
        assert_eq!((placed.count, placed.at, placed.time), (4, 960.0, -0.25));
        assert_eq!(placed.steps, 240.0);
        seq.reset(&params());
        assert_eq!(seq.record_target(3.0 * PPQ / 4.0), None);
    }
}

/// Swing moves the steps a note is measured from, up to half a step.
#[test]
fn pattern_a3_a_note_belongs_to_the_step_that_plays_nearest() {
    let mut seq = Seq::new();
    run(&mut seq, 4 * STEP_FRAMES, 128, |_| {
        let mut p = params();
        p[SWING] = 1.0;
        p
    });
    let on = |steps: f64| {
        let p = seq.record_target(steps * PPQ / 4.0).expect("a step");
        (p.count, p.time)
    };
    // The steps play at 0, 1.5, 2 and 3.5.
    assert_eq!(on(0.75), (0, 0.75), "halfway is the one before");
    assert_eq!(on(1.0), (1, -0.5));
    assert_eq!(on(1.75), (1, 0.25));
    assert_eq!(on(2.5), (2, 0.5));
    assert_eq!(on(3.0), (3, -0.5));
}

/// Hits recorded at a loop's end belong ahead of its first step: they sound
/// there from the second lap on, not all at once at the start. A step that
/// has only such hits still plays them.
#[test]
fn seq_played_hits_a_loops_end_is_not_heard_at_its_start() {
    let frames = |hits: &[[f32; HIT_FIELDS]]| {
        let mut fields = [0.0f32; FIELDS];
        fields[..5].copy_from_slice(&[0.0, 0.8, 1.0, 0.0, 0.5]);
        for k in 0..LOCKS {
            fields[7 + 2 * k] = -1.0;
        }
        let mut seq = step(&fields);
        assert!(seq.write_data(HITS_BASE, hits.as_flattened()));
        let two = |_| {
            let mut p = params();
            p[LENGTH] = 2.0;
            p
        };
        ons(&run(&mut seq, 3 * STEP_FRAMES, 128, two))
    };
    let (early, on) = ([-0.5, 0.0, 1.0, 0.1], [0.0, 0.0, 1.0, 0.1]);
    let lap = 2 * STEP_FRAMES;
    assert_eq!(frames(&[early, on]), [0, lap - STEP_FRAMES / 2, lap]);
    assert_eq!(frames(&[early]), [0, lap - STEP_FRAMES / 2]);
}

fn ons(events: &[(u64, EventKind)]) -> Vec<u64> {
    events
        .iter()
        .filter(|(_, k)| matches!(k, EventKind::NoteOn { .. }))
        .map(|(f, _)| *f)
        .collect()
}

fn step(fields: &[f32]) -> Seq {
    let mut s = Seq::new();
    assert!(s.write_data(0, fields));
    s
}

#[test]
fn a_chord_starts_every_note_together_and_releases_each_at_the_gate() {
    // C4 with a minor triad on top: 0, +3, +7, and +12, gate half a step.
    let mut fields = [0.0f32; FIELDS];
    fields[..5].copy_from_slice(&[0.0, 0.8, 1.0, 0.0, 0.5]);
    fields[6] = 2.0; // two ratchet hits
    for k in 0..LOCKS {
        fields[7 + 2 * k] = -1.0;
    }
    fields[CHORD_FIELD..CHORD_FIELD + 3].copy_from_slice(&[3.0, 7.0, 12.0]);
    let mut s = step(&fields);
    let events = run(&mut s, STEP_FRAMES, 128, |_| params());
    let on_at = |frame: u64| -> Vec<f32> {
        events
            .iter()
            .filter_map(|(f, k)| match k {
                EventKind::NoteOn { pitch, .. } if *f == frame => Some(*pitch),
                _ => None,
            })
            .collect()
    };
    let chord = [0.0, 0.25, 7.0 / 12.0, 1.0];
    assert_eq!(on_at(0), chord);
    assert_eq!(on_at(1_920), chord, "the ratchet repeats the whole chord");
    assert_eq!(s.hits(), 2, "a hit a repeat, not a note");
    // Every note is released before its retrigger, none left hanging.
    let offs = events
        .iter()
        .filter(|(_, k)| matches!(k, EventKind::NoteOff { .. }))
        .count();
    assert_eq!(offs, 8);
}

#[test]
fn records_from_before_chords_play_no_chord() {
    // The 15-field layout older patches carry.
    let mut fields = [0.0f32; 7 + 2 * LOCKS];
    fields[..5].copy_from_slice(&[0.0, 0.8, 1.0, 0.0, 0.5]);
    fields[6] = 1.0;
    for k in 0..LOCKS {
        fields[7 + 2 * k] = -1.0;
    }
    let mut s = step(&fields);
    assert_eq!(ons(&run(&mut s, STEP_FRAMES, 128, |_| params())), [0]);
    // A multi-step write must use the full layout.
    let mut two = Seq::new();
    assert!(!two.write_data(0, &[fields, fields].concat()));
}

#[test]
fn hits_count_each_repeat_of_the_steps_that_play() {
    // Three hits a step, not on the first loop, and muted on the fourth.
    let loop_frames = 16 * STEP_FRAMES;
    let fields = [0.0, 1.0, 1.0, 0.0, 0.5, Condition::NotFirst.code(), 3.0];
    let laps = |n: u64| {
        let mut s = step(&fields);
        run(&mut s, n * loop_frames, 128, |f| {
            let mut p = params();
            p[MUTE] = f32::from(u8::from(f >= 3 * loop_frames));
            p
        });
        s.hits()
    };
    assert_eq!([1, 2, 3, 4].map(laps), [0, 3, 6, 6]);
}

#[test]
fn ratchets_split_the_step_evenly() {
    let mut s = step(&[0.0, 1.0, 1.0, 0.0, 0.5, 0.0, 4.0]);
    let on = ons(&run(&mut s, STEP_FRAMES, 128, |_| params()));
    assert_eq!(on, [0, 960, 1_920, 2_880]);
}

#[test]
fn mute_silences_trigs_but_lets_sounding_notes_end() {
    // A long note on step 0 of every loop; muted from loop 2 on.
    let loop_frames = 16 * STEP_FRAMES;
    let mut s = step(&[0.0, 1.0, 1.0, 0.0, 8.0]);
    let events = run(&mut s, 4 * loop_frames, 128, |f| {
        let mut p = params();
        p[MUTE] = f32::from(u8::from(f >= loop_frames + 128));
        p
    });
    assert_eq!(ons(&events), [0, loop_frames]);
    let offs: Vec<u64> = events
        .iter()
        .filter(|(_, k)| matches!(k, EventKind::NoteOff { .. }))
        .map(|(f, _)| *f)
        .collect();
    assert_eq!(offs, [8 * STEP_FRAMES, loop_frames + 8 * STEP_FRAMES]);
}

#[test]
fn conditions_choose_loops() {
    let loop_frames = 16 * STEP_FRAMES;
    let loops_played = |code: f32, fill: bool| {
        let mut s = step(&[0.0, 1.0, 1.0, 0.0, 0.5, code]);
        let on = ons(&run(&mut s, 8 * loop_frames, 512, |_| {
            let mut p = params();
            p[FILL] = f32::from(u8::from(fill));
            p
        }));
        on.iter().map(|f| f / loop_frames).collect::<Vec<_>>()
    };
    assert_eq!(loops_played(0.0, false), [0, 1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(
        loops_played(Condition::Every { a: 2, b: 4 }.code(), false),
        [1, 5]
    );
    assert_eq!(
        loops_played(Condition::Every { a: 1, b: 3 }.code(), false),
        [0, 3, 6]
    );
    assert_eq!(loops_played(Condition::First.code(), false), [0]);
    assert_eq!(
        loops_played(Condition::NotFirst.code(), false),
        [1, 2, 3, 4, 5, 6, 7]
    );
    assert_eq!(
        loops_played(Condition::Fill.code(), false),
        Vec::<u64>::new()
    );
    assert_eq!(loops_played(Condition::Fill.code(), true).len(), 8);
    assert_eq!(
        loops_played(Condition::NotFill.code(), true),
        Vec::<u64>::new()
    );
    for c in [
        Condition::Always,
        Condition::Fill,
        Condition::NotFill,
        Condition::First,
        Condition::NotFirst,
        Condition::Every { a: 3, b: 8 },
    ] {
        assert_eq!(Condition::from_code(c.code()), c);
    }
}

#[test]
fn pattern_c11_a_requested_pattern_starts_at_the_playing_loop_end() {
    let mut s = Seq::new();
    s.write_data(0, &[0.0, 1.0]); // pattern 0, step 0
    s.write_data(STEPS + 2, &[0.5, 1.0]); // pattern 1, step 2
    let loop_frames = 16 * STEP_FRAMES;
    // Request pattern 1 a quarter of the way into the first loop.
    let events = run(&mut s, 3 * loop_frames, 128, |frame| {
        let mut p = params();
        p[PATTERN] = if frame >= loop_frames / 4 { 1.0 } else { 0.0 };
        p
    });
    let on = ons(&events);
    assert_eq!(
        on,
        [
            0,
            loop_frames + 2 * STEP_FRAMES,
            2 * loop_frames + 2 * STEP_FRAMES
        ]
    );
}

#[test]
fn song_mode_follows_the_arrangement_and_loops() {
    let mut s = Seq::new();
    s.write_data(0, &[0.0, 1.0]); // pattern 0: step 0
    s.write_data(STEPS + 8, &[0.5, 1.0]); // pattern 1: step 8
    s.write_data(SONG_BASE, &[0.0, 1.0]); // 1 bar of pattern 0
    s.write_data(SONG_BASE + 1, &[1.0, 2.0]); // 2 bars of pattern 1
    let bar = 16 * STEP_FRAMES;
    let on = ons(&run(&mut s, 5 * bar, 333, |_| {
        let mut p = params();
        p[SONG] = 1.0;
        p
    }));
    // Bar 0: pattern 0; bars 1, 2: pattern 1 (step 8); bar 3: loops to 0.
    assert_eq!(
        on,
        [
            0,
            bar + 8 * STEP_FRAMES,
            2 * bar + 8 * STEP_FRAMES,
            3 * bar,
            4 * bar + 8 * STEP_FRAMES
        ]
    );
    assert_eq!(s.song_row_at(2.5 * 4.0 * PPQ), Some((1, 1)));
    assert_eq!(Seq::new().song_row_at(0.0), None);
}

#[test]
fn locks_land_with_their_trig_and_release_at_the_next() {
    let mut s = Seq::new();
    // Step 0 locks param 3 to 2000; step 4 has no lock.
    s.write_data(0, &[0.0, 1.0, 1.0, 0.0, 0.5, 0.0, 1.0, 3.0, 2_000.0]);
    s.write_data(4, &[0.0, 1.0]);
    let events = run(&mut s, 5 * STEP_FRAMES, 128, |_| params());
    let at0: Vec<u8> = events
        .iter()
        .filter(|(f, _)| *f == 0)
        .map(|(_, k)| k.order())
        .collect();
    assert!(events.contains(&(
        0,
        EventKind::Lock {
            param: 3,
            value: 2_000.0
        }
    )));
    let lock = EventKind::Lock {
        param: 0,
        value: 0.0,
    }
    .order();
    let note = EventKind::NoteOn {
        id: confu_sdk::NoteId(0),
        pitch: 0.0,
        velocity: 1.0,
    }
    .order();
    assert_eq!(at0, [lock, note], "lock before note on the same sample");
    assert!(events.contains(&(4 * STEP_FRAMES, EventKind::Unlock { param: 3 })));
}

#[test]
fn output_does_not_depend_on_block_size() {
    let mut fields = Vec::new();
    for i in 0..16 {
        let f = i as f32;
        fields.extend([
            f / 12.0,                           // pitch
            if i % 3 == 0 { 0.0 } else { 0.9 }, // velocity
            0.7,                                // probability
            (f / 16.0) - 0.4,                   // micro
            0.3,                                // length
            [0.0, 21.0, 3.0, 4.0][i % 4],       // condition
            1.0 + (i % 4) as f32,               // ratchet
            2.0,
            f, // a lock
            -1.0,
            0.0,
            -1.0,
            0.0,
            -1.0,
            0.0,
        ]);
    }
    let render = |block: u64| {
        let mut s = Seq::new();
        assert!(s.write_data(0, &fields));
        run(&mut s, 3 * 16 * STEP_FRAMES, block, |_| {
            let mut p = params();
            p[SWING] = 0.4;
            p[SEED] = 9.0;
            p
        })
    };
    let reference = render(128);
    assert!(ons(&reference).len() > 40);
    for block in [1, 37, 1_000, 4_096] {
        assert_eq!(render(block), reference, "block {block}");
    }
}

/// Note-on steps and pitches, for trigs on the grid.
fn trigs(events: &[(u64, EventKind)]) -> Vec<(u64, f32)> {
    let on = |(f, k): &(u64, EventKind)| match *k {
        EventKind::NoteOn { pitch, .. } => {
            assert_eq!(f % STEP_FRAMES, 0, "off the grid: {f}");
            Some((f / STEP_FRAMES, pitch))
        }
        _ => None,
    };
    events.iter().filter_map(on).collect()
}

#[test]
fn pattern_c11_each_pattern_loops_at_its_own_length() {
    let mut s = Seq::new();
    assert!(s.write_data(LENGTH_BASE, &[3.0, 5.0]));
    s.write_data(0, &[0.0, 1.0]); // pattern 0: step 0
    s.write_data(STEPS, &[0.5, 1.0]); // pattern 1: step 0
    // Pattern 1 is requested in step 7; pattern 0 finishes its loop.
    let events = run(&mut s, 20 * STEP_FRAMES, 128, |frame| {
        let mut p = params();
        p[PATTERN] = if frame >= 7 * STEP_FRAMES { 1.0 } else { 0.0 };
        p
    });
    assert_eq!(
        trigs(&events),
        [(0, 0.0), (3, 0.0), (6, 0.0), (9, 0.5), (14, 0.5), (19, 0.5)]
    );
}

#[test]
fn pattern_c11_song_rows_start_their_pattern_on_their_first_bar() {
    let mut s = Seq::new();
    s.write_data(LENGTH_BASE, &[12.0, 32.0]);
    for at in [0, 8, STEPS, STEPS + 20] {
        s.write_data(at, &[0.0, 1.0]);
    }
    for (row, bars) in [(0.0, 1.0), (0.0, 1.0), (1.0, 1.0), (1.0, 2.0)]
        .iter()
        .enumerate()
    {
        s.write_data(SONG_BASE + row, &[bars.0, bars.1]);
    }
    let events = run(&mut s, 96 * STEP_FRAMES, 333, |_| {
        let mut p = params();
        p[SONG] = 1.0;
        p
    });
    let steps: Vec<u64> = trigs(&events).iter().map(|t| t.0).collect();
    // Row 0 loops its 12 steps and is cut at the bar; row 1 starts the
    // same pattern over; a 32-step pattern is cut by its 1-bar row and
    // starts over in the next; then the arrangement loops.
    assert_eq!(steps, [0, 8, 12, 16, 24, 28, 32, 48, 68, 80, 88, 92]);
}

#[test]
fn pattern_c11_song_rows_are_bars_at_every_rate() {
    for (rate, per_bar) in [(0.0, 8), (1.0, 16), (2.0, 32)] {
        let mut s = Seq::new();
        s.write_data(LENGTH_BASE, &[64.0, 64.0]); // no loop within a bar
        s.write_data(0, &[0.0, 1.0]);
        s.write_data(STEPS, &[0.5, 1.0]);
        s.write_data(SONG_BASE, &[0.0, 1.0]);
        s.write_data(SONG_BASE + 1, &[1.0, 1.0]);
        let bar = 16 * STEP_FRAMES;
        let events = run(&mut s, 3 * bar, 128, |_| {
            let mut p = params();
            p[SONG] = 1.0;
            p[RATE] = rate;
            p
        });
        let on: Vec<u64> = ons(&events);
        assert_eq!(on, [0, bar, 2 * bar], "{per_bar} steps a bar");
    }
}

#[test]
fn time_signature_rows_last_as_long_as_their_bars() {
    for (rate, per_eighth) in [(0.0, 1), (1.0, 2), (2.0, 4)] {
        let mut s = Seq::new();
        s.write_data(LENGTH_BASE, &[64.0, 64.0]);
        s.write_data(0, &[0.0, 1.0]);
        s.write_data(STEPS, &[0.5, 1.0]);
        // Two bars of 7/8, then one of 3/4.
        s.write_data(SONG_BASE, &[0.0, 2.0, 7.0]);
        s.write_data(SONG_BASE + 1, &[1.0, 1.0, 6.0]);
        let eighth = 2 * STEP_FRAMES;
        let events = run(&mut s, 21 * eighth, 128, |_| {
            let mut p = params();
            p[SONG] = 1.0;
            p[RATE] = rate;
            p
        });
        let want = [0, 14 * eighth, 20 * eighth];
        assert_eq!(ons(&events), want, "{per_eighth} steps an eighth");
        assert_eq!(s.song_row_at(13.9 * 0.5 * PPQ), Some((0, 0)));
        assert_eq!(s.song_row_at(14.0 * 0.5 * PPQ), Some((1, 1)));
        // Written again without its third value, a row is in 4/4.
        s.write_data(SONG_BASE, &[0.0, 1.0]);
        assert_eq!(s.song_row_at(8.0 * 0.5 * PPQ), Some((1, 1)));
    }
}

#[test]
fn pattern_c11_song_mode_is_joined_and_left_at_a_loop_end() {
    let mut s = Seq::new();
    s.write_data(LENGTH_BASE + 2, &[6.0]);
    s.write_data(0, &[0.0, 1.0]); // pattern 0: steps 0 and 4
    s.write_data(4, &[0.0, 1.0]);
    s.write_data(2 * STEPS, &[1.0, 1.0]); // pattern 2: step 0
    s.write_data(SONG_BASE, &[0.0, 4.0]);
    // Pattern 2 plays; song mode is on from step 8 to step 40.
    let events = run(&mut s, 64 * STEP_FRAMES, 128, |frame| {
        let mut p = params();
        p[PATTERN] = 2.0;
        p[SONG] = f32::from(u8::from((8..40).contains(&(frame / STEP_FRAMES))));
        p
    });
    // It joins at pattern 2's loop end (12), where the arrangement is
    // at step 12 of pattern 0, and leaves at pattern 0's (48).
    assert_eq!(
        trigs(&events),
        [
            (0, 1.0),
            (6, 1.0),
            (16, 0.0),
            (20, 0.0),
            (32, 0.0),
            (36, 0.0),
            (48, 1.0),
            (54, 1.0),
            (60, 1.0)
        ]
    );
}

#[test]
fn pattern_c11_a_seek_in_song_mode_plays_what_playing_through_would() {
    let mut seed = 0x9e37_79b9_u32;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % n
    };
    let mut compared = 0;
    for case in 0..40 {
        let mut fields = Vec::new();
        for i in 0..4 * STEPS {
            // Trigs with chance, conditions and ratchets: all lap-driven.
            let on = next(2) == 0;
            fields.extend([
                (i % 24) as f32 / 12.0,
                if on { 0.8 } else { 0.0 },
                0.6,
                next(9) as f32 / 8.0 - 0.5,
                0.4,
                [0.0, 3.0, 4.0, 21.0, 32.0][next(5)],
                (1 + next(3)) as f32,
            ]);
            fields.extend([-1.0, 0.0].repeat(LOCKS));
            fields.extend([0.0; CHORD]);
        }
        let lengths: Vec<f32> = (0..4).map(|_| (1 + next(STEPS)) as f32).collect();
        let rows: Vec<[f32; 3]> = (0..1 + next(5))
            .map(|_| [next(4) as f32, (1 + next(3)) as f32, (4 + next(12)) as f32])
            .collect();
        let rate = next(3) as f32;
        let swing = next(5) as f32 / 4.0;
        let fresh = || {
            let mut s = Seq::new();
            assert!(s.write_data(0, &fields));
            assert!(s.write_data(LENGTH_BASE, &lengths));
            for (r, row) in rows.iter().enumerate() {
                s.write_data(SONG_BASE + r, row);
            }
            s
        };
        let at = |_| {
            let mut p = params();
            p[SONG] = 1.0;
            p[RATE] = rate;
            p[SWING] = swing;
            p[SEED] = case as f32;
            p
        };
        let end = 40 * 16 * STEP_FRAMES;
        // Early in a step, where the steps before still sound late hits.
        let step = (step_ticks(rate) * 16.0) as u64;
        let from = next((end / step) as usize) as u64 * step + next(step as usize / 4) as u64;
        let notes = |events: Vec<(u64, EventKind)>| -> Vec<(u64, f32, f32)> {
            let on = |(f, k)| match k {
                EventKind::NoteOn {
                    pitch, velocity, ..
                } if f >= from => Some((f, pitch, velocity)),
                _ => None,
            };
            events.into_iter().filter_map(on).collect()
        };
        let played = notes(play(&mut fresh(), 0..end, 512, at));
        let sought = notes(play(&mut fresh(), from..end, 512, at));
        assert_eq!(sought, played, "case {case} from {from}");
        compared += played.len();
    }
    assert!(compared > 1_000, "{compared}");
}

#[test]
fn pattern_c11_late_hits_of_the_last_step_survive_a_pattern_switch() {
    // Pattern 0 ends on a swung, late, ratcheted step; pattern 1 is
    // requested from step 1 and starts at step 16.
    let render = |block| {
        let mut s = Seq::new();
        s.write_data(15, &[0.0, 1.0, 1.0, 0.25, 0.2, 0.0, 4.0]);
        s.write_data(STEPS + 16, &[0.5, 1.0]);
        s.write_data(STEPS, &[0.5, 1.0]);
        ons(&run(&mut s, 24 * STEP_FRAMES, block, |frame| {
            let mut p = params();
            p[PATTERN] = f32::from(u8::from(frame >= STEP_FRAMES));
            p[SWING] = 0.5;
            p
        }))
    };
    // Hits at 15.5, 15.75, 16 and 16.25 steps, and pattern 1 at 16.
    let q = STEP_FRAMES / 4;
    let expected = [62 * q, 63 * q, 64 * q, 64 * q, 65 * q];
    for block in [1, 37, 128, 4_096] {
        assert_eq!(render(block), expected, "block {block}");
    }
}

#[test]
fn pattern_c11_lengths_write_per_pattern_and_clamp() {
    let mut s = Seq::new();
    assert!(s.write_data(LENGTH_BASE + PATTERNS - 2, &[70.0, -3.0]));
    assert_eq!(s.lengths[PATTERNS - 2..], [64, 0]);
    assert!(
        !s.write_data(LENGTH_BASE + PATTERNS - 1, &[1.0, 2.0]),
        "past the bank"
    );
    assert!(s.write_data(LENGTH_BASE + 5, &[f32::NAN]));
    assert!(s.write_data(LENGTH_BASE + 4, &[2.6]));
    assert_eq!(s.lengths[3..7], [0, 3, 0, 0]);
    assert!(s.write_data(SONG_BASE, &[200.0, 1.0]));
    assert_eq!(s.song_row_at(0.0), Some((0, (PATTERNS - 1) as u8)));
}

#[test]
fn pattern_c11_loop_at_places_a_tick_in_the_pattern_playing_there() {
    let st = PPQ / 4.0;
    let mut s = Seq::new();
    s.write_data(LENGTH_BASE + 1, &[5.0]);
    s.write_data(SONG_BASE, &[1.0, 1.0]);
    s.write_data(SONG_BASE + 1, &[0.0, 1.0]);
    let mut p = params();
    p[LENGTH] = 6.0;
    p[SONG] = 1.0;
    run(&mut s, 32 * STEP_FRAMES, 128, |_| p.clone());
    // Row 0: 5-step pattern 1. Row 1, from step 16: pattern 0 at the
    // 6-step length param.
    assert_eq!(s.loop_at(7.5 * st), Some((1, 2.5)));
    assert_eq!(s.loop_at(16.25 * st), Some((0, 0.25)));
    assert_eq!(s.loop_at(29.0 * st), Some((0, 1.0)));
    // Stopped at step 20: parked in row 1.
    let mut q = EventQueue::new();
    s.process(&mut ProcessContext {
        connected_inputs: 0,
        frames: 128,
        params: &p,
        events: &[],
        events_out: &mut q,
        transport: &Transport {
            tempo: TEMPO,
            sample_rate: SR,
            frame: 20 * STEP_FRAMES,
            ..Transport::default()
        },
        inputs: &[],
        outputs: &mut [],
    });
    assert_eq!(s.loop_at(20.5 * st), Some((0, 4.5)));
    assert_eq!(s.loop_at(3.0 * st), None, "before the parked row");
}

/// A row says where the song is in sixteenths, whatever the sequencer's rate
/// and own pattern, and where the pattern it gives every track would be.
#[test]
fn a_section_places_a_tick_in_its_row_and_in_the_pattern_it_gives() {
    let st = PPQ / 4.0;
    let mut s = Seq::new();
    s.write_data(LENGTH_BASE + 1, &[5.0]);
    s.write_data(SONG_BASE, &[1.0, 1.0]);
    // Row 1: this track plays pattern 2 where the others play 1.
    s.write_data(SONG_BASE + 1, &[2.0, 1.0, 8.0, 1.0]);
    let mut p = params();
    p[LENGTH] = 6.0;
    p[SONG] = 1.0;
    run(&mut s, 32 * STEP_FRAMES, 128, |_| p.clone());
    let section = |row, at, pattern, step| {
        Some(Section {
            row,
            at,
            pattern,
            step,
        })
    };
    assert_eq!(s.section_at(7.5 * st), section(0, 7.5, 1, 2.5));
    assert_eq!(s.section_at(29.0 * st), section(1, 13.0, 1, 3.0));
    assert_eq!(s.loop_at(29.0 * st), Some((2, 1.0)), "its own goes on");

    // At eighths its steps are twice as long, the section's place is not.
    let mut slow = Seq::new();
    slow.write_data(SONG_BASE, &[1.0, 1.0]);
    p[RATE] = 0.0;
    run(&mut slow, 8 * STEP_FRAMES, 128, |_| p.clone());
    assert_eq!(slow.section_at(7.0 * st), section(0, 7.0, 1, 3.5));

    // Looping a pattern is in no section.
    p[SONG] = 0.0;
    let mut loops = Seq::new();
    loops.write_data(SONG_BASE, &[1.0, 1.0]);
    run(&mut loops, 8 * STEP_FRAMES, 128, |_| p.clone());
    assert_eq!(loops.section_at(3.0 * st), None);
}

/// Swing on the eighth grid moves the second eighth of a beat, and carries
/// the sixteenths around it: the first beat's steps start 0, 1.5, 3 and 3.5
/// steps in at full swing. On the step grid every second step moves half.
#[test]
fn swing_leans_on_every_second_step_or_every_second_eighth() {
    let starts = |grid: f32, swing: f32, rate: f32| -> Vec<u64> {
        let mut seq = Seq::new();
        for step in 0..8 {
            seq.write_data(step, &[0.0, 1.0]);
        }
        run(&mut seq, 8 * STEP_FRAMES, 128, |_| {
            let mut p = params();
            (p[LENGTH], p[SWING], p[GRID], p[RATE]) = (8.0, swing, grid, rate);
            p
        })
        .into_iter()
        .filter(|(_, e)| matches!(e, EventKind::NoteOn { .. }))
        .map(|(frame, _)| frame)
        .collect()
    };
    let half = STEP_FRAMES / 2;
    let halves = |n: [u64; 8]| n.map(|n| n * half).to_vec();
    assert_eq!(starts(0.0, 0.0, 1.0), halves([0, 2, 4, 6, 8, 10, 12, 14]));
    assert_eq!(starts(0.0, 1.0, 1.0), halves([0, 3, 4, 7, 8, 11, 12, 15]));
    assert_eq!(starts(1.0, 0.0, 1.0), halves([0, 2, 4, 6, 8, 10, 12, 14]));
    assert_eq!(starts(1.0, 1.0, 1.0), halves([0, 3, 6, 7, 8, 11, 14, 15]));
    // A step an eighth long is its own grid, so both agree.
    assert_eq!(starts(0.0, 0.6, 0.0), starts(1.0, 0.6, 0.0));
    // A step of a thirty-second, at its latest, is still found.
    let fine = starts(1.0, 1.0, 2.0);
    assert_eq!(
        fine[..9],
        [0, 3, 6, 9, 12, 13, 14, 15, 16].map(|n| n * half / 2)
    );
}

/// A step 0 with `fields`, and `hits` as `[time, pitch, velocity, length]`.
fn played(fields: &[f32], hits: &[[f32; 4]]) -> Seq {
    let mut seq = step(fields);
    assert!(seq.write_data(HITS_BASE, hits.as_flattened()));
    seq
}

/// Each note's start, pitch and velocity, and its release.
fn notes(events: &[(u64, EventKind)]) -> Vec<(u64, f32, f32, u64)> {
    let start = |&(on, kind): &(u64, EventKind)| match kind {
        EventKind::NoteOn {
            id,
            pitch,
            velocity,
        } => {
            let off = events.iter().find_map(|&(at, kind)| match kind {
                EventKind::NoteOff { id: ended, .. } if ended == id => Some(at),
                _ => None,
            });
            Some((on, pitch, velocity, off.expect("a release")))
        }
        _ => None,
    };
    events.iter().filter_map(start).collect()
}

#[test]
fn played_hits_sound_as_written_in_place_of_the_steps_own_note() {
    // Sixteenth triplets and a last note off the grid, on a step with a
    // ratchet of its own.
    let third = 2.0 / 3.0;
    let hits = [
        [0.0, 0.0, 1.0, 0.25],
        [third, 0.25, 0.5, third],
        [0.75, -0.5, 0.25, 2.0],
    ];
    let mut seq = played(&[0.5, 0.8, 1.0, 0.0, 0.5, 0.0, 4.0], &hits);
    let events = run(&mut seq, 6 * STEP_FRAMES, 128, |_| params());
    let expected = [
        (0, 0.5, 0.8, 960),
        (2_560, 0.75, 0.4, 5_120),
        (2_880, 0.0, 0.2, 10_560),
    ];
    assert_eq!(notes(&events), expected);
    assert_eq!(seq.hits(), 3);

    // Taken away, the step plays as it did.
    assert!(seq.write_data(HITS_BASE, &[0.0, 0.0]));
    seq.reset(&params());
    let events = run(&mut seq, 6 * STEP_FRAMES, 128, |_| params());
    assert_eq!(ons(&events), [0, 960, 1_920, 2_880]);
}

#[test]
fn played_hits_follow_the_steps_condition_locks_swing_and_micro() {
    let hits = [[-0.25, 0.0, 1.0, 0.1], [0.5, 0.0, 1.0, 0.1]];
    let mut seq = Seq::new();
    let fields = [0.0, 1.0, 1.0, 0.125, 0.5, 21.0, 1.0, 3.0, 0.5];
    assert!(seq.write_data(1, &fields));
    assert!(seq.write_data(HITS_BASE + 1, hits.as_flattened()));
    let swung = || {
        let mut p = params();
        (p[LENGTH], p[SWING]) = (4.0, 0.5);
        p
    };
    // On the first of every two loops: swing 1/4 of a step, micro 1/8.
    let events = run(&mut seq, 8 * STEP_FRAMES, 96, |_| swung());
    let base = STEP_FRAMES + 960 + 480;
    assert_eq!(ons(&events), [base - 960, base + 1_920]);
    let locks: Vec<u64> = (events.iter())
        .filter(|(_, kind)| matches!(kind, EventKind::Lock { .. }))
        .map(|&(at, _)| at)
        .collect();
    assert_eq!(locks, [base - 960], "one lock, with the first");
}

#[test]
fn played_hits_do_not_depend_on_block_size() {
    let hits: Vec<[f32; 4]> = (0..48)
        .map(|i| {
            let time = (i / 6) as f32 / 6.0 - 0.6;
            [time, (i % 6) as f32 / 12.0, 1.0, 0.1]
        })
        .collect();
    let sound = |block| {
        let mut seq = Seq::new();
        for at in [0, 3, 4, 15] {
            assert!(seq.write_data(at, &[0.0, 1.0]));
            assert!(seq.write_data(HITS_BASE + at, hits.as_flattened()));
        }
        run(&mut seq, 20 * STEP_FRAMES, block, |_| params())
    };
    let whole = sound(128);
    assert!(ons(&whole).len() > 4 * 48 - 6 * 6);
    for block in [1, 37, 256] {
        let mut other = sound(block);
        let mut whole = whole.clone();
        let key = |e: &(u64, EventKind)| (e.0, format!("{:?}", e.1));
        other.sort_by_key(key);
        whole.sort_by_key(key);
        assert_eq!(other, whole, "{block}");
    }
}

/// Any run of writes leaves each step with what was last written to it, as
/// long as a track keeps to its share: the change from one full song to
/// another always fits.
#[test]
fn played_hits_fit_while_one_full_song_replaces_another() {
    let mut seq = Seq::new();
    let read = |seq: &Seq, offset: usize| {
        let (mut at, mut found) = (seq.played.first(offset), Vec::new());
        while let Some((hit, next)) = seq.played.at(at) {
            found.push([hit.time, hit.pitch, hit.velocity, hit.length]);
            at = next;
        }
        found
    };
    let full = TRACK_HITS / STEP_HITS;
    let song = |round: usize| {
        let hits = move |step: usize| {
            let hit = |i: usize| {
                [
                    i as f32 / 128.0,
                    round as f32,
                    0.5,
                    1.0 + step as f32 / 64.0,
                ]
            };
            (0..STEP_HITS).map(hit).collect::<Vec<_>>()
        };
        // Every round fills other steps, in part the last round's.
        (0..full).map(move |i| (i * 3 + round * 5, hits(i)))
    };
    for round in 0..5 {
        for (step, hits) in song(round + 1) {
            assert!(seq.write_data(HITS_BASE + step, hits.as_flattened()));
        }
        let kept: Vec<usize> = song(round + 1).map(|(step, _)| step).collect();
        for (step, _) in song(round).filter(|(step, _)| !kept.contains(step)) {
            assert!(seq.write_data(HITS_BASE + step, &[0.0, 0.0]));
        }
        for (step, hits) in song(round + 1) {
            assert_eq!(read(&seq, step), hits);
        }
    }
    let many = vec![0.0; (STEP_HITS + 1) * HIT_FIELDS];
    assert!(!seq.write_data(HITS_BASE, &many), "too many for a step");
    assert!(!seq.write_data(SONG_FILL_BASE + 1, &[0.0; 4]));
}
