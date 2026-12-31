//! The trailer's sound: its tracks, groups, pedals, returns, modulators,
//! mix and scenes.

use super::*;

/// A track of notes from `root`, in octaves from C4: an A in all of them.
fn melodic(root: f64, gate: f64) -> TrackKind {
    TrackKind::Melodic {
        root,
        rows: (0..25).map(f64::from).collect(),
        gate,
    }
}

impl Making {
    pub(super) fn sound(&mut self) {
        let key = Scale {
            key: 9,
            shape: Shape::Minor,
        };
        self.run(Command::RenameSong {
            song: SONG,
            name: "Trailer".to_owned(),
        });
        self.run(Command::SetScale {
            song: SONG,
            scale: Some(key),
        });
        self.tracks();
        let (drums, music) = (self.drums(), self.music());
        self.low();
        self.returns();
        self.moves();
        self.master();
        self.scenes(drums, music);
    }

    fn tracks(&mut self) {
        // The snare's voice tuned up and cut short: a rim.
        self.add(5, "Rim", "confu.drums", TrackKind::Drum { note: 1 });
        self.add(8, "Acid", "confu.acid", melodic(-2.25, 0.5));
        self.add(9, "Pad", "confu.poly", melodic(-0.25, 0.9));
        self.add(10, "Piano", "confu.piano", melodic(-0.25, 0.75));
        self.add(11, "Solo", "confu.mono", melodic(-0.25, 0.9));
        for (name, colour) in [("Rim", "amber"), ("Solo", "ember")] {
            self.run(Command::SetTrackColour {
                track: self.seq(name),
                colour: Some(colour.to_owned()),
            });
        }
        for (name, swing) in [("Hat", 0.06), ("Rim", 0.12)] {
            self.run(Command::SetTrackSwing {
                track: self.seq(name),
                swing,
            });
        }
    }

    fn group(&mut self, name: &str, tracks: &[&str]) -> BlockId {
        let strip = self.fresh();
        self.edit(TopologyEdit::GroupTracks {
            tracks: tracks.iter().map(|t| self.seq(t)).collect(),
            strip,
            name: name.to_owned(),
        });
        strip
    }

    /// The kit, glued by a compressor and warmed by tape.
    fn drums(&mut self) -> BlockId {
        self.set(
            self.voice("Kick"),
            &[
                ("kick_tune", 46.0),
                ("kick_decay", 380.0),
                ("kick_punch", 0.6),
            ],
        );
        self.set(
            self.voice("Rim"),
            &[
                ("snare_tune", 390.0),
                ("snare_decay", 45.0),
                ("snare_snap", 0.25),
            ],
        );
        self.set(self.voice("Open"), &[("open_decay", 210.0)]);
        let strip = self.group("Drums", &["Kick", "Snare", "Clap", "Hat", "Open", "Rim"]);
        let chain = Chain::Group(strip);
        self.pedal(
            chain,
            0,
            "confu.compressor",
            &[
                ("suppress", 0.3),
                ("attack", 25.0),
                ("release", 120.0),
                ("sc_hpf", 120.0),
                ("mix", 0.6),
            ],
        );
        self.pedal(chain, 0, "confu.saturator", &[("drive", 0.2), ("mix", 0.7)]);
        self.run(Command::SetGroupSwing {
            group: strip,
            swing: 0.03,
        });
        self.mix("Kick", &[("gain", -7.0)]);
        self.mix("Snare", &[("gain", -7.0), ("send_b", 0.08)]);
        self.mix("Clap", &[("gain", -4.0), ("send_b", 0.14)]);
        self.mix(
            "Hat",
            &[("gain", -4.5), ("low_cut", 1.0), ("low_cut_freq", 300.0)],
        );
        self.mix("Open", &[("gain", -6.0), ("send_b", 0.05)]);
        self.mix("Rim", &[("gain", -9.0), ("pan", 0.35), ("send_a", 0.2)]);
        strip
    }

