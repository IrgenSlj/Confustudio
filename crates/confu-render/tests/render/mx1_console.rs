//! MX-1 as a set has it, for its render checks.

use confu_modules::clubmixer::desk::{self, At, SETTINGS};
use confu_modules::clubmixer::strip::{self, ClubStrip};
use confu_modules::clubmixer::{CHANNELS, ClubMixer, DESCRIPTOR};
use confu_sdk::{EventQueue, Module, PrepareContext, ProcessContext, Transport};

pub const RATE: usize = 48_000;

/// The most frames in a block.
const MOST: usize = 1_024;

/// The whole console, a strip before each channel, with its settings by their
/// names.
pub struct Desk {
    strips: [ClubStrip; CHANNELS],
    mixer: ClubMixer,
    settings: Vec<f32>,
    frame: u64,
    pub block: usize,
    /// What the source on channel 1 says of its tempo, if it says any.
    pub tempo: Option<f32>,
}

impl Desk {
    pub fn new(controls: &[(&str, f32)]) -> Self {
        let mut desk = Self {
            strips: Default::default(),
            mixer: ClubMixer::default(),
            settings: SETTINGS.iter().map(|p| p.default).collect(),
            frame: 0,
            block: 128,
            tempo: None,
        };
        for &(id, value) in controls {
            desk.turn(id, value);
        }
        let ctx = PrepareContext {
            sample_rate: RATE as f32,
            max_block: MOST,
        };
        let (heads, mixer) = desk.params();
        for (strip, params) in desk.strips.iter_mut().zip(&heads) {
            strip.prepare(&ctx);
            strip.reset(params);
        }
        desk.mixer.prepare(&ctx);
        desk.mixer.reset(&mixer);
        desk
    }

    pub fn turn(&mut self, id: &str, value: f32) {
        self.settings[desk::find(id).expect(id)] = value;
    }

    /// The settings of each strip, and of the mixer.
    fn params(&self) -> ([Vec<f32>; CHANNELS], Vec<f32>) {
        let mut heads = [(); CHANNELS].map(|()| vec![0.0; strip::DESCRIPTOR.params.len()]);
        let mut mixer = vec![0.0; DESCRIPTOR.params.len()];
        for (i, &value) in self.settings.iter().enumerate() {
            match desk::at(i) {
                At::Strip(channel, param) => heads[channel][param] = value,
                At::Strips(param) => heads.iter_mut().for_each(|head| head[param] = value),
                // Nothing is on SEND / RETURN here.
                At::Return(_) => {}
                At::Mixer(param) => mixer[param] = value,
            }
        }
        (heads, mixer)
    }

    /// Every output for `inputs`, the song at 120: the left and right of each
    /// channel, then the microphone, empty where nothing is plugged in.
    pub fn run(&mut self, inputs: &[&[f32]]) -> Vec<Vec<f32>> {
        let length = inputs.iter().map(|input| input.len()).max().unwrap_or(0);
        let mut heard = vec![Vec::with_capacity(length); DESCRIPTOR.outputs.len()];
        let mut from = 0;
        while from < length {
            let frames = self.block.min(length - from);
            let parts: Vec<&[f32]> = (inputs.iter())
                .map(|input| input.get(from..from + frames).unwrap_or(&[]))
                .collect();
            for (heard, out) in heard.iter_mut().zip(self.play(&parts, frames)) {
                heard.extend(out);
            }
            from += frames;
        }
        assert!(heard.iter().flatten().all(|sample| sample.is_finite()));
        heard
    }

    fn play(&mut self, parts: &[&[f32]], frames: usize) -> Vec<Vec<f32>> {
        let port = |id: &str| DESCRIPTOR.inputs.iter().position(|p| p.id == id).unwrap();
        let silence = vec![0.0; frames];
        let tempo = vec![self.tempo.unwrap_or(0.0); frames];
        let mut inputs = vec![&silence[..]; DESCRIPTOR.inputs.len()];
        let mut connected = u64::from(self.tempo.is_some()) << port("ch1_tempo");
        for (i, part) in parts
            .iter()
            .enumerate()
            .filter(|(_, part)| !part.is_empty())
        {
            inputs[i] = part;
            connected |= 1 << i;
        }
        inputs[port("ch1_tempo")] = &tempo;
        let transport = Transport {
            sample_rate: RATE as f64,
            frame: self.frame,
            ..Transport::default()
        };
        let (params, settings) = self.params();
        let mut heads = vec![vec![f32::NAN; frames]; 2 * CHANNELS];
        let mut sends = vec![vec![f32::NAN; frames]; 2];
        for (channel, strip) in self.strips.iter_mut().enumerate() {
            let from = 2 * channel;
            let says = u64::from(channel == 0 && self.tempo.is_some()) << 2;
            let mut outputs: Vec<_> = (heads[from..from + 2].iter_mut())
                .chain(&mut sends)
                .map(Vec::as_mut_slice)
                .collect();
            strip.process(&mut ProcessContext {
                frames,
                params: &params[channel],
                events: &[],
                events_out: &mut EventQueue::new(),
                transport: &transport,
                connected_inputs: connected >> from & 3 | says,
                inputs: &[inputs[from], inputs[from + 1], &tempo],
                outputs: &mut outputs,
            });
        }
        for (input, head) in inputs.iter_mut().zip(&heads) {
            *input = head;
        }
        let mut out = vec![vec![f32::NAN; frames]; DESCRIPTOR.outputs.len()];
        let mut outputs: Vec<_> = out.iter_mut().map(Vec::as_mut_slice).collect();
        self.mixer.process(&mut ProcessContext {
            frames,
            params: &settings,
            events: &[],
            events_out: &mut EventQueue::new(),
            transport: &transport,
            connected_inputs: connected,
            inputs: &inputs,
            outputs: &mut outputs,
        });
        self.frame += frames as u64;
        out
    }

    /// The program's left side for `signal` on both sides of channel 1.
    pub fn hear(&mut self, signal: &[f32]) -> Vec<f32> {
        self.run(&[signal, signal]).swap_remove(0)
    }
}

/// One output of [`Desk::run`], by its name.
pub fn output<'a>(heard: &'a [Vec<f32>], id: &str) -> &'a [f32] {
    let at = DESCRIPTOR.outputs.iter().position(|port| port.id == id);
    &heard[at.unwrap_or_else(|| panic!("missing {id}"))]
}
