use super::*;
use confu_song::Project;
use confu_widgets::tokens::STUDIO;

fn session() -> Session {
    Session::new(Project::legacy_factory())
}

#[test]
fn a_track_lights_in_its_colour_or_by_what_it_plays() {
    let tokens = Tokens::built_in(STUDIO).expect("tokens");
    let c = &tokens.colours;
    let mut track = session().project().tracks()[0].clone();
    let kick = track.clone();
    track.colour = Some("marine".into());
    assert_eq!(light(&track, &tokens), [c.marine, c.marine_led]);
    track.colour = Some("#102030".into());
    assert_eq!(light(&track, &tokens), [Rgba::hex(0x10_20_30_ff); 2]);
    track.colour = Some("#10203".into());
    track.kind = TrackKind::Drum { note: 0 };
    assert_eq!(
        light(&track, &tokens),
        light(&kick, &tokens),
        "a bad colour"
    );
    track.colour = None;
    let melodic = |root| TrackKind::Melodic {
        root,
        rows: Vec::new(),
        gate: 1.0,
    };
    track.kind = melodic(-2.0);
    assert_eq!(light(&track, &tokens), [c.track_bass, c.track_bass_led]);
    track.kind = melodic(0.0);
    assert_eq!(light(&track, &tokens), [c.track_lead, c.track_lead_led]);
}

/// Every drum has its own green, the kick's the darkest, until the player
/// picks one colour for all drums in Settings.
#[test]
fn each_drum_lights_in_its_own_colour() {
    let mut tokens = Tokens::built_in(STUDIO).expect("tokens");
    let c = tokens.colours.clone();
    let mut track = session().project().tracks()[0].clone();
    let caps = |track: &mut Track, tokens: &Tokens| {
        [0, 1, 2, 3, 4].map(|note| {
            track.kind = TrackKind::Drum { note };
            light(track, tokens)[0]
        })
    };
    let own = caps(&mut track, &tokens);
    for (i, cap) in own.iter().enumerate() {
        assert!(!own[..i].contains(cap), "drum {i} looks like another");
    }
    track.kind = TrackKind::Kit;
    assert_eq!(light(&track, &tokens), [c.track_drums, c.track_drums_led]);
    let pads = [0, 1, 2, 3, 4].map(|note| pad_light(&track, note, &tokens)[0]);
    assert_eq!(pads, own, "a kit's pads as the drums' own tracks");
    tokens.colours.track_drums = c.marine;
    assert_eq!(
        caps(&mut track, &tokens),
        [c.marine; 5],
        "the player's pick"
    );
    track.colour = Some("#002818".into());
    let [cap, led] = light(&track, &tokens);
    assert_eq!(cap, Rgba::hex(0x00_28_18_ff));
    assert!(led.contrast(c.screen) > 3.5, "a dark colour's light reads");
}

#[test]
fn a_kick_is_heard_when_its_count_moves_on_but_not_when_rebuilt() {
    let project = Project::legacy_factory();
    let slot_of_track = |note| {
        let track = (project.tracks().iter())
            .find(|t| t.kind == TrackKind::Drum { note })
            .expect("the track");
        u16::try_from(slot_of(&project, track.seq).expect("a slot")).expect("small")
    };
    let [kick, snare] = [0, 1].map(slot_of_track);
    let status = |kicks: u16, snares: u16| {
        let mut status = Status::default();
        for (slot, hits) in [(kick, kicks), (snare, snares)] {
            let head = status::Playhead {
                slot,
                hits,
                ..Default::default()
            };
            assert!(status.playheads.push(head));
        }
        status
    };
    let mut kicks = Kicks::default();
    let mut hear = |k, s| kicks.heard(&project, &status(k, s));
    assert!(!hear(5, 0), "the first report only starts the count");
    assert!(!hear(5, 3), "a snare");
    assert!(hear(6, 3));
    assert!(hear(9, 3), "several in one report ring once");
    assert!(!hear(9, 3));
    assert!(!hear(0, 3), "a sequencer built anew");
    assert!(!hear(u16::MAX, 3), "a jump back");
    assert!(hear(1, 3), "the count wraps");
    assert!(!kicks.heard(&project, &Status::default()), "no playheads");
    assert!(
        !kicks.heard(&project, &status(2, 3)),
        "forgotten while gone"
    );
}

/// D4: what the pads ask comes back as actions. Two fingers' slides
/// are one stroke, ended once both lift; a batch's steps build on each
/// other; a drag is its own stroke, and calling it off cancels it.
#[test]
fn the_pads_return_strokes_one_per_slide_set_and_one_per_drag() {
    let session = session();
    let focus = Focus::of(&session).expect("a focused track");
    let dark: Vec<usize> = (0..PAGE).filter(|&n| focus.step(n).is_none()).collect();
    let lit = (0..PAGE).find(|&n| focus.step(n).is_some()).expect("lit");
    let paint = |hold, step| Ask::Paint {
        hold,
        step,
        erase: false,
        velocity: 0.9,
    };
    let (mut seq, modes) = (State::default(), Modes::default());
    let mut ask = |asks: Vec<Ask>| {
        let mut out = Vec::new();
        seq.ask(&session, &modes, asks, &mut out);
        out
    };
    let strokes = ask(vec![paint(1, dark[0]), paint(1, dark[1])]);
    let [
        Action::Stroke { key, .. },
        Action::Stroke { key: same, command },
    ] = &strokes[..]
    else {
        panic!("{strokes:?}");
    };
    assert_eq!(key, same, "one stroke");
    let Command::SetSteps { steps, .. } = command else {
        panic!("{command:?}");
    };
    assert!(steps[dark[0]].is_some() && steps[dark[1]].is_some());
    let joined = ask(vec![paint(2, dark[2])]);
    assert!(matches!(&joined[..], [Action::Stroke { key: k, .. }] if k == key));
    assert!(ask(vec![Ask::Done(1)]).is_empty(), "another still paints");
    assert_eq!(ask(vec![Ask::Done(2)]), [Action::StrokeEnd(*key)]);

    let drag = |by| Ask::Drag {
        hold: 3,
        step: lit,
        axis: Axis::Up,
        by,
    };
    let dragged = ask(vec![drag(40.0)]);
    let [Action::Say(_), Action::Stroke { key: dragging, .. }] = &dragged[..] else {
        panic!("{dragged:?}");
    };
    assert_ne!(dragging, key);
    assert!(ask(vec![drag(40.0)]).is_empty(), "the same lock again");
    assert_eq!(ask(vec![Ask::Undone(3)]), [Action::StrokeCancel(*dragging)]);
}