    /// Chords and tunes, which make way for every kick.
    fn music(&mut self) -> BlockId {
        self.set(
            self.voice("Pad"),
            &[
                ("pulse", 1.0),
                ("pw", 0.35),
                ("sub", 0.15),
                ("cutoff", 1_900.0),
                ("resonance", 0.1),
                ("env_amount", 0.15),
                ("attack", 90.0),
                ("sustain", 0.8),
                ("release", 700.0),
                ("chorus", 2.0),
            ],
        );
        self.set(self.voice("Piano"), &[("hardness", 0.72), ("width", 0.8)]);
        self.set(
            self.voice("Solo"),
            &[
                ("cutoff", 1_100.0),
                ("emphasis", 0.25),
                ("contour", 0.45),
                ("f_attack", 20.0),
                ("f_decay", 900.0),
                ("a_attack", 8.0),
                ("glide", 70.0),
                ("osc3_level", 0.35),
            ],
        );
        let voice = |m: &Self, name| Chain::Voice(m.voice(name));
        self.pedal(
            voice(self, "Pad"),
            0,
            "confu.ensemble",
            &[("mode", 1.0), ("mix", 0.6)],
        );
        self.pedal(voice(self, "Lead"), 0, "confu.overdrive", &[("drive", 0.3)]);
        self.pedal(
            voice(self, "Solo"),
            0,
            "confu.fuzz",
            &[("fuzz", 0.35), ("mix", 0.3)],
        );
        let echo = self.pedal(
            voice(self, "Solo"),
            0,
            "confu.echo",
            &[("time", 4.0), ("intensity", 0.4), ("echo", 0.3)],
        );
        self.edit(TopologyEdit::SetTrails {
            block: echo,
            trails: true,
        });
        let strip = self.group("Music", &["Lead", "Pad", "Piano", "Solo"]);
        self.pump(Chain::Group(strip), 0.6);
        self.set(self.voice("Lead"), &[("cutoff", 2_100.0)]);
        // A push up opens the lead's filter, a push down closes it.
        let way = |param: &str, amount| {
            Some(Push {
                param: param.to_owned(),
                amount,
            })
        };
        self.run(Command::SetStick {
            track: self.seq("Lead"),
            stick: Some(Stick([
                way("cutoff", 0.4),
                way("cutoff", -0.4),
                way("bend", -0.5),
                way("vibrato", 1.0),
            ])),
        });
        self.mix(
            "Lead",
            &[
                ("gain", -9.5),
                ("pan", -0.15),
                ("send_a", 0.3),
                ("send_b", 0.15),
            ],
        );
        self.mix(
            "Pad",
            &[
                ("gain", -11.0),
                ("send_b", 0.25),
                ("low_cut", 1.0),
                ("low_cut_freq", 180.0),
            ],
        );
        self.mix(
            "Piano",
            &[
                ("gain", 3.0),
                ("send_a", 0.08),
                ("send_b", 0.2),
                ("low_cut", 1.0),
                ("low_cut_freq", 140.0),
            ],
        );
        self.mix("Solo", &[("gain", -9.0), ("send_b", 0.3)]);
        strip
    }

    /// A ducker at the end of a chain that follows the kick's notes.
    pub(super) fn pump(&mut self, chain: Chain, depth: f64) {
        let duck = self.pedal(
            chain,
            0,
            "confu.ducker",
            &[("depth", depth), ("source", 1.0)],
        );
        self.edit(TopologyEdit::SetKey {
            block: duck,
            key: Some(KeySource::Notes(self.seq("Kick"))),
        });
    }

    /// Bass and acid: one stays round, one bites.
    fn low(&mut self) {
        let bass = Chain::Voice(self.voice("Bass"));
        self.pedal(
            bass,
            0,
            "confu.eq",
            &[
                ("b1_on", 1.0),
                ("b1_freq", 34.0),
                ("b3_on", 1.0),
                ("b3_freq", 240.0),
                ("b3_gain", -2.5),
            ],
        );
        self.pump(bass, 0.5);
        self.set(
            self.voice("Acid"),
            &[
                ("voicing", 1.0),
                ("cutoff", 560.0),
                ("resonance", 0.72),
                ("env_mod", 0.55),
                ("accent", 0.7),
            ],
        );
        let acid = Chain::Voice(self.voice("Acid"));
        self.pedal(
            acid,
            0,
            "confu.distortion",
            &[("dist", 0.3), ("tone", 0.65)],
        );
        self.pump(acid, 0.35);
        self.mix("Bass", &[("gain", -9.0), ("mono_below", 200.0)]);
        self.mix(
            "Acid",
            &[
                ("gain", -5.0),
                ("pan", 0.1),
                ("send_a", 0.12),
                ("send_b", 0.06),
                ("send_c", 0.2),
                ("low_cut", 1.0),
                ("low_cut_freq", 110.0),
            ],
        );
    }

