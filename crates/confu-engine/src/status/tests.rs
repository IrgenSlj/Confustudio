//! Tests of the status record and its pinned bytes.

use super::*;
use confu_sdk::track::{Point, Track};

/// The status pinned by `tests/protocol/status.hex`.
pub(crate) fn pinned() -> Status {
    Status {
        flags: PLAYING | step_flags(Step::Draft),
        counters: Counters {
            frames: 0x0102_0304_0506_0708,
            late_events: 2,
            dropped_events: 3,
            dropped_midi: 4,
            lost_midi: 5,
            trips: 6,
        },
        ticks: 1920.5,
        peak: [0.5, -0.0],
        load: 0.75,
        worst: 1.25,
        xruns: 7,
        dropped_frames: 8,
        timer_errors: 9,
        playheads: heads(&[(3, 1, 5, 0x0201), (9, 0, 63, 0xfffe)]),
        callback_load: 0.5,
        callback_worst: 1.5,
        callback_over: 10,
        steady: 0.25,
        clips: 2,
        levels: levels(&[(5, 3, 0, 0.5), (7, 1, 255, 1.5)]),
        gains: gains(&[(4, 0.5), (0x0102, 0.25)]),
        // Under the floor, on it, and up by 1.5 dB a band.
        bands: Some(Bands::new(
            0x0304,
            &core::array::from_fn(|i| i as f32 * 1.5 - 97.5),
        )),
        loudness: Some(Loudness {
            momentary: -9.5,
            short_term: -12.25,
            integrated: -14.0,
        }),
        // A ramp, its lowest under its highest, out of range at the end.
        sight: Some(Sight {
            slot: 0x0506,
            rms: 0.125,
            picture: Picture::wave(&core::array::from_fn(|i| i as f32 / 300.0 - 0.5)),
        }),
        heard: HeardNotes {
            ear: 0x0201,
            slot: 0x0708,
            notes: notes(2),
        },
        trip: Trip::new(0x0301, 0x0405, &[0.5, -2.0]),
        tracks: deck(),
        led: Led {
            tempo: 120.25,
            turns: 0x0304,
            port: Some(2),
            on: true,
        },
    }
}

fn notes(count: u8) -> Few<Heard, HEARD> {
    let mut notes = Few::default();
    for i in 0..count {
        assert!(notes.push(Heard {
            pattern: i,
            step: 63 - i,
            made: i % 2 == 1,
            passed: i % 3 == 1,
            free: i % 2 == 0,
            count: 0x0001_0203 + u32::from(i),
            time: -0.25,
            pitch: f32::from(i) / 12.0,
            velocity: 0.75,
            length: 1.5,
        }));
    }
    notes
}

#[test]
fn the_notes_heard_keep_to_their_room() {
    let mut full = notes(HEARD as u8);
    assert!(!full.push(Heard::default()), "full");
    let status = Status {
        heard: HeardNotes {
            notes: full,
            ..HeardNotes::default()
        },
        ..Status::default()
    };
    // A count past the room reads as many as fit.
    let mut bytes = status.encode();
    bytes[HEARD_AT] = 0xff;
    assert_eq!(Status::decode(&bytes), Some(status));
}

fn gains(list: &[(u16, f32)]) -> Gains {
    let mut gains = Gains::default();
    for &(slot, gain) in list {
        let cuts = if slot == 4 { [6, 0, MOST_CUT] } else { [0; 3] };
        assert!(gains.push(Gain { slot, cuts, gain }));
    }
    gains
}

fn levels(list: &[(u16, u8, u8, f32)]) -> Levels {
    let mut levels = Levels::default();
    for &(slot, channel, clips, peak) in list {
        assert!(levels.push(Level {
            slot,
            channel,
            clips,
            peak,
        }));
    }
    levels
}

fn heads(list: &[(u16, u8, u8, u16)]) -> Playheads {
    let mut heads = Playheads::default();
    for &(slot, pattern, step, hits) in list {
        assert!(heads.push(Playhead {
            slot,
            pattern,
            step,
            hits,
        }));
    }
    heads
}

