use std::sync::Arc;

use confu_assets::Sample;
use confu_sdk::Module;

pub fn bind_test_sample(module: &mut dyn Module) {
    if module.descriptor().id != "confu.sampler" {
        return;
    }
    const FRAMES: u32 = 4096;
    let mut asset = b"CFP1".to_vec();
    for word in [44_100, 2, FRAMES] {
        asset.extend(word.to_le_bytes());
    }
    for cycles in [12.0, 20.0] {
        for frame in 0..FRAMES {
            let time = frame as f32 / (FRAMES - 1) as f32;
            let x = if frame + 1 == FRAMES {
                0.0
            } else {
                0.3 * (time * cycles * std::f32::consts::TAU).sin()
            };
            asset.extend(x.to_le_bytes());
        }
    }
    let sample = Sample::from_canonical(&asset).unwrap();
    module.bind_sample(Arc::new(sample));
}
