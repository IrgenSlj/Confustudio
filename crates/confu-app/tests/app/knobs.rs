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
        own: 0,
        fresh: false,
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
    (d.painted().iter())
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

/// The foot of the sheet asks for the file of a cap of one's own; it goes on
/// at once where the sheet has its caps, and stands after ours. Only such a
/// cap can be shared or deleted, and deleting it asks first and takes it off
/// every knob that wears it.
#[test]
fn settings_knob_caps_of_your_own_come_in_go_out_and_are_forgotten() {
    let mut d = Driver::new();
    open(&mut d);
    d.app.asks();
    d.app.cap(cap("sweet", "Sweet", true));
    d.frame(Vec::new());
    press(&mut d, Text::CapSwing.name());
    assert_eq!(d.app.asks(), None, "they are here already");
    press(&mut d, "Sweet");
    for text in [Text::ShareCap, Text::DeleteCap] {
        assert!(!d.shows(text.name()), "ours stay");
    }
    press(&mut d, Text::ImportCap.name());
    assert_eq!(d.app.asks(), Some(Ask::ImportCap));
    let mine = Drawn {
        own: 7,
        fresh: true,
        ..cap("own-7", "Acorn", true)
    };
    d.app.cap(mine.clone());
    d.frame(Vec::new());
    d.frame(Vec::new());
    let kept = |d: &Driver| d.kept.last().expect("kept").clone();
    assert!(kept(&d).contains(r#""caps":{"swing":"own-7"}"#));
    assert!(d.centre("Sweet").x < d.centre("Acorn").x, "after ours");
    press(&mut d, Text::ShareCap.name());
    assert_eq!(d.app.asks(), Some(Ask::ShareCap(7)));

    // Come again from the store, it goes nowhere by itself.
    let swing = d.node(Text::CapSwing.name()).bounds().expect("shown");
    let beside = |b: &egui::accesskit::Rect| (b.x0 - swing.x0).hypot(b.y0 - swing.y0);
    // A tab has the same name: the key is the one near its neighbours.
    let key = (d.nodes.iter())
        .filter(|(_, n)| d.name(n).as_deref() == Some(Text::CapMixer.name()))
        .filter_map(|(_, n)| n.bounds())
        .min_by(|a, b| beside(a).total_cmp(&beside(b)))
        .expect("shown");
    let at = pos2((key.x0 + key.x1) as f32, (key.y0 + key.y1) as f32) / 2.0;
    d.tap_at(at * d.scale());
    d.frame(Vec::new());
    d.app.cap(Drawn {
        fresh: false,
        ..mine
    });
    d.frame(Vec::new());
    assert!(!kept(&d).contains("mixer"));
    press(&mut d, "Acorn");
    assert!(kept(&d).contains(r#""mixer":"own-7""#));

    press(&mut d, Text::DeleteCap.name());
    press(&mut d, Text::Cancel.name());
    assert!(d.shows("Acorn") && d.app.asks().is_none());
    press(&mut d, Text::DeleteCap.name());
    press(&mut d, "Confirm delete: Acorn");
    assert_eq!(d.app.asks(), Some(Ask::DeleteCap(7)));
    d.frame(Vec::new());
    assert!(!d.shows("Acorn") && !d.shows(Text::DeleteCap.name()));
    assert!(!kept(&d).contains("caps"), "off both");
}
