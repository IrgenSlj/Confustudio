//! The engine link (C12): keeps a running engine in step with the song.
//!
//! Once a frame, after the frame's commands, the app compiles the song if
//! it changed and hands the patch to [`Link::sync`], which sends only what
//! differs: values as protocol records, a drawn curve by itself, and a
//! changed graph as a live patch
//! whose carried modules are bare entries, so they keep their state and the
//! transport keeps playing. Undo, redo, scenes and song switches are edits
//! like any other and take the same path.
//!
//! The player's mutes ride beside the song: the engine holds them, the song
//! never does. A change goes out on its own, at the bar it is due, and
//! every load carries them, so a module built afresh starts as the player
//! left it. The transport rides the same way: a resync restates the one
//! the link last told the engine, so a press the engine never got still
//! lands. The selected track, which MIDI on a channel no track claims
//! plays (B6), and the metronome's click are told on change, and again to
//! each new engine and after each resync. What the performance strip holds
//! is told on change too, over the song's own values, which come back when
//! it lets go; a resync lets go of it.

use std::collections::BTreeSet;

use confu_engine::metronome::Click;
use confu_engine::protocol::{Encoder, MAX_WRITE_VALUES};
use confu_engine::status::Show;
use confu_sdk::Expr;
use confu_session::Effect;
use confu_song::blend::Slots;
use confu_song::{
    BlockId, EngineOp, Patch, carried_changes, changes, descriptor, module_descriptor, redrawn,
};

use crate::midi::Inputs;
use crate::perform::Performance;
use crate::play::{Live, Shape};

/// One message to the engine.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// Patch JSON. A fresh one stops the transport at its start; a live
    /// one names `carry` and keeps it running, as does one of curves alone
    /// (`confu_engine::Redraw`).
    Load(String),
    /// Protocol records, in order.
    Records(Vec<u8>),
}

/// The messages a frame sends, in order: a load is in place before the
/// records that address its new modules.
#[derive(Debug, Default)]
pub struct Outbox(Vec<Message>);

impl Outbox {
    /// Takes the messages, oldest first.
    pub fn take(&mut self) -> Vec<Message> {
        core::mem::take(&mut self.0)
    }

    /// Whether nothing waits to be sent.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn load(&mut self, text: String) {
        self.0.push(Message::Load(text));
    }

    /// Appends records to the last message when it holds records.
    fn records(&mut self, write: impl FnOnce(&mut Encoder)) {
        let mut encoder = Encoder::default();
        if let Some(Message::Records(bytes)) = self.0.last_mut() {
            encoder.bytes = core::mem::take(bytes);
        }
        write(&mut encoder);
        match self.0.last_mut() {
            Some(Message::Records(bytes)) => *bytes = encoder.bytes,
            _ if encoder.bytes.is_empty() => {}
            _ => self.0.push(Message::Records(encoder.bytes)),
        }
    }

    /// Sends notes the player plays.
    pub fn notes(&mut self, notes: &[Live]) {
        self.records(|e| {
            for n in notes {
                e.note(n.slot, n.on, n.pitch, n.velocity);
            }
        });
    }

    /// Sends how held notes sound now.
    pub fn shapes(&mut self, shapes: &[Shape]) {
        self.records(|e| {
            for s in shapes {
                e.note_expr(s.slot, s.pitch, Expr::Pitch, s.bend);
                e.note_expr(s.slot, s.pitch, Expr::Gain, s.gain);
            }
        });
    }

    /// Sends song changes.
    pub fn ops(&mut self, ops: &[EngineOp]) {
        self.records(|e| {
            for op in ops {
                match op {
                    EngineOp::Tempo(bpm) => {
                        e.tempo(*bpm);
                    }
                    EngineOp::Meter(meter) => {
                        e.meter(meter);
                    }
                    EngineOp::Param { slot, index, value } => {
                        e.set_param(wire(*slot), wire(*index), *value as f32);
                    }
                    EngineOp::Bypass { slot, mode } => {
                        e.bypass(wire(*slot), *mode);
                    }
                    EngineOp::Fine { slot, cents } => {
                        e.fine(wire(*slot), *cents as f32);
                    }
                    EngineOp::Data {
                        slot,
                        offset,
                        values,
                    } => {
                        let values: Vec<f32> = values.iter().map(|&v| v as f32).collect();
                        let mut at = *offset;
                        for chunk in values.chunks(MAX_WRITE_VALUES) {
                            e.write_data(wire(*slot), at, chunk);
                            at += chunk.len() as u32;
                        }
                    }
                }
            }
        });
    }
}

