//! `pattern.F4` for the screens: what drawing four decks' waves costs a
//! frame, a zoomed and an overview strip each, full width at two pixels a
//! point. Timed in a release build.

use std::time::Instant;

use confu_media::wave::{Analyser, Wave};
use confu_widgets::wave::{Look, Strip};
use egui::{Color32, Context, RawInput, Rect, pos2, vec2};

/// How much slower the floor device runs the interface than this test
/// runs natively. Provisional, as in the app's budget tests; the screen
/// spike measures it.
const FLOOR_SLOWER: f64 = 8.0;

/// A 60 Hz frame, in milliseconds.
const FRAME_MS: f64 = 1000.0 / 60.0;

const LOOK: Look = Look::Bands([
    Color32::from_rgba_premultiplied(0, 40, 120, 200),
    Color32::from_rgba_premultiplied(120, 80, 0, 160),
    Color32::from_rgb(240, 240, 240),
]);

/// Ten seconds of a beat with a bright hat, 48 kHz mono.
fn track() -> Wave {
    let rate = 48_000;
    let samples: Vec<f32> = (0..rate * 10)
        .map(|i| {
            let beat = (i % (rate / 2)) as f32 / rate as f32;
            let kick = (beat * 60.0 * std::f32::consts::TAU).sin() * (1.0 - beat * 8.0).max(0.0);
            let hat = if i % 3 == 0 { 0.2 } else { -0.1 } * (i % (rate / 4) < 800) as u8 as f32;
            kick + hat
        })
        .collect();
    let mut a = Analyser::new(rate as u32, 1);
    a.push(&samples);
    a.finish()
}

#[test]
fn wave_strips_for_four_decks_fit_the_floor_frame() {
    let wave = track();
    let ctx = Context::default();
    ctx.set_pixels_per_point(2.0);
    let mut strips: Vec<Strip> = (0..8).map(|_| Strip::new(LOOK)).collect();
    let input = || RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(924.0, 381.0))),
        ..Default::default()
    };
    // The median of 31 frames, each strip shown where `from` says.
    let mut times = |from: &dyn Fn(usize) -> (f64, f64)| {
        let mut ms: Vec<f64> = (0..31)
            .map(|i| {
                let took = Instant::now();
                let mut out = ctx.run_ui(input(), |ui| {
                    for (n, strip) in strips.iter_mut().enumerate() {
                        let rect =
                            Rect::from_min_size(pos2(0.0, n as f32 * 40.0), vec2(924.0, 40.0));
                        let (at, seconds) = from(i + n);
                        strip.show(ui.painter(), rect, &wave, at, seconds);
                    }
                });
                out.textures_delta.clear();
                took.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        ms.sort_by(f64::total_cmp);
        ms[ms.len() / 2]
    };
    // Every frame a new zoom, so every strip paints its whole view.
    let opening = times(&|i| (1.0, if i % 2 == 0 { 4.0 } else { 8.0 }));
    // One deck's zoom steps while the others play.
    let zooming = times(&|i| match i % 8 {
        0 => (1.0, if i % 16 == 0 { 4.0 } else { 8.0 }),
        _ => (1.0 + i as f64 / 60.0, 4.0),
    });
    // Playing: each strip moves a 60 Hz frame on.
    let playing = times(&|i| (1.0 + i as f64 / 60.0, 4.0));
    println!("wave strips: opening {opening:.3}, zooming {zooming:.3}, playing {playing:.3} ms");
    // Opening may drop a frame; a zoom step or playing may not.
    assert!(opening * FLOOR_SLOWER < FRAME_MS, "opening {opening:.3} ms");
    assert!(
        zooming * FLOOR_SLOWER < FRAME_MS / 4.0,
        "zooming {zooming:.3} ms"
    );
    assert!(
        playing * FLOOR_SLOWER < FRAME_MS / 8.0,
        "playing {playing:.3} ms"
    );
}