    fn returns(&mut self) {
        self.set(Slot::DELAY, &[("feedback", 0.42), ("tone", 3_200.0)]);
        self.set(
            Slot::REVERB,
            &[("size", 0.75), ("decay", 2.4), ("low_cut", 220.0)],
        );
        // A worn tape for the acid line, on a return of its own.
        let id = self.fresh();
        let module = registered("confu.echo").expect("a pedal of ours").id;
        self.edit(TopologyEdit::AddReturn {
            send: 2,
            block: Block::new(id, module),
        });
        self.set(id, &[("time", 2.0), ("intensity", 0.5), ("wear", 0.5)]);
    }

    /// Four slow hands: on the acid's filter over eight bars, on its pedal
    /// while that filter is shut, on the pad's filter, and one that walks the
    /// hat round the middle.
    fn moves(&mut self) {
        let arch = "0:-1 0.5:1";
        let wave = "0:0 0.25:1 0.75:-1";
        let (acid, pad) = (self.voice("Acid"), self.voice("Pad"));
        let hat = self.0.topology.voice(self.voice("Hat"));
        let pan = format!("ch{}_pan", hat.expect("a voice of its own").channel + 1);
        self.modulate("Acid", 128.0, arch, (acid, "cutoff", 0.16));
        let dirt = self
            .0
            .topology
            .voice(acid)
            .expect("a voice of its own")
            .effects[0]
            .id;
        self.modulate("Acid", 96.0, arch, (dirt, "dist", 0.15));
        self.modulate("Pad", 64.0, wave, (pad, "cutoff", 0.08));
        self.modulate("Hat", 6.0, wave, (Slot::MIXER, &pan, 0.12));
    }

    pub(super) fn modulate(
        &mut self,
        track: &str,
        rate: f64,
        shape: &str,
        (to, param, amount): (BlockId, &str, f64),
    ) {
        let from = self.fresh();
        let module = registered("confu.lfo").expect("a modulator of ours").id;
        self.edit(TopologyEdit::AddModulator(Modulator {
            block: Block::new(from, module),
            track: self.seq(track),
            shape: self::shape(shape),
        }));
        self.set(from, &[("rate", rate)]);
        self.run(Command::SetRoute {
            from,
            output: "out",
            to,
            param: param.to_owned(),
            amount: Some(amount),
        });
    }

    /// A light hand on the whole mix, before the Punch FX.
    fn master(&mut self) {
        self.pedal(
            Chain::Master,
            1,
            "confu.eq",
            &[
                ("b1_on", 1.0),
                ("b1_freq", 28.0),
                ("b6_on", 1.0),
                ("b6_freq", 4_500.0),
                ("b6_gain", 2.5),
                ("b6_q", 0.6),
                ("b7_on", 1.0),
                ("b7_freq", 9_000.0),
                ("b7_gain", 2.5),
            ],
        );
        self.pedal(
            Chain::Master,
            1,
            "confu.compressor",
            &[
                ("suppress", 0.2),
                ("attack", 30.0),
                ("auto", 1.0),
                ("sc_hpf", 100.0),
            ],
        );
        self.set(Slot::MASTER, &[("gain", 6.0)]);
    }

    /// Two places to take the mix by hand: the second scene leaves only the
    /// tunes in a big room, the third opens every filter.
    fn scenes(&mut self, drums: BlockId, music: BlockId) {
        let (bass, acid, pad) = (self.voice("Bass"), self.voice("Acid"), self.voice("Pad"));
        let locks: [(usize, BlockId, &str, f64); 8] = [
            (1, drums, "gain", -24.0),
            (1, music, "send_b", 0.5),
            (1, bass, "cutoff", 90.0),
            (1, Slot::REVERB, "decay", 7.0),
            (2, bass, "cutoff", 900.0),
            (2, acid, "cutoff", 1_800.0),
            (2, acid, "resonance", 0.85),
            (2, pad, "cutoff", 5_000.0),
        ];
        for (index, block, id, value) in locks {
            self.run(Command::LockScene {
                index,
                block,
                id: String::from(id),
                value: Some(value),
            });
        }
    }
}
