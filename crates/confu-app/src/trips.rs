//! Broken sound, told by lights: the engine's guard silences whatever makes
//! it (`confu_engine::guard`), and this brings the song and the lights
//! after it.
//!
//! A pedal is off in the song from then on, so that a reload never brings
//! the fault back. Its light flashes red three times and stays dim; the
//! footswitch gives it the settings that last played clean, turns it on in
//! the same undo step, and the light blinks green three times. Anything
//! else plays on from its clean settings, which the song takes over, and
//! its key flashes. Where the pedal is out of sight, its key and the
//! rack's wear the light. No words: on a phone they would cover it.

use confu_engine::trip::Trip;
use confu_song::{Block, BlockId, Chain, Command, Project, TopologyEdit, descriptor, slot_of};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::{Color32, Painter, Pos2, Stroke};

/// How long a flash is lit, and the dark after it.
const FLASH_MS: f64 = 150.0;
/// Three flashes, and the one steady light in their place while the device
/// holds still.
const FLASHES_MS: f64 = FLASH_MS * 6.0;
const STILL_MS: f64 = 1000.0;
/// How strong the light of a pedal that waits is.
const DIM: f32 = 0.65;
/// The little light on a key: its radius and its socket's rim.
const LIGHT: f32 = 3.5;
const RIM: f32 = 1.5;

/// What a light shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lamp {
    /// Between two flashes.
    Dark,
    /// Broken sound, now.
    Red,
    /// A pedal that switched itself off and waits.
    Dim,
    /// It is back.
    Green,
}

impl Lamp {
    /// Its colour.
    pub fn ink(self, tokens: &Tokens) -> Color32 {
        let c = &tokens.colours;
        let socket = colour(c.led_socket);
        match self {
            Self::Dark => socket,
            Self::Red => colour(c.led_red),
            Self::Dim => socket.lerp_to_gamma(colour(c.led_red), DIM),
            Self::Green => colour(c.green_led),
        }
    }

    /// Paints it as the little light on a key, in a socket of its own so
    /// that it reads on every colour.
    pub fn paint(self, painter: &Painter, at: Pos2, tokens: &Tokens) {
        let rim = Stroke::new(RIM, colour(tokens.colours.chip_dark));
        painter.circle(at, LIGHT + RIM / 2.0, self.ink(tokens), rim);
    }
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    /// The pedal is off until it is switched on; its clean params.
    Off(Vec<f32>),
    /// The pedal is on again.
    Back,
    /// Not a pedal: it plays on.
    Mended,
}

#[derive(Clone, Debug, PartialEq)]
struct Fault {
    block: BlockId,
    what: What,
    /// When its light began.
    at: f64,
}

/// What made broken sound of late, and what its lights show.
#[derive(Debug, Default)]
pub struct Trips {
    /// The number of the last trip told.
    seen: u16,
    faults: Vec<Fault>,
    now: f64,
    still: bool,
}

impl Trips {
    /// The engine tells `trip`, at `now_ms`: the edit that brings the song
    /// after it, if it needs one.
    pub fn heard(&mut self, project: &Project, trip: &Trip, now_ms: f64) -> Option<Command> {
        if core::mem::replace(&mut self.seen, trip.number) == trip.number || trip.number == 0 {
            return None;
        }
        let topology = project.topology();
        let slot = Some(u32::from(trip.slot));
        let block = topology.blocks().find(|b| slot_of(project, b.id) == slot)?;
        // The slots may have moved while the word was on its way.
        let params = descriptor(block.module)?.params.len();
        if !trip.clean().is_empty() && trip.clean().len() != params {
            return None;
        }
        let (what, edits) = if pedal(project, block.id).is_some() {
            let off = Command::Topology(TopologyEdit::SetBypass {
                block: block.id,
                bypass: true,
            });
            let edits = if block.bypass { Vec::new() } else { vec![off] };
            (What::Off(trip.clean().to_vec()), edits)
        } else {
            (What::Mended, clean(project, block.id, trip.clean()))
        };
        self.light(block.id, what, now_ms);
        (!edits.is_empty()).then_some(Command::Batch(edits))
    }

    /// `command` as it is to be carried out: one that switches on a pedal
    /// that switched itself off brings back its clean settings too.
    pub fn mend(&mut self, project: &Project, command: Command, now_ms: f64) -> Command {
        let Command::Topology(TopologyEdit::SetBypass {
            block,
            bypass: false,
        }) = command
        else {
            return command;
        };
        let fault = self.faults.iter().find(|f| f.block == block);
        let Some(What::Off(params)) = fault.map(|f| &f.what) else {
            return command;
        };
        let mut edits = clean(project, block, params);
        edits.push(command);
        self.light(block, What::Back, now_ms);
        Command::Batch(edits)
    }

