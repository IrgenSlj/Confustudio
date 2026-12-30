//! The break (B10): an instrument that can't keep time fades and stops, and
//! goes on as the player picks.

#![allow(unsafe_code, reason = "the C ABI")]

use super::stage::Host;
use confu_web::{confu_mode, confu_status, confu_timed, confu_underrun, status};

const BEAT: &str = include_str!("../../../../examples/beat.json");
const PERIOD: f32 = 128.0 / 48_000.0;

fn playing() -> Host {
    let host = Host::new();
    assert_eq!(host.load(BEAT), 0);
    host.stage();
    host.play();
    host
}

/// `seconds` of blocks that each took `load` of their time; the loudest
/// sample of the last of them.
fn run(host: &Host, load: f32, seconds: f32) -> f32 {
    let mut last = 0.0;
    for _ in 0..(seconds / PERIOD) as usize {
        last = host.block();
        // SAFETY: a live engine.
        unsafe { confu_timed(host.0, load * PERIOD) };
    }
    last
}

fn flags(host: &Host) -> u16 {
    // SAFETY: a live engine; the status is `status::LEN` bytes.
    let s = unsafe { core::slice::from_raw_parts(confu_status(host.0), status::LEN) };
    u16::from_le_bytes([s[2], s[3]])
}

fn pick(host: &Host, mode: u32) {
    // SAFETY: a live engine.
    unsafe { confu_mode(host.0, mode) };
}

#[test]
#[cfg_attr(miri, ignore = "plays ten seconds")]
fn an_overloaded_engine_fades_stops_and_goes_on_when_the_player_picks() {
    let host = playing();
    run(&host, 0.7, 10.0);
    assert_eq!(flags(&host), status::PLAYING | status::EASED);
    // Down to the block the break starts at.
    let mut blocks = 0;
    while flags(&host) & status::RESTING == 0 {
        host.block();
        // SAFETY: a live engine.
        unsafe { confu_timed(host.0, 1.6 * PERIOD) };
        blocks += 1;
        assert!(blocks as f32 * PERIOD < 5.0, "it should rest by now");
    }
    assert!(host.transport().0, "it fades before it stops");
    run(&host, 0.1, 0.06);
    let (playing, ticks) = host.transport();
    assert!(!playing && ticks > 0.0);
    for _ in 0..200 {
        assert_eq!(host.block(), 0.0, "silent while it rests");
    }
    // Light, from the same place.
    pick(&host, 2);
    assert_eq!(flags(&host) & status::RESTING, 0);
    assert_ne!(flags(&host) & status::EASED, 0);
    host.play();
    let loudest = (0..400).fold(0.0_f32, |peak, _| peak.max(host.block()));
    assert!(loudest > 0.05, "{loudest}");
    let (playing, on) = host.transport();
    assert!(playing && on > ticks);
}

/// An engine in a break, stopped.
fn resting() -> Host {
    let host = playing();
    run(&host, 0.1, 0.5);
    for _ in 0..3 {
        // SAFETY: a live engine.
        unsafe { confu_underrun(host.0, 0) };
    }
    run(&host, 0.1, 0.1);
    assert_ne!(flags(&host) & status::RESTING, 0);
    host
}

#[test]
#[cfg_attr(miri, ignore = "plays into a break")]
fn a_play_that_comes_before_the_pick_still_plays() {
    let host = resting();
    host.play();
    assert_eq!(run(&host, 0.1, 0.02), 0.0, "silent until the pick");
    pick(&host, 2);
    run(&host, 0.1, 0.1);
    assert!(host.transport().0);
}

#[test]
#[cfg_attr(miri, ignore = "plays into a break")]
fn the_first_note_after_a_break_starts_at_its_full_level() {
    let peak = |host: &Host| (0..4).fold(0.0_f32, |peak, _| peak.max(host.block()));
    let host = resting();
    pick(&host, 1);
    host.seek(0.0);
    host.play();
    let fresh = Host::new();
    assert_eq!(fresh.load(BEAT), 0);
    fresh.stage();
    fresh.play();
    let (after, first) = (peak(&host), peak(&fresh));
    assert!((after / first - 1.0).abs() < 0.05, "{after} for {first}");
}

#[test]
#[cfg_attr(miri, ignore = "plays half a second, twice")]
fn the_fade_to_a_break_has_no_step() {
    let [host, plain] = [playing(), playing()];
    for h in [&host, &plain] {
        run(h, 0.1, 0.5);
    }
    for _ in 0..3 {
        // SAFETY: a live engine.
        unsafe { confu_underrun(host.0, 0) };
    }
    // Each block is quieter than the same block played on, and more so.
    let mut kept = 1.0;
    for _ in 0..(0.05 / PERIOD) as usize {
        let (faded, full) = (host.block(), plain.block());
        if full > 1e-3 {
            assert!(faded / full <= kept + 0.06, "{faded} of {full}");
            kept = faded / full;
        }
    }
    assert!(kept < 0.12, "{kept}");
}

#[test]
#[cfg_attr(miri, ignore = "plays into a break")]
fn a_stumble_right_after_the_pick_stops_nothing() {
    let host = resting();
    pick(&host, 2);
    host.play();
    run(&host, 0.1, 0.5);
    for _ in 0..40 {
        // SAFETY: a live engine.
        unsafe { confu_underrun(host.0, 0) };
    }
    run(&host, 0.1, 0.1);
    assert_eq!(flags(&host) & status::RESTING, 0);
    assert!(host.transport().0, "it plays on");
}

#[test]
fn dropouts_while_stopped_never_call_for_a_break() {
    let host = Host::new();
    assert_eq!(host.load(BEAT), 0);
    host.stage();
    for _ in 0..8 {
        host.block();
        // SAFETY: a live engine.
        unsafe { confu_underrun(host.0, 0) };
    }
    assert_eq!(flags(&host), 0);
}

#[test]
fn a_mode_picked_while_stopped_holds_with_no_song() {
    let host = Host::new();
    for (mode, eased) in [(2, status::EASED), (1, 0)] {
        pick(&host, mode);
        host.block();
        assert_eq!(flags(&host) & status::EASED, eased);
    }
}
