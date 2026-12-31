//! Tests of broken sound: what the song, the pedal and the keys do once
//! the engine tells that its guard silenced something.

use super::pedals::with_pedal;
use super::returns::press;
use super::*;
use confu_engine::trip::Trip;
use confu_song::{Block, BlockId, Chain};

/// The blocks a chain's key stands for: the bass's instrument and the
/// last pedal on its board.
fn bass(d: &Driver) -> (BlockId, Block) {
    let session = d.app.session();
    let track = session.selection().track().expect("a track in focus");
    let track = (session.project().tracks().iter()).find(|t| t.seq == track);
    let topology = session.project().topology();
    let voice = topology.voice(track.expect("in the song").target);
    let voice = voice.expect("a voice");
    let board = topology.chain(Chain::Voice(voice.instrument.id));
    let pedal = board.and_then(<[Block]>::last).expect("a pedal");
    (voice.instrument.id, *pedal)
}

/// The params `block` plays, in its module's order, with `param` at `to`.
fn clean(d: &Driver, block: BlockId, (param, to): (&str, f32)) -> Vec<f32> {
    let project = d.app.session().project();
    let module = project.block_descriptor(block).expect("registered");
    let value = |p: &confu_sdk::ParamDescriptor| {
        let set = project.param(block, p.id);
        set.unwrap_or_else(|| project.parameter_default(block, p)) as f32
    };
    let mut params: Vec<f32> = module.params.iter().map(value).collect();
    params[module.param_index(param).expect("its setting")] = to;
    params
}

/// The engine tells trip `number` of `block`.
fn trip(d: &mut Driver, number: u16, block: BlockId, clean: &[f32]) {
    let slot = confu_song::slot_of(d.app.session().project(), block).expect("a slot");
    let status = Status {
        trip: Trip::new(number, slot as u16, clean),
        ..Status::default()
    };
    d.app.status(status, d.time * 1000.0);
    d.frame(Vec::new());
}

/// Whether the control called `name` says that it made broken sound.
fn told(d: &Driver, name: &str) -> bool {
    d.node(name).description() == Some(Text::BrokenSound.name())
}

/// B1: a pedal that made broken sound is off in the song and its light
/// flashes red; with the board closed the rack's key and the track's wear
/// the light. Switched on it has the settings that last played clean, in
/// one undo step, and blinks green three times.
#[test]
fn safety_fault_light_closed_board() {
    let mut d = with_pedal("Bass", "BadDog");
    // The rack has faded in.
    d.idle(500.0);
    let (_, pedal) = bass(&d);
    let foot = Text::OnSaid.with("BadDog");
    let tokens = d.app.tokens().colours.clone();
    let [red, green] = [tokens.led_red, tokens.green_led].map(confu_widgets::style::colour);
    // Its light stands left of its footswitch.
    let switch = d.node(&foot).bounds().expect("bounds");
    let u = (switch.x1 - switch.x0) / 60.0;
    let led = pos2(
        (switch.x0 - 84.75 * u) as f32,
        (switch.y0 + 21.25 * u) as f32,
    );
    let shows = |d: &Driver, ink: Color32| {
        // A small disc is a picture of one, in its colour.
        let near = |p: &egui::ClippedPrimitive| match &p.primitive {
            egui::epaint::Primitive::Mesh(mesh) => (mesh.vertices.iter())
                .any(|v| v.color == ink && v.pos.distance(led) < 20.0 * u as f32),
            _ => false,
        };
        d.painted().iter().any(near)
    };
    let to = clean(&d, pedal.id, ("drive", 0.125));
    trip(&mut d, 1, pedal.id, &to);
    assert!(bass(&d).1.bypass, "off in the song");
    assert!(shows(&d, red) && told(&d, &foot));
    assert!(!told(&d, "Bass"), "its own light is in view");
    d.idle(170.0);
    assert!(!shows(&d, red), "between two flashes");
    d.idle(140.0);
    assert!(shows(&d, red), "again");
    d.idle(1000.0);
    assert!(!shows(&d, red) && told(&d, &foot), "it waits, dimly");

    // The same trip, told again and again, is one.
    d.key("KeyZ", Modifiers::COMMAND);
    assert!(!bass(&d).1.bypass, "undone");
    trip(&mut d, 1, pedal.id, &to);
    assert!(!bass(&d).1.bypass && !told(&d, &foot));
    trip(&mut d, 2, pedal.id, &to);
    assert!(bass(&d).1.bypass);

    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(told(&d, Text::Fx.name()) && told(&d, "Bass"), "closed");
    assert!(!told(&d, "Kick") && !told(&d, Text::MasterKey.name()));
    d.focus_track("Kick");
    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(told(&d, "Bass"), "another's board is open");
    assert!(!told(&d, Text::Fx.name()));

    d.focus_track("Bass");
    d.idle(500.0);
    press(&mut d, &foot);
    let drive = |d: &Driver| d.app.session().project().param(pedal.id, "drive");
    assert_eq!((bass(&d).1.bypass, drive(&d)), (false, Some(0.125)));
    assert!(!told(&d, &foot) && !told(&d, "Bass"));
    assert!(shows(&d, green), "it blinks green");
    d.idle(1200.0);
    assert!(!shows(&d, green), "and is as before");
    assert!(!shows(&d, red), "its light is the track's");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!((bass(&d).1.bypass, drive(&d)), (true, None), "one undo");
    assert!(!told(&d, &foot), "its fault is over");
}

/// B1: what is not a pedal plays on from its clean settings, which the
/// song takes over in one step, and its key flashes.
#[test]
fn an_instrument_that_made_broken_sound_goes_back_to_its_clean_settings() {
    let mut d = with_pedal("Bass", "BadDog");
    let (synth, _) = bass(&d);
    let module = d.app.session().project().block_descriptor(synth);
    let param = module.expect("registered").params[0];
    let to = (param.min + param.max) / 2.0;
    let before = d.app.session().project().clone();
    let params = clean(&d, synth, (param.id, to));
    // A count of params that is not its own: the slots have moved.
    trip(&mut d, 1, synth, &params[1..]);
    assert_eq!(*d.app.session().project(), before);
    assert!(!told(&d, "Bass"));
    trip(&mut d, 2, synth, &params);
    let project = d.app.session().project();
    assert_eq!(project.param(synth, param.id), Some(f64::from(to)));
    assert!(told(&d, "Bass"));
    d.idle(1000.0);
    assert!(!told(&d, "Bass"), "its light is out");
    d.key("KeyZ", Modifiers::COMMAND);
    assert_eq!(*d.app.session().project(), before, "one undo");
}
