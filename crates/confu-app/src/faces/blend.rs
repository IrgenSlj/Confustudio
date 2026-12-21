//! The shared finger and accessibility values for the first audible set.

use super::{Act, Console, State};

#[derive(Clone, Default)]
pub(super) struct Bindings {
    pub cue_key: Option<usize>,
    pub channel_cue: [Option<usize>; 2],
    pub fader: Option<usize>,
    pub mode: Option<usize>,
    pub mix: Option<usize>,
    pub level: Option<usize>,
}

pub(crate) struct BlendControls {
    pub seek: bool,
    playing: bool,
    cue: [bool; 2],
    fader: f32,
    split: bool,
    mix: f32,
    level: f32,
}

impl Default for BlendControls {
    fn default() -> Self {
        Self {
            seek: false,
            playing: false,
            cue: [false, true],
            fader: 0.0,
            split: true,
            mix: 0.5,
            level: 0.75,
        }
    }
}

impl BlendControls {
    pub(crate) fn params(&self, [deck, mixer]: [u32; 2]) -> [(u32, &'static str, f64); 7] {
        [
            (deck, "play", f64::from(self.playing)),
            (mixer, "ch1_cue", f64::from(self.cue[0])),
            (mixer, "ch2_cue", f64::from(self.cue[1])),
            (mixer, "ch2_fader", f64::from(self.fader)),
            (mixer, "phones_mono", f64::from(self.split)),
            (mixer, "phones_mixing", f64::from(self.mix)),
            (mixer, "phones_level", f64::from(self.level)),
        ]
    }
}

impl State {
    pub(crate) fn bind_blend(&mut self, slots: Option<[usize; 2]>) {
        if self.blend != slots {
            for [deck, mixer] in [self.blend, slots].into_iter().flatten() {
                self.slots[deck].blend_ready = false;
                self.slots[deck].seek = false;
                self.slots[mixer].blend_ready = false;
            }
            self.blend = slots;
        }
    }

    pub(crate) fn prepare_take(&mut self) {
        if let Some([deck, mixer]) = self.blend {
            self.slots[deck].park();
            self.slots[deck].seek = true;
            if self.slots[mixer].blend_ready {
                self.slots[mixer].close_incoming();
            }
        }
    }

    pub(crate) fn blend_controls(&mut self) -> Option<BlendControls> {
        let [deck, mixer] = self.blend?;
        let player = &mut self.slots[deck];
        let playing = player.blend_ready && player.live.on(player.live.play, &player.values);
        let seek = core::mem::take(&mut player.seek);
        let mixer = &self.slots[mixer];
        let mut controls = BlendControls {
            playing,
            seek,
            ..BlendControls::default()
        };
        if mixer.blend_ready {
            let b = &mixer.live.blend;
            controls.fader = b.fader.map_or(controls.fader, |i| 1.0 - mixer.places[i]);
            for (cue, lamp) in controls.cue.iter_mut().zip(b.channel_cue) {
                if lamp.is_some() {
                    *cue = mixer.live.on(lamp, &mixer.values);
                }
            }
            controls.split = b.mode.map_or(controls.split, |i| mixer.places[i] == 0.0);
            controls.mix = b.mix.map_or(controls.mix, |i| mixer.turns[i]);
            controls.level = b.level.map_or(controls.level, |i| mixer.turns[i]);
        }
        Some(controls)
    }
}

impl Console {
    pub(super) fn ready_for_blend(&mut self, incoming: bool) {
        if self.blend_ready {
            return;
        }
        self.blend_ready = true;
        if incoming {
            self.park();
            return;
        }
        let defaults = BlendControls::default();
        self.channel_cue(0, defaults.cue[0]);
        self.close_incoming();
        let b = &self.live.blend;
        if let Some(i) = b.mode {
            self.places[i] = f32::from(!defaults.split);
        }
        for (index, value) in [(b.mix, defaults.mix), (b.level, defaults.level)] {
            if let Some(i) = index {
                self.turns[i] = value;
            }
        }
    }

    fn close_incoming(&mut self) {
        self.channel_cue(1, true);
        if let Some(i) = self.live.blend.fader {
            self.places[i] = 1.0;
        }
    }

    fn channel_cue(&mut self, channel: usize, active: bool) {
        if let Some(i) = self.live.blend.channel_cue[channel]
            && let Act::Light { off, on, .. } = self.live.lamps[i].act
        {
            self.values[i] = if active { on } else { off };
        }
    }

    pub(super) fn park(&mut self) {
        if let Some(i) = self.live.play
            && let Act::Light { off, .. } = self.live.lamps[i].act
        {
            self.values[i] = off;
        }
    }
}