/// What a module is given to start from: words, each run at its offset.
pub type Data = Vec<(u32, Vec<f64>)>;

/// The engine addresses slots and params in 16 bits; no patch has more.
fn wire(n: u32) -> u16 {
    u16::try_from(n).expect("a slot or param index beyond 16 bits")
}

/// The sequencer's param that silences its trigs, which the song never
/// sets.
const MUTE: &str = "mute";

/// The transport the link last told the engine, which a resync restates.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Told {
    /// Stopped, at this tick when known: where Stop was pressed, or the
    /// start.
    Stopped(Option<f64>),
    /// Playing, from wherever the engine is.
    Playing,
    /// Counting this many beats in.
    CountingIn(u16),
}

/// What the engine holds, as far as the link has told it.
#[derive(Debug)]
pub struct Link {
    held: Option<Patch>,
    /// The set's mixer and deck in it; none for the song alone.
    set: Option<Slots>,
    /// The sequencers the engine holds silent, by block.
    silent: BTreeSet<BlockId>,
    told: Told,
    /// The selected track the engine was told; `None` when it was not.
    selected: Option<Option<BlockId>>,
    /// Whether the engine was told to click; `None` when it was not.
    clicking: Option<(bool, Click)>,
    /// Whether the plain tone was told to sound; `None` when it was not told.
    toning: Option<bool>,
    /// Whether it was told to meter before the faders; `None` when it was not.
    prefader: Option<bool>,
    /// What each MIDI input does.
    inputs: Inputs,
    /// Which MIDI outputs hear the clock; `None` when it was not told.
    clocks: Option<u16>,
    /// The MIDI input whose clock it follows; `None` when it was not told.
    follows: Option<Option<u8>>,
    /// The slot it was told to watch; `None` when it was not told.
    watching: Option<Option<u16>>,
    /// The slot the engine looks at for the screen and what it makes of
    /// it, `None` until it was told.
    looking: Option<Option<(u16, Show)>>,
    /// The loudness has been on show, and the engine was told so.
    loudness: bool,
    measuring: bool,
    /// What the strip holds, as last told, and whether a load may have
    /// dropped it since.
    live: Performance,
    renew: bool,
}

impl Default for Link {
    /// A fresh load stops the transport at its start.
    fn default() -> Self {
        Self {
            held: None,
            set: None,
            silent: BTreeSet::new(),
            told: Told::Stopped(Some(0.0)),
            selected: None,
            clicking: None,
            toning: None,
            prefader: None,
            inputs: Inputs::default(),
            clocks: None,
            follows: None,
            watching: None,
            looking: None,
            loudness: false,
            measuring: false,
            live: Performance::default(),
            renew: false,
        }
    }
}

impl Link {
    /// Brings the engine in step with `next`: the first patch loads fresh;
    /// after it, a value change sends records, and a graph change a live
    /// patch and then the records that move the carried modules' values.
    pub fn sync(&mut self, next: Patch, out: &mut Outbox) {
        self.sync_set(next, None, out);
    }

    /// The same for the song in a set, whose own modules are at `set`.
    pub(crate) fn sync_set(&mut self, next: Patch, set: Option<Slots>, out: &mut Outbox) {
        // A sequencer the song lost has no mute to keep.
        self.silent.retain(|seq| next.slots.contains_key(seq));
        // A load may move the module it watches.
        if !(self.held.as_ref()).is_some_and(|held| held.same_wiring(&next)) {
            self.watching = None;
            self.looking = None;
            self.renew = true;
        }
        match self.held.take() {
            None => out.load(self.performed(&next).to_json()),
            Some(held) if held.same_graph(&next) => out.ops(&changes(&held, &next)),
            Some(held) if let Some(curves) = redrawn(&held, &next) => {
                out.load(curves);
                out.ops(&changes(&held, &next));
            }
            Some(held) => {
                let mut carry = held.carry(&next);
                if let (Some(old), Some(new)) = (self.set, set) {
                    old.carry(&held, new, &next, &mut carry);
                }
                out.load(self.performed(&next).to_live_value(&carry).to_string());
                out.ops(&carried_changes(&held, &next, &carry));
            }
        }
        self.held = Some(next);
        self.set = set;
    }

    pub(crate) fn set(&self) -> Option<Slots> {
        self.set
    }

