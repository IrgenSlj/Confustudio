//! `confu.clubstrip`: the head of one of MX-1's channels, from its source to
//! where its pedals go: trim, isolator, and the filter or the sound colour
//! effect on its knob. The mixer has the cue, the fader and what follows.

use confu_dsp::{math, smooth::LinearRamp};
use confu_sdk::{
    Block, EventQueue, Family, Module, ModuleDescriptor, ModuleKind, Notch, Page, PrepareContext,
    ProcessContext, Quality,
};

use super::{
    FADE_MS, back,
    descriptor::{choice, db, filter_control, port, position, tempo},
    eq::{ChannelEq, Colour, set},
    pedal::{Clock, Pedal, at},
};

/// Its settings: the trim, those of the equalizer, and the colour's.
const TRIM: usize = 0;
const EQ: usize = 1;
const EFFECT: usize = 5;
const AMOUNT: usize = 6;
const SEND: usize = 7;

/// How many of them each channel has for itself; the rest are the console's.
pub(super) const OWN: usize = EFFECT;

/// The time between repeats of a dub echo: 3/4 of a beat, the classic one.
const DUB_BEATS: f32 = 2.0;

/// The tempo of the source.
const TEMPO: usize = 2;

/// Descriptor for `confu.clubstrip`.
pub static DESCRIPTOR: ModuleDescriptor = ModuleDescriptor {
    id: "confu.clubstrip",
    name: "MX-1 channel",
    version: 2,
    kind: ModuleKind::Mixer,
    params: &[
        db("trim", "Trim", -24.0, 12.0, 0.0),
        db("eq_low", "Low isolator", -27.0, 6.0, 0.0),
        db("eq_mid", "Mid isolator", -27.0, 6.0, 0.0),
        db("eq_hi", "High isolator", -27.0, 6.0, 0.0),
        filter_control("filter", "Filter"),
        choice(
            "scfx_effect",
            "Sound colour",
            &["Off", "Filter", "Sweep", "Noise", "Dub echo"],
            0.0,
        ),
        position("scfx_parameter", "Sound colour parameter", 0.5),
        back::DESCRIPTOR.params[back::ON],
    ],
    inputs: &[
        port("l", "Left"),
        port("r", "Right"),
        tempo("tempo", "Source tempo"),
    ],
    outputs: &[
        port("l", "Left"),
        port("r", "Right"),
        port("send_l", "Send left"),
        port("send_r", "Send right"),
    ],
    block: Block {
        family: Family::Utility,
        input: Some(Notch::Sound),
        output: Some(Notch::Sound),
        controls: &["trim", "eq_low", "eq_mid", "eq_hi", "filter"],
        pages: &[
            Page {
                name: "Channel",
                params: &["trim", "eq_low", "eq_mid", "eq_hi", "filter"],
            },
            Page {
                name: "Sound colour",
                params: &["scfx_effect", "scfx_parameter"],
            },
            Page {
                name: "Send",
                params: &["sr_on"],
            },
        ],
    },
};

/// The echo of DUB ECHO, which rings out when the knob or the key goes back.
struct Dub {
    pedal: Pedal,
    /// What it hears, and its sound.
    buses: [Vec<f32>; 4],
    /// The tempo it goes by, and the one the source last said, for when it
    /// stops.
    now: f64,
    held: [f64; 1],
    /// What a pedal would play on: this one does not.
    events: EventQueue,
}

impl Dub {
    fn new(ctx: &PrepareContext) -> Option<Self> {
        Some(Self {
            pedal: Pedal::new(crate::create("confu.echo")?, ctx),
            buses: core::array::from_fn(|_| vec![0.0; ctx.max_block]),
            now: 120.0,
            held: [120.0],
            events: EventQueue::with_capacity(0),
        })
    }

