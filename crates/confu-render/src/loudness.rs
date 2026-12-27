//! Loudness of a finished render, by the live meter ([`Meter`]).

pub use confu_dsp::loudness::{Meter, Reading};

/// Measures equally long channels: two sides, or one alone.
///
/// # Panics
/// If there are no channels or more than two, or their lengths differ.
pub fn measure(channels: &[&[f32]], sample_rate: f64) -> Box<Meter> {
    let mut meter = Box::new(Meter::new(sample_rate));
    match channels {
        [left, right] => {
            assert_eq!(left.len(), right.len(), "equal lengths");
            meter.process(left, right);
        }
        [one] => meter.process(one, &vec![0.0; one.len()]),
        _ => panic!("one or two channels"),
    }
    meter
}
