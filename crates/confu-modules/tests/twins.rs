//! A pedal behind a mono sound works out one side for both. The sides must
//! come apart as if each had always been worked out alone.

use confu_modules::{
    distortion::Distortion, eq::Eq, fuzz::Fuzz, overdrive::Overdrive, saturator::Saturator,
};
use confu_sdk::{EventQueue, Module, PrepareContext, ProcessContext, Transport};

const BLOCK: usize = 128;

/// Both sides of `module` over `left` and `right`, as bits.
fn sides(module: &mut dyn Module, params: &[f32], left: &[f32], right: &[f32]) -> [Vec<u32>; 2] {
    module.prepare(&PrepareContext {
        sample_rate: 48_000.0,
        max_block: BLOCK,
    });
    module.reset(params);
    let mut out = [Vec::new(), Vec::new()];
    let mut events = EventQueue::new();
    let mut transport = Transport::default();
    for (l, r) in left.chunks(BLOCK).zip(right.chunks(BLOCK)) {
        let (mut a, mut b) = ([0.0; BLOCK], [0.0; BLOCK]);
        module.process(&mut ProcessContext {
            frames: l.len(),
            params,
            events: &[],
            events_out: &mut events,
            transport: &transport,
            connected_inputs: 0b11,
            inputs: &[l, r],
            outputs: &mut [&mut a[..l.len()], &mut b[..l.len()]],
        });
        transport.frame += l.len() as u64;
        out[0].extend(a[..l.len()].iter().map(|x| x.to_bits()));
        out[1].extend(b[..l.len()].iter().map(|x| x.to_bits()));
    }
    out
}

#[test]
fn sides_that_come_apart_sound_as_if_they_had_never_been_one() {
    let sound: Vec<f32> = (0..9_600).map(|i| 0.4 * (i as f32 * 0.05).sin()).collect();
    // The right side goes its own way halfway through a block.
    let mut late = sound.clone();
    for x in &mut late[5_000..] {
        *x *= -0.5;
    }
    let other: Vec<f32> = sound.iter().map(|x| x * 0.7).collect();
    let check = |name: &str, new: &dyn Fn() -> Box<dyn Module>, params: &[f32]| {
        let [left, right] = sides(&mut *new(), params, &sound, &late);
        // Beside another sound, neither side is ever a copy.
        let [_, alone] = sides(&mut *new(), params, &other, &late);
        assert!(right == alone, "{name}: the right side");
        let [_, alone] = sides(&mut *new(), params, &other, &sound);
        assert!(left == alone, "{name}: the left side");
        assert!(left[5_100..] != right[5_100..], "{name}: they come apart");
    };
    for mode in 0..3u8 {
        let params = [f32::from(mode), 0.4, 0.3, 0.7, 0.0];
        check("saturator", &|| Box::new(Saturator::new()), &params);
    }
    check(
        "distortion",
        &|| Box::new(Distortion::new()),
        &[0.5, 0.6, -6.0],
    );
    check(
        "overdrive",
        &|| Box::new(Overdrive::new()),
        &[0.5, 0.6, -6.0],
    );
    let params = [0.6, 0.5, 0.5, 0.4, 0.8, -6.0];
    check("fuzz", &|| Box::new(Fuzz::new()), &params);
    // Every band on, the cuts steep. Not Dyn, which hears both sides as one.
    let params = Eq::new().descriptor().params.iter().map(|p| {
        if p.id.ends_with("_on") || p.id.ends_with("_slope") {
            p.max
        } else if p.id.ends_with("_gain") {
            5.0
        } else {
            p.default
        }
    });
    check("eq", &|| Box::new(Eq::new()), &params.collect::<Vec<_>>());
}
