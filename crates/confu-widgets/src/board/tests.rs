use super::read::{ramp, unturned};
use super::*;

#[test]
fn stops_left_out_share_the_room_and_places_keep_their_order() {
    let stops = confu_json::parse(
        r##"[{"color":"#000","pos":[]},{"color":"#fff","pos":[]},{"color":"#f00","pos":["40%"]},{"color":"#0f0","pos":["20%"]}]"##,
    )
    .unwrap();
    let ramp = ramp(stops.as_array().unwrap(), 1.0, false).unwrap();
    let at: Vec<f32> = ramp.stops.iter().map(|s| s.0).collect();
    assert_eq!(at, [0.0, 0.2, 0.4, 0.4]);
}

#[test]
fn a_turned_box_comes_back_from_its_bounds() {
    let r = unturned(
        Rect::from_min_size(Pos2::ZERO, vec2(22.0, 45.0)),
        -90f32.to_radians(),
    );
    assert!(
        (r.width() - 45.0).abs() < 1e-3 && (r.height() - 22.0).abs() < 1e-3,
        "{r:?}"
    );
}