    pub(crate) fn live_param(&mut self, slot: u32, id: &str, value: f64, out: &mut Outbox) {
        let Some(patch) = &mut self.held else {
            return;
        };
        let module = &mut patch.modules[slot as usize];
        if module.params.get(id) != Some(&value) {
            let index = module_descriptor(module)
                .param_index(id)
                .expect("a blend control missing from its module");
            module.params.insert(id.to_owned(), value);
            out.ops(&[EngineOp::Param {
                slot,
                index: index as u32,
                value,
            }]);
        }
    }

    /// Hands the deck what its keys ask, in order.
    pub(crate) fn work_deck(&self, id: u8, presses: &[(usize, Vec<f32>)], out: &mut Outbox) {
        if let Some(slot) = self.set.and_then(|set| set.deck(id)) {
            out.records(|encoder| {
                for (offset, data) in presses {
                    encoder.write_data(wire(slot), *offset as u32, data);
                }
            });
        }
    }

    /// Sends what the transport decided, with the engine's playhead at the
    /// press when known: where a pause meant to stop.
    pub fn effects(&mut self, effects: &[Effect], playhead: Option<f64>, out: &mut Outbox) {
        out.records(|e| {
            for effect in effects {
                match effect {
                    Effect::Play => {
                        e.play();
                        self.told = Told::Playing;
                    }
                    &Effect::CountIn { bars } => {
                        let from = match self.told {
                            Told::Stopped(at) => at.unwrap_or(0.0),
                            _ => 0.0,
                        };
                        let meter = self.held.as_ref().map(|patch| patch.meter);
                        let bar = meter.unwrap_or_default().bar_at(from);
                        let beats = bars * u16::from(bar.signature.beats());
                        e.count_in(beats);
                        self.told = Told::CountingIn(beats);
                    }
                    Effect::Stop => {
                        e.stop();
                        self.told = Told::Stopped(playhead);
                    }
                    Effect::Rewind => {
                        e.seek(0.0);
                        if let Told::Stopped(at) = &mut self.told {
                            *at = Some(0.0);
                        }
                    }
                    Effect::Silence => {
                        e.silence();
                    }
                    // The tape plays through [`Self::perform`].
                    Effect::TapeStop { .. } | Effect::TapeRelease { .. } => {}
                }
            }
        });
    }

    /// Moves the playhead to `tick`: it plays on from there, or starts there.
    pub fn locate(&mut self, tick: f64, out: &mut Outbox) {
        out.records(|e| {
            e.seek(tick);
        });
        if let Told::Stopped(at) = &mut self.told {
            *at = Some(tick);
        }
    }

    /// Sends the whole song again after the engine dropped edits: every
    /// module afresh in a live load, so no value a dropped edit left
    /// behind survives, then the transport the link last told it, which a
    /// dropped press may never have reached. A playing engine plays on
    /// where it is.
    pub fn resync(&mut self, out: &mut Outbox) {
        self.forget();
        let Some(held) = &self.held else { return };
        out.load(self.performed(held).to_live_value(&[]).to_string());
        out.records(|e| match self.told {
            Told::Stopped(at) => {
                e.stop();
                if let Some(tick) = at {
                    e.seek(tick);
                }
            }
            Told::Playing => {
                e.play();
            }
            Told::CountingIn(beats) => {
                e.count_in(beats);
            }
        });
    }

    /// Silences exactly the sequencers in `seqs`: from the transport's
    /// `tick` when given, else at once. Sends only what changes.
    pub fn silence(&mut self, seqs: &BTreeSet<BlockId>, tick: Option<f64>, out: &mut Outbox) {
        let index = (descriptor("confu.seq").and_then(|d| d.param_index(MUTE)))
            .expect("the sequencer has a mute");
        let slots = self.held.as_ref().map(|patch| &patch.slots);
        out.records(|e| {
            for &seq in self.silent.symmetric_difference(seqs) {
                let Some(&slot) = slots.and_then(|s| s.get(&seq)) else {
                    continue;
                };
                let value = if seqs.contains(&seq) { 1.0 } else { 0.0 };
                let (slot, index) = (wire(slot), wire(index as u32));
                match tick {
                    Some(tick) => e.set_param_at(slot, index, value, tick),
                    None => e.set_param(slot, index, value),
                };
            }
        });
        self.silent.clone_from(seqs);
    }

