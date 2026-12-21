//! The two synth faces expose their sections and edit the selected instrument.

use super::*;

#[test]
fn instruments_synth_sections_and_bend() {
    let mono = [
        ("Controllers", "Glide"),
        ("Oscillators", "Osc 2 Tune"),
        ("Mixer", "Loop"),
        ("Filter", "Emphasis"),
        ("Loudness", "Amp Decay"),
        ("Output", "Level"),
        ("Strip", "Bend"),
    ];
    let poly = [
        ("LFO", "LFO Rate"),
        ("Oscillator", "Sub"),
        ("High-pass", "High-pass"),
        ("Filter", "Cutoff"),
        ("Amp", "Amp Level"),
        ("Envelope", "Release"),
        ("Voice", "Detune"),
        ("Arpeggio", "Arpeggio"),
        ("Chorus", "Chorus"),
        ("Bender", "Bend"),
        ("Output", "Level"),
    ];
    for (instrument, sections) in [("MonoCeros", &mono[..]), ("PolyPragmon", &poly[..])] {
        let mut d = Driver::sized(vec2(1180.0, 820.0));
        d.app.coarse_pointer(true);
        d.key("Insert", Modifiers::NONE);
        d.frame(Vec::new());
        d.tap(instrument);
        d.frame(Vec::new());
        for &(name, control) in sections {
            let ready = |d: &Driver| {
                let face = d.node(instrument);
                let child = |parent: &Node, role, name| {
                    d.nodes.iter().find_map(|(id, n)| {
                        (parent.children().contains(id)
                            && n.role() == role
                            && d.name(n).as_deref() == Some(name))
                        .then_some((*id, n))
                    })
                };
                let (section, region) = child(face, Role::Region, name)?;
                let (control, slider) = child(region, Role::Slider, control)?;
                let b = slider.bounds()?;
                let scale = f64::from(d.scale());
                (b.y0 * scale >= 210.0 && b.y1 * scale <= 820.0).then_some((section, control))
            };
            for _ in 0..24 {
                if ready(&d).is_some() {
                    break;
                }
                d.wheel(pos2(331.0, 730.0), vec2(0.0, -120.0));
                d.frame(Vec::new());
            }
            let (section_id, control_id) = ready(&d)
                .unwrap_or_else(|| panic!("{instrument}: {name} holds a visible {control}"));
            if name == "Chorus" {
                let label = "Chorus delay preview";
                let section = d.nodes.iter().find(|(id, _)| *id == section_id).unwrap();
                assert!(d.nodes.iter().any(|(id, node)| {
                    section.1.children().contains(id)
                        && node.role() == Role::Figure
                        && node.label() == Some(label)
                }));
                let (sweep, ink) = d.ink(label);
                let colours = &d.app.tokens().colours;
                for trace in [colours.led, colours.milk_100] {
                    assert!(
                        ink.contains(&confu_widgets::style::colour(trace)),
                        "missing delay trace"
                    );
                }
                d.frame(vec![Event::AccessKitActionRequest(ActionRequest {
                    action: Action::SetValue,
                    target_tree: TreeId::ROOT,
                    target_node: control_id,
                    data: Some(ActionData::NumericValue(0.0)),
                })]);
                d.frame(Vec::new());
                let (off, _) = d.ink(label);
                assert!(sweep.height() > 25.0 && off.height() < 3.0);
            }
            if control == "Bend" {
                let before = d.node("Bend").numeric_value();
                let max = d.node("Bend").max_numeric_value();
                assert_ne!(before, max);
                d.assist("Bend", Action::Focus, None);
                d.key("End", Modifiers::NONE);
                d.frame(Vec::new());
                assert_eq!(d.node("Bend").numeric_value(), max, "{instrument}");
                let project = d.app.session().project();
                let block = &project.topology().voices.last().unwrap().instrument;
                assert_eq!(project.param(block.id, "bend"), max);
                d.key("KeyZ", Modifiers::COMMAND);
                d.frame(Vec::new());
                assert_eq!(d.node("Bend").numeric_value(), before, "{instrument} undo");
            }
        }
    }
}