    /// Adds its sound to the block in `left` and `right`, while it hears
    /// something (`fed`) or rings.
    fn play(
        &mut self,
        clock: &Clock<'_, 1>,
        amount: f32,
        fed: bool,
        [left, right]: [&mut [f32]; 2],
    ) {
        let pedal = &mut self.pedal;
        if let Some(intensity) = pedal.module.descriptor().param_index("intensity") {
            pedal.params[intensity] = amount;
        }
        let tempo = |i| clock.tempo(0, i);
        let mut from = 0;
        while from < clock.frames {
            let to = clock.span(from, &mut self.now, &tempo);
            let [in_l, in_r, out_l, out_r] = self.buses.each_mut().map(|bus| &mut bus[from..to]);
            let transport = at(clock.transport, from, self.now);
            let buses = [in_l, in_r, &mut *out_l, &mut *out_r];
            pedal.play(buses, DUB_BEATS, &transport, &mut self.events);
            for (i, (l, r)) in out_l.iter().zip(out_r).enumerate() {
                left[from + i] += l;
                right[from + i] += *r;
            }
            from = to;
        }
        pedal.awake = fed || pedal.rings();
    }
}

/// The head of a channel. At rest it gives its source back bit for bit.
pub struct ClubStrip {
    trim: LinearRamp,
    send: LinearRamp,
    eq: ChannelEq,
    dub: Option<Dub>,
}

impl Default for ClubStrip {
    fn default() -> Self {
        Self {
            trim: LinearRamp::new(1.0),
            send: LinearRamp::new(0.0),
            eq: ChannelEq::default(),
            dub: None,
        }
    }
}

impl ClubStrip {
    fn set(&mut self, params: &[f32], immediate: bool) {
        let colour = Colour {
            effect: params[EFFECT].round() as u8,
            amount: params[AMOUNT],
        };
        self.eq.set(&params[EQ..EFFECT], colour, immediate);
        set(&mut self.trim, math::db_to_gain(params[TRIM]), immediate);
        set(&mut self.send, params[SEND], immediate);
    }
}

impl Module for ClubStrip {
    fn descriptor(&self) -> &'static ModuleDescriptor {
        &DESCRIPTOR
    }

    fn prepare(&mut self, ctx: &PrepareContext) {
        self.eq.prepare(ctx.sample_rate);
        self.trim.set_time(FADE_MS, ctx.sample_rate);
        self.send.set_time(FADE_MS, ctx.sample_rate);
        self.dub = Dub::new(ctx);
    }

    fn reset(&mut self, params: &[f32]) {
        self.set(params, true);
        if let Some(dub) = &mut self.dub {
            dub.pedal.reset(DUB_BEATS, dub.now);
        }
    }

    fn set_quality(&mut self, quality: Quality) {
        if let Some(dub) = &mut self.dub {
            dub.pedal.module.set_quality(quality);
        }
    }

    fn process(&mut self, ctx: &mut ProcessContext<'_, '_>) {
        self.set(ctx.params, false);
        let frames = ctx.frames;
        let (Some(dub), [left, right, send_l, send_r]) = (&mut self.dub, &mut *ctx.outputs) else {
            return;
        };
        let fed = self.eq.filter.sends();
        dub.pedal.awake |= fed;
        dub.pedal.used |= fed;
        let clock = Clock {
            transport: ctx.transport,
            frames,
            tempos: [(ctx.connected_inputs & (1 << TEMPO) != 0).then(|| ctx.inputs[TEMPO])],
            held: dub.held,
        };
        let (in_l, in_r) = (ctx.inputs[0], ctx.inputs[1]);
        for i in 0..frames {
            let trim = self.trim.tick();
            let [l, r] = self.eq.tick([in_l[i], in_r[i]]);
            (left[i], right[i]) = (l * trim, r * trim);
            if dub.pedal.awake {
                for (bus, x) in dub.buses.iter_mut().zip(self.eq.filter.sent) {
                    bus[i] = x * trim;
                }
            }
        }
        if dub.pedal.awake {
            dub.play(&clock, ctx.params[AMOUNT], fed, [left, right]);
        } else if dub.pedal.used {
            dub.pedal.module.skip(ctx.transport, frames);
        }
        for i in 0..frames {
            let send = self.send.tick();
            (send_l[i], send_r[i]) = (left[i] * send, right[i] * send);
        }
        clock.hold(&mut dub.held);
    }
}