#[test]
fn the_pads_switch_reset_and_paint_the_focused_steps() {
    let session = session();
    let focus = Focus::of(&session).expect("a focused track");
    let lit = (0..PAGE)
        .find(|&n| focus.step(n).is_some())
        .expect("a lit step");
    let dark = (0..PAGE)
        .find(|&n| focus.step(n).is_none())
        .expect("a dark step");
    let value = |command| match command {
        Command::SetStep { value, .. } => value,
        other => panic!("{other:?}"),
    };
    let modes = Modes::default();
    assert_eq!(value(focus.toggle(lit, &modes)), None);
    assert_eq!(
        value(focus.toggle(dark, &modes)),
        Some(focus.track.default_step())
    );
    assert!(matches!(
        focus.reset(lit, &modes),
        Command::EditStep {
            edit: StepEdit::Reset,
            ..
        }
    ));
    let Command::SetSteps { steps, .. } = focus.paint(&mut focus.steps(), dark, false, 0.9, &modes)
    else {
        panic!("a whole sequence");
    };
    assert_eq!(steps[dark].as_ref().map(|s| s.velocity), Some(0.9));
    assert_eq!(
        steps[lit],
        *focus.step(lit).map(|_| &steps[lit]).expect("kept")
    );
    let Command::SetSteps { steps, .. } = focus.paint(&mut focus.steps(), lit, true, 0.9, &modes)
    else {
        panic!("a whole sequence");
    };
    assert!(steps[lit].is_none(), "erased");
}

#[test]
fn colours_mix_and_grey_as_the_sheets_do() {
    let (black, white) = (Rgba::hex(0x00_00_00_ff), Rgba::hex(0xff_ff_ff_00));
    assert_eq!(mix(black, white, 0.0), black);
    assert_eq!(mix(black, white, 1.0), white);
    assert_eq!(mix(black, white, 0.5), Rgba::hex(0x80_80_80_80));
    let g = grey(Rgba::hex(0x00_ff_00_40));
    assert_eq!((g.r, g.g, g.b, g.a), (182, 182, 182, 0x40));
}

#[test]
fn a_glow_is_hot_where_its_form_is_and_wears_the_track_at_its_rim() {
    let size = vec2(180.0, 117.0);
    let track = Rgba::hex(0x40_c0_40_ff);
    let hot = mix(track, Rgba::hex(0xff_ff_ff_ff), light::HOT);
    let at = |image: &egui::ColorImage, x: usize, y: usize| image.pixels()[y * 90 + x];
    for form in FORMS {
        let image = light::glow_image(size, track, form);
        assert_eq!(image.resolution(), [90, 59], "a texel each two points");
        assert!(image.pixels().iter().all(|p| p.a() == 255), "opaque");
        let (corner, edge) = (at(&image, 8, 8), at(&image, 0, 29));
        assert!(corner.g() < edge.g() && edge.g() < track.g, "{form:?}");
    }
    let dot = light::glow_image(size, track, Form::Dot);
    assert!(at(&dot, 45, 29).g().abs_diff(hot.g) <= 4);
}

const FORMS: [Form; 4] = [Form::Dot, Form::Cross, Form::Square, Form::Circle];

/// Two pads of one velocity look equally bright whatever their form, and
/// each form stands in the middle, at every size of a pad.
#[test]
fn every_form_gives_the_same_light_from_the_middle_of_the_pad() {
    for size in [vec2(180.0, 117.25), vec2(180.0, 240.0), vec2(62.0, 41.0)] {
        let [w, h] = [size.x, size.y].map(|side| (side / 2.0).ceil() as usize);
        let sum = |form| light::light(size, form).iter().sum::<f32>();
        let dot = sum(Form::Dot);
        for form in FORMS {
            assert!((sum(form) / dot - 1.0).abs() < 0.001, "{form:?} at {size}");
            let f = light::light(size, form);
            for (i, v) in f.iter().enumerate() {
                let turned = f[w * h - 1 - i];
                assert!((v - turned).abs() < 1e-3, "{form:?} leans at {size}");
            }
        }
        // The circle is dark inside, the square is not.
        let middle = h / 2 * w + w / 2;
        assert!(
            light::light(size, Form::Circle)[middle]
                < 0.8 * light::light(size, Form::Square)[middle]
        );
    }
}

#[test]
fn the_sheen_fades_to_nothing() {
    let image = light::sheen_image(vec2(80.0, 60.0), Rgba::hex(0xff_ff_ff_60));
    let alpha = |x: usize, y: usize| image.pixels()[y * image.resolution()[0] + x].a();
    let centre = (
        (light::SHEEN_AT[0] * 40.0) as usize,
        (light::SHEEN_AT[1] * 30.0) as usize,
    );
    assert!(alpha(centre.0, centre.1) > 0x50);
    assert_eq!(alpha(39, 29), 0, "the far corner");
}