    /// Brings the engine to what the performance strip holds: its params over
    /// the song's values, step locks and lanes, which come back as it lets
    /// go, its pushes on top of them, the lanes that wait, and its repeat.
    /// Sends only what changes, and all of it again after a load.
    pub fn perform(&mut self, next: Performance, out: &mut Outbox) {
        let Some(patch) = &self.held else {
            // The first load brings it.
            self.live = next;
            return;
        };
        let was = core::mem::replace(&mut self.live, next);
        let next = &self.live;
        let slot = |block| patch.slots.get(&block).copied();
        // Where a param is.
        let param = |(block, id): (BlockId, &str)| {
            let module = (patch.modules.iter()).find(|m| Some(m.slot) == slot(block))?;
            let index = module_descriptor(module).param_index(id)?;
            Some((wire(module.slot), wire(index as u32)))
        };
        out.records(|e| {
            for &key in was.params.keys() {
                if !next.params.contains_key(&key)
                    && let Some((slot, index)) = param(key)
                {
                    e.hold(slot, index, None);
                }
            }
            for key in was.pushes.keys() {
                if !next.pushes.contains_key(key)
                    && let Some((slot, index)) = param(*key)
                {
                    e.push(slot, index, 0.0);
                }
            }
            for (&key, &by) in &next.pushes {
                if (self.renew || was.pushes.get(&key) != Some(&by))
                    && let Some((slot, index)) = param(key)
                {
                    e.push(slot, index, by);
                }
            }
            for &key in &was.hands {
                if !next.hands.contains(&key)
                    && let Some((slot, index)) = param(key)
                {
                    e.hand(slot, index, false);
                }
            }
            for &key in &next.hands {
                if (self.renew || !was.hands.contains(&key))
                    && let Some((slot, index)) = param(key)
                {
                    e.hand(slot, index, true);
                }
            }
            for (&key, &value) in &next.params {
                if (self.renew || was.params.get(&key) != Some(&value))
                    && let Some((slot, index)) = param(key)
                {
                    e.hold(slot, index, Some(value));
                }
            }
            let block = next.repeat.map(|r| r.block);
            if let Some(old) = was.repeat.filter(|r| Some(r.block) != block)
                && let Some(slot) = slot(old.block)
            {
                e.repeat(wire(slot), 0.0, 0);
            }
            if let Some(now) = next.repeat
                && (self.renew || was.repeat != next.repeat)
                && let Some(slot) = slot(now.block)
            {
                e.repeat(wire(slot), now.ticks, now.pattern);
            }
        });
        self.renew = false;
    }

    /// Tells the engine the selected track; sends only a change.
    pub fn select(&mut self, track: Option<BlockId>, out: &mut Outbox) {
        if self.selected != Some(track) {
            out.records(|e| {
                e.select(track);
            });
            self.selected = Some(track);
        }
    }

    /// Tells the engine whether to click, and how; sends only a change.
    pub fn click(&mut self, on: bool, click: Click, out: &mut Outbox) {
        if self.clicking != Some((on, click)) {
            out.records(|e| {
                e.click_as(click).click(on);
            });
            self.clicking = Some((on, click));
        }
    }

    /// Tells the engine whether the plain tone to tune by sounds; sends only
    /// a change.
    pub fn tone(&mut self, on: bool, out: &mut Outbox) {
        if self.toning != Some(on) {
            out.records(|e| {
                e.tone(on);
            });
            self.toning = Some(on);
        }
    }

    /// Tells the engine where the channels' levels are measured; sends only
    /// a change.
    pub fn prefader(&mut self, on: bool, out: &mut Outbox) {
        if self.prefader != Some(on) {
            out.records(|e| {
                e.prefader(on);
            });
            self.prefader = Some(on);
        }
    }

    /// Tells the engine what each MIDI input does; sends only a change. A
    /// port the engine was told nothing of first lets go of its notes, as
    /// the page has it do when the device leaves.
    pub fn inputs(&mut self, next: Inputs, out: &mut Outbox) {
        for (port, (was, next)) in self.inputs.iter_mut().zip(next).enumerate() {
            if let Some((notes, auto, bend)) = next.filter(|_| next != *was) {
                let port = port as u8;
                out.records(|e| {
                    if was.is_none() {
                        e.midi_input(port, false, None);
                    }
                    e.midi_bending(port, notes, auto, bend);
                });
            }
            *was = next;
        }
    }

