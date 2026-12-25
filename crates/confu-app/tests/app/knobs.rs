//! Swap knobs: the caps the page hands over, put on and taken off.

use super::*;
use confu_app::Ask;
use confu_app::caps::Drawn;
use egui::ColorImage;

/// A cap of four frames, two to a row, or one that turns.
fn cap(id: &str, name: &str, turns: bool) -> Drawn {
    let (cols, frames) = if turns { (1, 1) } else { (2, 4) };
    let side = 8 * cols as usize;
    Drawn {
        id: id.to_owned(),
        name: name.to_owned(),
        cols,
        frames,
        turns,
        radius: 0.25,
        centre: [0.5, 0.5],
        image: ColorImage::filled([side, side], Color32::RED),
    }
}

/// The pictures painted over the control named `label`, as the corners'
/// places and where each is in its picture.
fn pictures(d: &Driver, label: &str) -> Vec<[(Pos2, Pos2); 4]> {
    // Painted in points, not in the page's pixels.
    let at = d.centre(label) / d.scale();
    (d.painted.iter())
        .filter_map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(m) if m.texture_id != egui::TextureId::default() => {
                Some(m)
            }
            _ => None,
        })
        .flat_map(|m| m.vertices.chunks_exact(4))
        .filter(|v| v.iter().all(|v| v.color == Color32::WHITE))
        .map(|v| [0, 1, 2, 3].map(|i| (v[i].pos, v[i].uv)))
        .filter(|v| (v[0].0 + (v[2].0 - v[0].0) / 2.0).distance(at) < 1.0)
        .collect()
}

/// Taps the control named `text` and draws what came of it.
fn press(d: &mut Driver, text: &str) {
    d.tap(text);
    d.frame(Vec::new());
}

fn open(d: &mut Driver) {
    d.key("KeyU", Modifiers::NONE);
    d.frame(Vec::new());
    press(d, Text::SwapKnobs.name());
}

/// The sheet asks the page for the caps, puts one on the place in hand and
/// keeps it; the knob then shows it, turned by its value, and turns as it
/// did. Factory takes it off again.
#[test]
fn settings_knob_caps_go_on_and_come_off() {
    let mut d = Driver::new();
    let own = pictures(&d, Text::TrackSwing.name()).len();
    open(&mut d);
    assert_eq!(d.app.asks(), Some(Ask::Caps));
    d.app.cap(cap("sweet", "Sweet", true));
    d.app.cap(cap("die", "Die", false));
    d.frame(Vec::new());
    press(&mut d, Text::CapSwing.name());
    press(&mut d, "Sweet");
    let kept = d.kept.last().expect("kept").clone();
    assert!(kept.contains(r#""caps":{"swing":"sweet"}"#), "{kept}");

    // Closing it goes back to the settings, and from there to the device.
    press(&mut d, Text::Close.name());
    assert!(d.shows(Text::General.name()));
    press(&mut d, Text::Close.name());
    d.idle(500.0);
    let worn = |d: &Driver| {
        pictures(d, Text::TrackSwing.name())
            .last()
            .copied()
            .expect("a cap")
    };
    assert_eq!(pictures(&d, Text::TrackSwing.name()).len(), own + 1);
    let before = worn(&d);
    d.drag_by(Text::TrackSwing.name(), vec2(0.0, -40.0));
    d.frame(Vec::new());
    let after = worn(&d);
    let angle = |v: [(Pos2, Pos2); 4]| (v[1].0 - v[0].0).angle();
    assert!(
        angle(after) > angle(before) + 0.1,
        "it turns with the value"
    );
    assert_eq!(after.map(|v| v.1), before.map(|v| v.1), "one picture");

    // The die stands still and shows another face.
    open(&mut d);
    press(&mut d, Text::CapSwing.name());
    press(&mut d, "Die");
    press(&mut d, Text::OwnCap.name());
    assert!(!d.kept.last().expect("kept").contains("caps"));
    press(&mut d, "Die");
    press(&mut d, Text::Close.name());
    press(&mut d, Text::Close.name());
    d.idle(500.0);
    let before = worn(&d);
    d.drag_by(Text::TrackSwing.name(), vec2(0.0, 400.0));
    d.frame(Vec::new());
    let first = worn(&d);
    assert!(angle(first).abs() < 1e-3 && angle(before).abs() < 1e-3);
    assert_eq!(first[0].1, Pos2::ZERO, "the least value's face");
    assert_eq!(first[2].1, pos2(0.5, 0.5));
    d.drag_by(Text::TrackSwing.name(), vec2(0.0, -2000.0));
    d.frame(Vec::new());
    assert_eq!(worn(&d)[2].1, pos2(1.0, 1.0), "the most's");
}

/// Kept caps come back with the settings; until the page has handed one
/// over, or when it has none of that name, the knob shows its own.
#[test]
fn settings_knob_caps_wait_for_their_picture() {
    let mut d = Driver::new();
    let own = pictures(&d, Text::TrackSwing.name()).len();
    d.app
        .settings(r#"{"version":2,"caps":{"swing":"sweet","bpm":7,"moon":"x"}}"#);
    d.frame(Vec::new());
    assert_eq!(pictures(&d, Text::TrackSwing.name()).len(), own);
    d.app.cap(cap("sweet", "Sweet", true));
    d.frame(Vec::new());
    d.frame(Vec::new());
    assert_eq!(pictures(&d, Text::TrackSwing.name()).len(), own + 1);
}
