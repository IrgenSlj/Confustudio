use super::*;
use confu_sdk::EventQueue;

#[test]
fn telemetry_reports_the_step_and_lap_under_the_playhead() {
    // 187.5 BPM: one 1/16 step is 3840 frames. A 5-step track.
    let mut seq = Seq::new();
    let mut p: Vec<f32> = PARAMS.iter().map(|p| p.default).collect();
    p[LENGTH] = 5.0;
    let mut q = EventQueue::new();
    let mut out = [0.0; 4];
    assert_eq!(seq.telemetry(&mut out), 0, "nothing while stopped");
    let mut frame = 0;
    // Run to the middle of global step 12: lap 2, step 2.
    while frame < 12 * 3_840 + 1_000 {
        let transport = Transport {
            playing: true,
            tempo: 187.5,
            sample_rate: 48_000.0,
            frame,
            restarted: frame == 0,
            ..Transport::default()
        };
        seq.process(&mut ProcessContext {
            connected_inputs: 0,
            frames: 128,
            params: &p,
            events: &[],
            events_out: &mut q,
            transport: &transport,
            inputs: &[],
            outputs: &mut [],
        });
        q.clear();
        frame += 128;
    }
    assert_eq!(seq.telemetry(&mut out), TELEMETRY);
    assert_eq!(&out[..3], &[0.0, 2.0, 2.0]);
}