    /// Lights `block` for `what`, in place of what it showed.
    fn light(&mut self, block: BlockId, what: What, at: f64) {
        self.faults.retain(|f| f.block != block);
        self.faults.push(Fault { block, what, at });
    }

    /// Brings the lights to `now_ms`, `still` while nothing may flash:
    /// forgets those that are done, and the pedals that are gone or were
    /// switched on some other way, as by an undo.
    pub fn follow(&mut self, project: &Project, now_ms: f64, still: bool) {
        (self.now, self.still) = (now_ms, still);
        let lasts = self.lasts();
        self.faults.retain(|f| match f.what {
            What::Off(_) => pedal(project, f.block).is_some_and(|p| p.bypass),
            What::Back | What::Mended => now_ms - f.at < lasts,
        });
    }

    fn lasts(&self) -> f64 {
        if self.still { STILL_MS } else { FLASHES_MS }
    }

    /// How long until a light changes, in milliseconds.
    pub fn wake(&self) -> Option<f64> {
        let edge = |f: &Fault| {
            let gone = self.now - f.at;
            let every = if self.still { STILL_MS } else { FLASH_MS };
            (gone < self.lasts()).then(|| every - gone.rem_euclid(every))
        };
        self.faults.iter().filter_map(edge).min_by(f64::total_cmp)
    }

    fn lamp(&self, fault: &Fault) -> Lamp {
        let gone = self.now - fault.at;
        let lit = self.still || ((gone / FLASH_MS) as u32).is_multiple_of(2);
        match fault.what {
            What::Off(_) if gone >= self.lasts() => Lamp::Dim,
            _ if !lit => Lamp::Dark,
            What::Back => Lamp::Green,
            What::Off(_) | What::Mended => Lamp::Red,
        }
    }

    /// What the light of `block` shows in place of its own.
    pub fn of(&self, block: BlockId) -> Option<Lamp> {
        let fault = self.faults.iter().find(|f| f.block == block);
        fault.map(|f| self.lamp(f))
    }

    /// The chains whose keys wear a light, but for the pedals of the one in
    /// `view`, which wear their own.
    pub fn chains(&self, project: &Project, view: Option<Chain>) -> Vec<(Chain, Lamp)> {
        let lit = |f: &Fault| {
            let chain = project.topology().chain_of(f.block)?;
            let hidden = match f.what {
                What::Off(_) => view != Some(chain),
                What::Back => false,
                What::Mended => true,
            };
            hidden.then(|| (chain, self.lamp(f)))
        };
        self.faults.iter().filter_map(lit).collect()
    }

    /// What the rack's key wears while the rack is shut.
    pub fn rack(&self) -> Option<Lamp> {
        let off = |f: &&Fault| matches!(f.what, What::Off(_));
        self.faults.iter().rfind(off).map(|f| self.lamp(f))
    }
}

/// What a control that wears `lamp` says of it.
pub fn said(lamp: Option<Lamp>) -> Option<&'static str> {
    lamp.map(|_| Text::BrokenSound.name())
}

/// The pedal `id`, unless it is something else or gone.
fn pedal(project: &Project, id: BlockId) -> Option<&Block> {
    let topology = project.topology();
    let pedals = topology.chain(topology.chain_of(id)?)?;
    pedals.iter().find(|p| p.id == id)
}

/// The edits that give `block` the params `clean`, in its module's order.
fn clean(project: &Project, block: BlockId, clean: &[f32]) -> Vec<Command> {
    let Some(module) = project.block_descriptor(block) else {
        return Vec::new();
    };
    // The module's own defaults, after a second fault: the song's, which
    // on a return are others.
    let fresh = module
        .params
        .iter()
        .map(|p| p.default)
        .eq(clean.iter().copied());
    let edit = |(param, &value): (&confu_sdk::ParamDescriptor, &f32)| {
        let set = project.param(block, param.id);
        let usual = project.parameter_default(block, param);
        let value = (!fresh && value != usual as f32).then(|| f64::from(value));
        let same = match (set, value) {
            (Some(set), Some(value)) => set as f32 == value as f32,
            (set, value) => set.unwrap_or(usual) == value.unwrap_or(usual),
        };
        (!same).then(|| Command::SetParam {
            block,
            id: param.id.to_owned(),
            value,
        })
    };
    module.params.iter().zip(clean).filter_map(edit).collect()
}