    /// Tells the engine which MIDI outputs hear the clock, by their bits;
    /// sends only a change.
    pub fn clocks(&mut self, next: u16, out: &mut Outbox) {
        let changed = self.clocks.map_or(u16::MAX, |was| was ^ next);
        for port in (0..16_u8).filter(|port| changed >> port & 1 == 1) {
            out.records(|e| {
                e.midi_clock(port, next >> port & 1 == 1);
            });
        }
        self.clocks = Some(next);
    }

    /// Tells the engine which MIDI input's clock to follow; sends only a
    /// change.
    pub fn follow(&mut self, port: Option<u8>, out: &mut Outbox) {
        if self.follows != Some(port) {
            out.records(|e| {
                e.midi_follow(port);
            });
            self.follows = Some(port);
        }
    }

    /// Tells the engine whose spectrum shows; sends only a change.
    pub fn watch(&mut self, block: Option<BlockId>, out: &mut Outbox) {
        let slots = self.held.as_ref().map(|patch| &patch.slots);
        let slot = block.and_then(|block| slots?.get(&block).copied());
        let slot = slot.map(wire);
        if self.watching != Some(slot) {
            out.records(|e| {
                e.watch(slot);
            });
            self.watching = Some(slot);
        }
    }

    /// Has the engine hear the instrument and the sequencer of a track, or
    /// end that. Returns whether it holds them.
    pub fn hear(&self, track: Option<[BlockId; 2]>, out: &mut Outbox) -> bool {
        let slot = |id: BlockId| Some(wire(*self.held.as_ref()?.slots.get(&id)?));
        let slots = track.and_then(|[instrument, seq]| slot(instrument).zip(slot(seq)));
        if track.is_some() && slots.is_none() {
            return false;
        }
        out.records(|e| {
            e.hear(slots);
        });
        true
    }

    /// Tells the engine what the screen's picture is of and what it shows;
    /// sends only a change.
    pub fn look(&mut self, at: Option<(BlockId, Show)>, out: &mut Outbox) {
        let slots = self.held.as_ref().map(|patch| &patch.slots);
        let slot = at.and_then(|(block, show)| Some((wire(slots?.get(&block).copied()?), show)));
        if self.looking != Some(slot) {
            out.records(|e| {
                e.look(
                    slot.map(|(slot, _)| slot),
                    slot.map_or(Show::Wave, |(_, show)| show),
                );
            });
            self.looking = Some(slot);
        }
    }

    /// Tells the engine to measure the program's loudness once it `shows`.
    /// It goes on from there: the integrated reading is of the whole take,
    /// looked at or not.
    pub fn measure(&mut self, shows: bool, out: &mut Outbox) {
        self.loudness |= shows;
        if self.loudness && !self.measuring {
            out.records(|e| {
                e.measure(true);
            });
            self.measuring = true;
        }
    }

    /// Forgets what the engine was told beside the song, so the next
    /// frame tells it again.
    fn forget(&mut self) {
        self.selected = None;
        self.clicking = None;
        self.toning = None;
        self.prefader = None;
        self.inputs = Inputs::default();
        self.clocks = None;
        self.follows = None;
        self.watching = None;
        self.looking = None;
        self.measuring = false;
        self.renew = true;
    }

    /// The song as a new engine starts from it, as patch JSON: as last
    /// sent, the mutes with it, and `data` for the modules in these slots.
    /// The selection, the click and the metering
    /// follow in the next records.
    pub fn fresh(&mut self, data: Vec<(u32, Data)>) -> Option<String> {
        self.forget();
        let held = self.held.as_ref()?;
        let mut patch = self.performed(held);
        for (slot, words) in data {
            patch.modules[slot as usize].data.extend(words);
        }
        Some(patch.to_json())
    }

    /// Forgets the engine: the next [`sync`](Self::sync) loads fresh, as
    /// for a new engine or a song opened.
    pub fn reset(&mut self) {
        self.held = None;
        self.set = None;
        self.forget();
    }

    /// The patch the engine holds, if it holds one.
    pub fn patch(&self) -> Option<&Patch> {
        self.held.as_ref()
    }

    /// `patch` with the silent sequencers muted.
    pub(crate) fn performed(&self, patch: &Patch) -> Patch {
        let mut patch = patch.clone();
        for seq in &self.silent {
            let slot = patch.slots.get(seq).copied();
            if let Some(m) = patch.modules.iter_mut().find(|m| Some(m.slot) == slot) {
                m.params.insert(MUTE.to_owned(), 1.0);
            }
        }
        patch
    }
}

#[cfg(test)]
mod tests;
