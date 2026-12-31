//! The factory project: the starting song and the drum-kit split.

use super::*;

impl Project {
    /// The factory project: a groove that shows off the sequencer, every
    /// drum on its own mixer channel.
    pub fn factory() -> Self {
        let mut project = Self::legacy_factory();
        project.split_kit();
        // Gain staging follows common studio practice: channels peak around
        // -10 to -6 dBFS, the mix bus keeps ~6 dB of headroom, and the master
        // gain drives the final limiter only lightly (-1 dBTP ceiling).
        // Balanced with `confu render`'s per-slot peaks. Each drum saturates
        // on its own, so quiet hits keep the drive's makeup gain; hats and
        // clap sit a little off centre.
        //
        // Sends stay light and only where they flatter: the bass and lead
        // synths and the hats. Kick, snare and clap are dry, so the low end
        // stays tight and the returns never smear the groove.
        #[rustfmt::skip]
        let balance = [
            ("ch1_gain", -3.0),
            ("ch2_gain", -6.0), ("ch2_send_b", 0.05),
            ("ch3_gain", -8.0), ("ch3_send_a", 0.15), ("ch3_send_b", 0.12),
            ("ch4_gain", -9.0), ("ch5_gain", -10.0), ("ch5_pan", -0.08),
            ("ch6_gain", -8.0), ("ch6_pan", 0.18), ("ch6_send_a", 0.05), ("ch6_send_b", 0.06),
            ("ch7_gain", -9.0), ("ch7_pan", -0.12), ("ch7_send_b", 0.08),
        ];
        let mixer = project.params.entry(Slot::MIXER).or_default();
        mixer.retain(|id, _| !id.contains("_send_"));
        for (id, value) in balance {
            mixer.insert(id.to_owned(), value);
        }
        // The bus's 6 dB of headroom, made up before the limiter: about
        // -16 LUFS integrated, the level AES TD1008 suggests for delivery.
        project
            .params
            .entry(Slot::MASTER)
            .or_default()
            .insert("gain".to_owned(), 6.0);
        project
    }