fn deck() -> Tracks {
    let mut cues = [None; 9];
    cues[2] = Some(Point {
        at: 96_000,
        length: 0,
    });
    let mut tracks = Tracks::default();
    tracks.push(
        0x0102,
        Track {
            head: 0x0003_0201,
            round: Some(Point {
                at: 48_000,
                length: 24_000,
            }),
            looping: true,
            cues,
            ..Track::default()
        },
    );
    tracks
}

fn fixture() -> Vec<u8> {
    let text = include_str!("../../../../tests/protocol/status.hex").trim();
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn the_status_matches_the_shared_fixture() {
    assert_eq!(pinned().encode().as_slice(), fixture());
    assert_eq!(Status::decode(&fixture()), Some(pinned()));
    assert_eq!(fixture()[2], 0b1001, "playing, at draft");
    assert_eq!(pinned().step(), Step::Draft);
    assert_eq!(
        pinned().playheads.of(9),
        Some(Playhead {
            slot: 9,
            pattern: 0,
            step: 63,
            hits: 0xfffe,
        })
    );
    assert_eq!(pinned().playheads.of(4), None);
}

#[test]
fn the_playheads_keep_to_their_room() {
    let mut heads = Playheads::default();
    for slot in 0..PLAYHEADS as u16 {
        assert!(heads.push(Playhead {
            slot,
            ..Playhead::default()
        }));
    }
    assert!(!heads.push(Playhead::default()), "full");
    let status = Status {
        playheads: heads,
        ..Status::default()
    };
    assert_eq!(Status::decode(&status.encode()), Some(status));
    // A count past the room reads as many as fit.
    let mut bytes = status.encode();
    bytes[96] = 0xff;
    assert_eq!(Status::decode(&bytes), Some(status));
    heads.clear();
    assert!(heads.as_slice().is_empty());
}

#[test]
fn the_levels_keep_to_their_room_and_a_clip_is_never_none() {
    let mut full = Levels::default();
    for channel in 0..LEVELS as u8 {
        assert!(full.push(Level {
            channel,
            ..Level::default()
        }));
    }
    assert!(!full.push(Level::default()), "full");
    let status = Status {
        levels: full,
        ..Status::default()
    };
    // A count past the room reads as many as fit.
    let mut bytes = status.encode();
    bytes[COUNT_AT] = 0xff;
    assert_eq!(Status::decode(&bytes), Some(status));
    assert_eq!([0, 1, 254, 255].map(next_clip), [1, 2, 255, 1]);
}

#[test]
fn the_gains_keep_to_their_room_and_one_not_reported_is_at_rest() {
    let mut full = Gains::default();
    for slot in 0..GAINS as u16 {
        let cuts = [slot as u8, 1, 2];
        let gain = 0.5;
        assert!(full.push(Gain { slot, cuts, gain }));
    }
    assert!(!full.push(Gain::default()), "full");
    let status = Status {
        gains: full,
        ..Status::default()
    };
    // A count past the room reads as many as fit.
    let mut bytes = status.encode();
    bytes[GAIN_COUNT_AT] = 0xff;
    assert_eq!(Status::decode(&bytes), Some(status));
    assert_eq!([0, 31, 32].map(|slot| full.of(slot)), [0.5, 0.5, 1.0]);
    assert_eq!([31, 32].map(|slot| full.cuts(slot)), [[31, 1, 2], [0; 3]]);
    let told = [-1.0, 0.4, 0.6, 12.2, 90.0].map(cut);
    assert_eq!(told, [0, 0, 1, 12, MOST_CUT], "whole decibels");
}

#[test]
fn a_later_longer_status_still_reads_and_a_short_one_does_not() {
    let len = |bytes: &mut Vec<u8>, len: usize| {
        bytes[..2].copy_from_slice(&u16::try_from(len).unwrap().to_le_bytes());
    };
    let mut longer = fixture();
    len(&mut longer, LEN + 8);
    longer.extend([0xee; 8]);
    assert_eq!(Status::decode(&longer), Some(pinned()));
    // A length past the bytes, or short of this version, is refused.
    assert_eq!(Status::decode(&longer[..LEN]), None);
    let mut short = fixture();
    len(&mut short, LEN - 4);
    assert_eq!(Status::decode(&short), None);
    assert_eq!(Status::decode(&fixture()[..LEN - 1]), None);
}