    /// The factory project as v1–v4 laid it out: one shared drum kit voice.
    /// Migration builds older saves on it.
    pub fn legacy_factory() -> Self {
        const MINOR: [f64; 8] = [0.0, 2.0, 3.0, 5.0, 7.0, 8.0, 10.0, 12.0];
        let drum = |name: &str, note: u32, k: usize, hits: &dyn Fn(usize) -> f64| {
            let mut steps = Steps::default();
            for (i, step) in steps.iter_mut().take(DEFAULT_LENGTH as usize).enumerate() {
                let v = hits(i);
                if v > 0.0 {
                    *step = Some(Step::new(v));
                }
            }
            let track = Track {
                name: name.to_owned(),
                seq: Slot::DRUM_SEQS[k],
                target: Slot::DRUMS,
                target_type: "confu.drums",
                kind: TrackKind::Drum { note },
                colour: None,
                midi_channel: None,
                input: None,
                swing: 0.0,
                fine: 0.0,
                tuning: None,
                stick: None,
            };
            (track, steps)
        };
        let at = |hits: &'static [usize]| move |i| if hits.contains(&i) { 0.85 } else { 0.0 };
        let melodic = |name: &str,
                       seq_slot,
                       target,
                       root,
                       gate,
                       rows: [Option<u32>; DEFAULT_LENGTH as usize]| {
            let mut steps = Steps::default();
            for (step, row) in steps.iter_mut().zip(rows) {
                *step = row.map(|r| Step::on_note(0.85, MINOR[r as usize] as i32));
            }
            let track = Track {
                name: name.to_owned(),
                seq: seq_slot,
                target,
                target_type: "confu.synth",
                kind: TrackKind::Melodic {
                    root,
                    rows: MINOR.to_vec(),
                    gate,
                },
                colour: None,
                midi_channel: None,
                input: None,
                swing: 0.0,
                fine: 0.0,
                tuning: None,
                stick: None,
            };
            (track, steps)
        };

        let mut kick = drum("Kick", 0, 0, &at(&[0, 4, 8, 12]));
        // A ratchet into the downbeat on the last step, every second loop.
        kick.1[15] = Some(Step {
            ratchet: 3,
            condition: 22,
            ..Step::new(0.6)
        });
        let mut hat = drum("Hat", 2, 3, &|i| match i {
            10 => 0.0,
            i if i % 2 == 0 => 0.8,
            _ => 0.45,
        });
        for i in [1, 5, 9, 13] {
            if let Some(s) = &mut hat.1[i] {
                s.chance = 0.75;
            }
        }
        let (n, x) = (None, Some);
        #[rustfmt::skip]
        let bass = melodic("Bass", Slot::BASS_SEQ, Slot::BASS, -2.25, 0.6,
            [x(0), n, n, x(0), n, n, x(7), n, x(2), n, x(0), x(6), n, n, x(4), n]);
        #[rustfmt::skip]
        let lead = melodic("Lead", Slot::LEAD_SEQ, Slot::LEAD, 0.75, 0.4,
            [x(0), n, n, x(4), n, n, x(2), n, x(6), n, x(0), n, n, x(2), x(4), n]);
        let (tracks, steps): (Vec<Track>, Vec<Steps>) = [
            kick,
            drum("Snare", 1, 1, &at(&[4, 12])),
            drum("Clap", 4, 2, &at(&[12])),
            hat,
            drum("Open", 3, 4, &at(&[10])),
            bass,
            lead,
        ]
        .into_iter()
        .unzip();
        let pattern = Pattern {
            id: PatternId(0),
            name: "P1".to_owned(),
            curves: BTreeMap::new(),
            tracks: keyed(tracks.iter().zip(steps).map(|(track, steps)| {
                let sequence = Sequence {
                    steps,
                    ..Sequence::default()
                };
                (track.seq, sequence)
            })),
        };

        let map = |pairs: &[(&str, f64)]| -> BTreeMap<String, f64> {
            keyed(pairs.iter().map(|&(k, v)| (k.to_owned(), v)))
        };
        #[rustfmt::skip]
        let params = keyed([
            (Slot::BASS, map(&[("waveform", 0.0), ("detune", 0.05), ("cutoff", 260.0), ("resonance", 0.45), ("env_amount", 3.5), ("filter_decay", 180.0), ("attack", 1.0), ("decay", 250.0), ("sustain", 0.4), ("release", 80.0), ("level", 1.0)])),
            (Slot::LEAD, map(&[("waveform", 1.0), ("pulse_width", 0.35), ("cutoff", 1400.0), ("resonance", 0.3), ("env_amount", 2.5), ("filter_decay", 220.0), ("attack", 2.0), ("decay", 220.0), ("sustain", 0.2), ("release", 300.0), ("level", 0.5)])),
            (Slot::MIXER, map(&[("ch1_send_b", 0.08), ("ch3_gain", -5.0), ("ch3_pan", 0.2), ("ch3_send_a", 0.35), ("ch3_send_b", 0.3)])),
            (Slot::DELAY, map(&[("time", 2.0), ("feedback", 0.4)])),
            (Slot::REVERB, map(&[("size", 0.7), ("decay", 2.5)])),
            (Slot::MASTER, map(&[("gain", 3.0)])),
        ].into_iter());

        Self {
            songs: vec![Song {
                id: SongId(0),
                name: "Song 1".to_owned(),
                tempo: 122.0,
                swing: 0.2,
                grid: SwingGrid::default(),
                signature: Signature::COMMON,
                scale: None,
                tuning: None,
                rows: Vec::new(),
            }],
            patterns: vec![pattern],
            tracks,
            topology: Topology::legacy(),
            params,
            recordings: BTreeMap::new(),
            sounds: BTreeMap::new(),
            samplers: BTreeMap::new(),
            knobs: BTreeMap::new(),
            scenes: vec![Scene::default(); SCENES],
            ends: [0, 1],
            extensions: None,
        }
    }

    /// Gives every drum lane but the first its own voice and mixer channel,
    /// so each drum has a strip, inserts and sends of its own. The factory
    /// song is the legacy layout after this.
    pub fn split_kit(&mut self) {
        let next_id = |project: &Self| {
            project
                .topology
                .blocks()
                .map(|b| b.id)
                .chain(project.tracks.iter().map(|t| t.seq))
                .max()
                .map_or(0, |id| id + 1)
        };
        loop {
            let Some(track) = self
                .tracks
                .iter()
                .filter(|t| t.target_type == "confu.drums")
                .skip(1)
                .find(|t| self.tracks.iter().filter(|o| o.target == t.target).count() > 1)
                .map(|t| t.seq)
            else {
                return;
            };
            let Some(channel) = self.free_channel() else {
                return;
            };
            let edit = crate::TopologyEdit::SplitTrack {
                track,
                instrument: next_id(self),
                channel,
            };
            edit.apply(self)
                .expect("a shared drum lane splits onto a free channel");
        }
    }
}
