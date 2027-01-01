//! Runtime-only graph wire format. The producer and consumer use the same
//! engine build, so registry indices refer to the same module descriptors.
//! All words are little endian. Persisted patches continue to use JSON.

use super::*;

const MAGIC: &[u8; 4] = b"CFP1";
const BUS_MAGIC: &[u8; 4] = b"CFP2";
const NONE: usize = u32::MAX as usize;
const BAD: &str = "invalid prepared graph";
type Result<T> = core::result::Result<T, &'static str>;

struct Writer(Vec<u8>);

impl Writer {
    fn word(&mut self, n: usize) -> Result<()> {
        self.0
            .extend_from_slice(&u32::try_from(n).map_err(|_| BAD)?.to_le_bytes());
        Ok(())
    }

    fn stereo(&mut self, bus: Option<[usize; 3]>) -> Result<()> {
        match bus {
            Some(bus) => bus.into_iter().try_for_each(|n| self.word(n)),
            None => self.word(NONE),
        }
    }

    fn float(&mut self, n: f32) {
        self.0.extend_from_slice(&n.to_le_bytes());
    }

    fn double(&mut self, n: f64) {
        self.0.extend_from_slice(&n.to_le_bytes());
    }

    fn points(&mut self, points: &[Point]) -> Result<()> {
        self.word(points.len())?;
        for point in points {
            self.double(point.at);
            self.float(point.value);
            self.float(point.tension);
        }
        Ok(())
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (head, rest) = self.0.split_at_checked(N).ok_or(BAD)?;
        self.0 = rest;
        head.try_into().map_err(|_| BAD)
    }

    fn word(&mut self) -> Result<usize> {
        Ok(u32::from_le_bytes(self.take()?) as usize)
    }

    fn float(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.take()?))
    }

    fn double(&mut self) -> Result<f64> {
        Ok(f64::from_le_bytes(self.take()?))
    }

    // Reject oversized counts before reserving any storage. The minimum
    // serialized entry width also bounds allocations for short packets.
    fn list<T>(
        &mut self,
        len: usize,
        max: usize,
        min_width: usize,
        mut read: impl FnMut(&mut Self) -> Result<T>,
    ) -> Result<Vec<T>> {
        if len > max || len > self.0.len() / min_width {
            return Err(BAD);
        }
        let mut values = Vec::with_capacity(len);
        for _ in 0..len {
            values.push(read(self)?);
        }
        Ok(values)
    }

    fn points(&mut self) -> Result<Vec<Point>> {
        let len = self.word()?;
        self.list(len, MAX_POINTS, 16, |r| {
            Ok(Point {
                at: r.double()?,
                value: r.float()?,
                tension: r.float()?,
            })
        })
    }
}

impl Patch {
    /// Packs a validated JSON patch for the audio worklet. This encoding is
    /// ephemeral and must be decoded by the same version of the engine.
    pub fn to_prepared(
        &self,
        factory: &dyn ModuleFactory,
    ) -> core::result::Result<Vec<u8>, &'static str> {
        let stereo_buses = self.cue.is_some() || self.record.is_some() || self.input.is_some();
        let magic = if stereo_buses { BUS_MAGIC } else { MAGIC };
        let mut w = Writer(magic.to_vec());
        w.double(self.tempo);
        w.word(self.meter.runs().len())?;
        for &(bars, signature) in self.meter.runs() {
            w.word(bars as usize)?;
            w.word(signature.beats().into())?;
            w.word(signature.unit().into())?;
        }
        w.word(self.modules.len())?;
        for m in &self.modules {
            let kind = factory
                .descriptors()
                .iter()
                .position(|d| d.id == m.descriptor.id)
                .ok_or(BAD)?;
            w.word(m.slot)?;
            w.word(kind)?;
            w.word(m.bypass.code().into())?;
            w.float(m.fine);
            if m.params.len() != m.descriptor.params.len() {
                return Err(BAD);
            }
            for &value in &m.params {
                w.float(value);
            }
            w.word(m.data.len())?;
            for (offset, values) in &m.data {
                w.word(*offset)?;
                w.word(values.len())?;
                for &value in values {
                    w.float(value);
                }
            }
            w.word(m.modulation.len())?;
            for modulation in &m.modulation {
                w.word(modulation.param)?;
                w.word(modulation.seq.unwrap_or(NONE))?;
                w.word(modulation.lanes.len())?;
                for lane in &modulation.lanes {
                    // The pattern, above it the slot it names, from 1, and on
                    // top what it is drawn over.
                    let seq = lane.seq.map_or(0, |seq| seq + 1);
                    let over = lane.over as usize;
                    w.word(usize::from(lane.pattern) | seq << 8 | over << 30)?;
                    w.word(lane.every.unwrap_or(0).into())?;
                    w.points(&lane.points)?;
                }
                w.word(modulation.sources.len())?;
                for source in &modulation.sources {
                    w.word(source.slot)?;
                    w.word(source.port)?;
                    w.float(source.amount);
                }
            }
        }
        let drawn = |c: &&Cable| matches!(c, Cable::Control { .. });
        w.word(self.cables.len() - self.cables.iter().filter(drawn).count())?;
        for &cable in &self.cables {
            let (src, dst, out, input) = match cable {
                Cable::Audio { from, to } => (from.0, to.0, from.1, to.1),
                Cable::Events { from, to } => (from, to, NONE, NONE),
                Cable::Notes { of, to } => (of, to, 0, NONE),
                // Drawn again from the modulation.
                Cable::Control { .. } => continue,
            };
            for field in [src, dst, out, input] {
                w.word(field)?;
            }
        }
        let out = |bus: Option<PatchOutput>| bus.map(|out| [out.slot, out.left, out.right]);
        w.stereo(out(self.output))?;
        if stereo_buses {
            w.stereo(out(self.cue))?;
            w.stereo(out(self.record))?;
            w.stereo(self.input.map(|to| [to.slot, to.left, to.right]))?;
        }
        w.word(self.carry.as_ref().map_or(NONE, Vec::len))?;
        if let Some(pairs) = &self.carry {
            for &(old, new) in pairs {
                w.word(old)?;
                w.word(new)?;
            }
        }
        w.word(self.midi.len())?;
        for route in &self.midi {
            w.word(route.track as usize)?;
            w.word(route.slot)?;
            w.word(route.channel.map_or(NONE, usize::from))?;
            let (kind, octaves) = match route.pitch {
                Some(pitch) => (1, pitch),
                None if route.up != 0.0 => (2, route.up),
                None => (0, 0.0),
            };
            w.word(kind)?;
            w.float(octaves);
            let (param, amount) = route.wheel.unwrap_or((NONE, 0.0));
            w.word(param)?;
            w.float(amount);
        }
        let mut occupied = [false; MAX_SLOTS];
        let mut sequencers = [false; MAX_SLOTS];
        let mut span = 0;
        for m in &self.modules {
            *occupied.get_mut(m.slot).ok_or(BAD)? = true;
            sequencers[m.slot] = m.descriptor.kind == confu_sdk::ModuleKind::Sequencer;
            span = span.max(m.slot + 1);
        }
        let held = |slots: &[bool], slot| slots.get(slot).copied().unwrap_or(false);
        let order = crate::execution_order(
            span,
            &self.cables,
            |slot| held(&occupied, slot),
            |slot| held(&sequencers, slot),
        );
        w.word(order.len())?;
        for slot in order {
            w.word(slot)?;
        }
        Ok(w.0)
    }

    /// Validates and decodes a runtime graph before any live state is touched.
    pub fn from_prepared(
        bytes: &[u8],
        factory: &dyn ModuleFactory,
    ) -> core::result::Result<PreparedPatch, &'static str> {
        let (payload, stereo_buses) = if let Some(payload) = bytes.strip_prefix(BUS_MAGIC) {
            (payload, true)
        } else {
            (
                bytes
                    .strip_prefix(MAGIC)
                    .ok_or("unsupported prepared graph version")?,
                false,
            )
        };
        let mut r = Reader(payload);
        let tempo = r.double()?;
        if !(TEMPO_RANGE.0..=TEMPO_RANGE.1).contains(&tempo) {
            return Err(BAD);
        }
        let count = r.word()?;
        let runs = r.list(count, MAX_RUNS, 12, |r| {
            meter_run(r.word()?, r.word()?, r.word()?).ok_or(BAD)
        })?;
        let meter = Meter::new(runs);
        let count = r.word()?;
        let mut descriptors = [None; MAX_SLOTS];
        let modules = r.list(count, MAX_SLOTS, 24, |r| {
            let slot = r.word()?;
            let descriptor = *factory.descriptors().get(r.word()?).ok_or(BAD)?;
            if descriptors
                .get_mut(slot)
                .ok_or(BAD)?
                .replace(descriptor)
                .is_some()
            {
                return Err(BAD);
            }
            let bypass =
                BypassMode::from_code(u16::try_from(r.word()?).map_err(|_| BAD)?).ok_or(BAD)?;
            if bypass != BypassMode::Active && descriptor.kind != confu_sdk::ModuleKind::Effect {
                return Err(BAD);
            }
            let fine = r.float()?;
            if !tunes(descriptor, fine) {
                return Err(BAD);
            }
            let count = descriptor.params.len();
            let params = r.list(count, count, 4, Reader::float)?;
            if params
                .iter()
                .zip(descriptor.params)
                .any(|(&v, d)| !(d.min..=d.max).contains(&v))
            {
                return Err(BAD);
            }
            let writes = r.word()?;
            let data = r.list(writes, usize::MAX, 8, |r| {
                let offset = r.word()?;
                let len = r.word()?;
                offset
                    .checked_add(len)
                    .filter(|&end| end <= NONE)
                    .ok_or(BAD)?;
                Ok((offset, r.list(len, usize::MAX, 4, Reader::float)?))
            })?;
            let count = r.word()?;
            let mut seen = if count == 0 {
                Vec::new()
            } else {
                vec![false; descriptor.params.len()]
            };
            let modulation = r.list(count, seen.len(), 12, |r| {
                let param = r.word()?;
                if core::mem::replace(seen.get_mut(param).ok_or(BAD)?, true) {
                    return Err(BAD);
                }
                let seq = match r.word()? {
                    NONE => None,
                    seq => Some(seq),
                };
                let len = r.word()?;
                let lanes = r.list(len, MAX_LANES, 12, |r| {
                    let word = r.word()?;
                    let over = match word >> 30 {
                        0 => Over::Pattern,
                        1 => Over::Shared,
                        2 => Over::Section,
                        _ => return Err(BAD),
                    };
                    Ok(Lane {
                        pattern: (word & 0xff) as u8,
                        over,
                        seq: (word >> 8 & 0x3f_ffff).checked_sub(1),
                        every: match u8::try_from(r.word()?).map_err(|_| BAD)? {
                            0 => None,
                            steps => Some(steps),
                        },
                        points: r.points()?,
                    })
                })?;
                let len = r.word()?;
                let sources = r.list(len, MAX_SOURCES, 12, |r| {
                    Ok(Source {
                        slot: r.word()?,
                        port: r.word()?,
                        amount: r.float()?,
                    })
                })?;
                let spec = Modulation {
                    param,
                    seq,
                    lanes,
                    sources,
                };
                spec.check(descriptor).map_err(|_| BAD)?;
                Ok(spec)
            })?;
            Ok(PatchModule {
                slot,
                descriptor,
                params,
                data,
                modulation,
                bypass,
                fine,
            })
        })?;

        let descriptor = |slot: usize| descriptors.get(slot).copied().flatten().ok_or(BAD);
        let count = r.word()?;
        let mut cables = r.list(count, usize::MAX, 16, |r| {
            let (src, dst, out, input) = (r.word()?, r.word()?, r.word()?, r.word()?);
            let (source, destination) = (descriptor(src)?, descriptor(dst)?);
            if out == NONE && input == NONE {
                Ok(Cable::Events { from: src, to: dst })
            } else if out == 0 && input == NONE {
                Ok(Cable::Notes { of: src, to: dst })
            } else if out < source.outputs.len() && input < destination.inputs.len() {
                Ok(Cable::Audio {
                    from: (src, out),
                    to: (dst, input),
                })
            } else {
                Err(BAD)
            }
        })?;
        let mut stereo = |ports: fn(&ModuleDescriptor) -> usize| {
            let slot = r.word()?;
            if slot == NONE {
                return Ok(None);
            }
            let (left, right) = (r.word()?, r.word()?);
            let count = ports(descriptor(slot)?);
            if left >= count || right >= count {
                return Err(BAD);
            }
            Ok(Some([slot, left, right]))
        };
        let mut out = || {
            let ports = stereo(|d| d.outputs.len())?;
            Ok(ports.map(|[slot, left, right]| PatchOutput { slot, left, right }))
        };
        let output = out()?;
        let (cue, record, input) = if stereo_buses {
            let (cue, record) = (out()?, out()?);
            let input = stereo(|d| d.inputs.len())?;
            let input = input.map(|[slot, left, right]| PatchInput { slot, left, right });
            (cue, record, input)
        } else {
            (None, None, None)
        };
        let count = r.word()?;
        let carry = if count == NONE {
            None
        } else {
            let (mut olds, mut news) = ([false; MAX_SLOTS], [false; MAX_SLOTS]);
            Some(r.list(count, MAX_SLOTS, 8, |r| {
                let (old, new) = (r.word()?, r.word()?);
                descriptor(new)?;
                if core::mem::replace(olds.get_mut(old).ok_or(BAD)?, true)
                    || core::mem::replace(&mut news[new], true)
                {
                    return Err(BAD);
                }
                Ok((old, new))
            })?)
        };
        let count = r.word()?;
        let midi = r.list(count, MAX_SLOTS, 28, |r| {
            let (track, slot, channel) = (r.word()? as u32, r.word()?, r.word()?);
            let module = descriptor(slot)?;
            let channel = match channel {
                NONE => None,
                0..16 => Some(channel as u8),
                _ => return Err(BAD),
            };
            let (kind, octaves) = (r.word()?, r.float()?);
            let (pitch, up) = match kind {
                0 => (None, 0.0),
                1 if octaves.is_finite() => (Some(octaves), 0.0),
                2 if octaves.is_finite() => (None, octaves),
                _ => return Err(BAD),
            };
            let wheel = match (r.word()?, r.float()?) {
                (NONE, _) => None,
                (param, amount)
                    if param < module.params.len() && (-1.0..=1.0).contains(&amount) =>
                {
                    Some((param, amount))
                }
                _ => return Err(BAD),
            };
            Ok(Route {
                track,
                slot,
                channel,
                pitch,
                up,
                wheel,
            })
        })?;
        if (1..midi.len()).any(|i| midi[..i].iter().any(|m| m.track == midi[i].track)) {
            return Err(BAD);
        }
        check_sequencers(&modules, &cables).map_err(|_| BAD)?;
        cables.extend(control_cables(&modules));
        check_control(&modules, &cables).map_err(|_| BAD)?;
        let count = r.word()?;
        if count != modules.len() {
            return Err(BAD);
        }
        let mut seen = [false; MAX_SLOTS];
        let order = r.list(count, MAX_SLOTS, 4, |r| {
            let slot = r.word()?;
            descriptor(slot)?;
            if core::mem::replace(&mut seen[slot], true) {
                return Err(BAD);
            }
            Ok(slot)
        })?;
        if !r.0.is_empty() {
            return Err(BAD);
        }
        Ok(PreparedPatch {
            patch: Self {
                tempo,
                meter,
                modules,
                cables,
                output,
                cue,
                record,
                input,
                carry,
                midi,
            },
            order,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_modules::MODULES;

    #[test]
    fn prepared_graph_keeps_values_and_rejects_truncation() {
        let json = include_str!("../../../../examples/acid-circuit.json");
        let patch = Patch::from_json(json, &confu_modules::MODULES).unwrap();
        let bytes = patch.to_prepared(&confu_modules::MODULES).unwrap();
        let decoded = Patch::from_prepared(&bytes, &confu_modules::MODULES).unwrap();
        assert_eq!(
            decoded.patch.to_prepared(&confu_modules::MODULES).unwrap(),
            bytes
        );
        assert_eq!(decoded.order, [0, 1]);
        for size in 0..bytes.len() {
            assert!(Patch::from_prepared(&bytes[..size], &confu_modules::MODULES).is_err());
        }
        let mut duplicate_order = bytes.clone();
        let end = duplicate_order.len();
        duplicate_order[end - 4..].copy_from_slice(&0_u32.to_le_bytes());
        assert!(Patch::from_prepared(&duplicate_order, &confu_modules::MODULES).is_err());
        let mut bad = bytes;
        bad[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Patch::from_prepared(&bad, &confu_modules::MODULES).is_err());
    }

    #[test]
    fn prepared_graph_keeps_midi_routes_and_rejects_bad_ones() {
        let json = r#"{"modules":[{"slot":0,"type":"confu.drums"},{"slot":2,"type":"confu.poly"}],
            "meter":[[2,3,4],[1,15,8]],
            "midi":[{"track":4000000000,"slot":0,"channel":10,"pitch":0.25},{"track":3,"slot":2},
                {"track":4,"slot":0,"up":2},
                {"track":6,"slot":2,"wheel":{"param":"osc_lfo","amount":0.5}}]}"#;
        let patch = Patch::from_json(json, &confu_modules::MODULES).unwrap();
        let route = |track, slot, channel, pitch| Route {
            track,
            slot,
            channel,
            pitch,
            up: 0.0,
            wheel: None,
        };
        let osc_lfo = confu_modules::poly::DESCRIPTOR.param_index("osc_lfo");
        let turning = |param, amount| Route {
            wheel: Some((param, amount)),
            ..route(6, 2, None, None)
        };
        let kit = |up| Route {
            up,
            ..route(4, 0, None, None)
        };
        assert_eq!(
            patch.midi,
            [
                route(4_000_000_000, 0, Some(9), Some(0.25)),
                route(3, 2, None, None),
                kit(2.0),
                turning(osc_lfo.unwrap(), 0.5),
            ]
        );
        let decoded = Patch::from_prepared(
            &patch.to_prepared(&confu_modules::MODULES).unwrap(),
            &confu_modules::MODULES,
        )
        .unwrap();
        assert_eq!(decoded.patch.midi, patch.midi);
        assert_ne!(patch.meter, Meter::default());
        assert_eq!(decoded.patch.meter, patch.meter);
        for bad in [
            route(5, 1, None, None),
            route(5, 0, Some(16), None),
            route(5, 0, None, Some(f32::NAN)),
            route(3, 0, None, None),
            Route {
                track: 5,
                ..kit(f32::INFINITY)
            },
            Route {
                track: 5,
                ..turning(usize::from(u16::MAX), 0.5)
            },
            Route {
                track: 5,
                ..turning(0, 1.5)
            },
        ] {
            let mut p = patch.clone();
            p.midi.push(bad);
            let bytes = p.to_prepared(&confu_modules::MODULES).unwrap();
            assert!(
                Patch::from_prepared(&bytes, &confu_modules::MODULES).is_err(),
                "{bad:?}"
            );
        }
    }

    /// C11: lanes follow the sequencer that sends their slot events, one
    /// lane per pattern, in steps; a patch that cannot place them is
    /// refused in both forms.
    #[test]
    fn pattern_c11_prepared_graph_keeps_lanes_and_rejects_bad_ones() {
        let json = |seq: &str, lanes: &str, cables: &str| {
            format!(
                r#"{{"modules":[{{"slot":0,"type":"confu.seq"}},{{"slot":1,"type":"confu.synth",
                "modulation":[{{"param":"cutoff"{seq}{lanes}}}]}}],"cables":[{cables}]}}"#
            )
        };
        let cable = r#"{"from":[0,"events"],"to":[1,"events"]}"#;
        let lanes = r#","lanes":[{"pattern":0,"points":[[0,0.1,0],[8,0.9,0.5]]},
            {"pattern":200,"every":4,"points":[[3.5,0.4,0]]}]"#;
        let patch = Patch::from_json(&json(r#","seq":0"#, lanes, cable), &MODULES).unwrap();
        let spec = &patch.modules[1].modulation[0];
        assert_eq!(spec.seq, Some(0));
        assert_eq!(
            spec.lanes.iter().map(|l| l.pattern).collect::<Vec<_>>(),
            [0, 200]
        );
        assert_eq!(spec.lanes[1].points[0].at, 3.5);
        assert_eq!([0, 1].map(|n| spec.lanes[n].every), [None, Some(4)]);
        let decoded = Patch::from_prepared(&patch.to_prepared(&MODULES).unwrap(), &MODULES)
            .unwrap()
            .patch;
        assert_eq!(decoded.modules[1].modulation, patch.modules[1].modulation);

        // Sections' lanes come first, whatever their numbers, and a shared
        // lane says so.
        let mixed = r#","lanes":[{"section":200,"points":[[0,0.1,0]]},
            {"pattern":3,"shared":true,"seq":0,"points":[[0,0.4,0]]}]"#;
        let mixed = Patch::from_json(&json(r#","seq":0"#, mixed, cable), &MODULES).unwrap();
        let spec = &mixed.modules[1].modulation;
        let places = spec[0].lanes.iter().map(|l| (l.over, l.pattern, l.seq));
        assert_eq!(
            places.collect::<Vec<_>>(),
            [(Over::Section, 200, None), (Over::Shared, 3, Some(0))]
        );
        let decoded = Patch::from_prepared(&mixed.to_prepared(&MODULES).unwrap(), &MODULES);
        assert_eq!(&decoded.unwrap().patch.modules[1].modulation, spec);

        let refused = [
            // No sequencer to place them, one that sends no events, or the
            // slot itself.
            json("", lanes, cable),
            json(r#","seq":0"#, lanes, ""),
            json(r#","seq":1"#, lanes, cable),
            json(r#","seq":9"#, lanes, cable),
            // A pattern twice, out of order, or past the bank's indices.
            json(
                r#","seq":0"#,
                r#","lanes":[{"pattern":3,"points":[[0,0,0]]},{"pattern":3,"points":[[0,0,0]]}]"#,
                cable,
            ),
            json(
                r#","seq":0"#,
                r#","lanes":[{"pattern":3,"points":[[0,0,0]]},{"pattern":2,"points":[[0,0,0]]}]"#,
                cable,
            ),
            json(
                r#","seq":0"#,
                r#","lanes":[{"pattern":256,"points":[[0,0,0]]}]"#,
                cable,
            ),
            json(
                r#","seq":0"#,
                r#","lanes":[{"pattern":1.5,"points":[[0,0,0]]}]"#,
                cable,
            ),
            // Two owners, a section after a pattern, and one twice.
            json(
                r#","seq":0"#,
                r#","lanes":[{"section":0,"pattern":0,"points":[[0,0,0]]}]"#,
                cable,
            ),
            json(
                r#","seq":0"#,
                r#","lanes":[{"section":0,"shared":true,"points":[[0,0,0]]}]"#,
                cable,
            ),
            json(
                r#","seq":0"#,
                r#","lanes":[{"pattern":0,"points":[[0,0,0]]},{"section":0,"points":[[0,0,0]]}]"#,
                cable,
            ),
            json(
                r#","seq":0"#,
                r#","lanes":[{"section":1,"points":[[0,0,0]]},{"section":1,"points":[[0,0,0]]}]"#,
                cable,
            ),
            // The shape before lanes were per pattern, and unknown keys.
            json(
                r#","seq":0"#,
                r#","lane":{"span":3840,"points":[[0,0,0]]}"#,
                cable,
            ),
            json(
                r#","seq":0"#,
                r#","lanes":[{"pattern":0,"span":16,"points":[[0,0,0]]}]"#,
                cable,
            ),
        ];
        for json in refused {
            assert!(Patch::from_json(&json, &MODULES).is_err(), "{json}");
        }

        let prepared_refuses = |edit: &dyn Fn(&mut Patch)| {
            let mut p = patch.clone();
            edit(&mut p);
            let bytes = p.to_prepared(&MODULES).unwrap();
            Patch::from_prepared(&bytes, &MODULES).is_err()
        };
        assert!(prepared_refuses(&|p| p.cables.clear()));
        assert!(prepared_refuses(&|p| p.modules[1].modulation[0].seq = None));
        assert!(prepared_refuses(
            &|p| p.modules[1].modulation[0].seq = Some(1)
        ));
        assert!(prepared_refuses(&|p| p.modules[1].modulation[0]
            .lanes
            .swap(0, 1)));
        assert!(prepared_refuses(&|p| {
            p.modules[1].modulation[0].lanes[0].points[1].at = f64::NAN;
        }));
    }

    #[test]
    fn pattern_a5_prepared_sources_and_note_cables_are_checked_as_parsed_ones() {
        let json = r#"{"modules": [
            {"slot": 0, "type": "confu.osc", "modulation": [{"param": "level",
                "sources": [{"from": [1, "out"], "amount": -0.5}]}]},
            {"slot": 1, "type": "confu.lfo"}, {"slot": 2, "type": "confu.lfo"}],
          "cables": [{"from": [0, "notes"], "to": [1, "notes"]}], "output": [0, "out"]}"#;
        let patch = Patch::from_json(json, &MODULES).unwrap();
        let bytes = patch.to_prepared(&MODULES).unwrap();
        let decoded = Patch::from_prepared(&bytes, &MODULES).unwrap();
        assert_eq!(decoded.order, [1, 0, 2]);
        assert_eq!(decoded.patch.cables, patch.cables);
        assert_eq!(
            decoded.patch.modules[0].modulation,
            patch.modules[0].modulation
        );
        let refuses = |change: &dyn Fn(&mut Patch)| {
            let mut patch = patch.clone();
            change(&mut patch);
            Patch::from_prepared(&patch.to_prepared(&MODULES).unwrap(), &MODULES).is_err()
        };
        assert!(!refuses(&|_| ()));
        type Edit = fn(&mut Source);
        let edits: [Edit; 4] = [
            |s| s.port = 1,
            |s| s.slot = 0,
            |s| s.slot = 9,
            |s| s.amount = 1.5,
        ];
        for edit in edits {
            assert!(refuses(&|p| edit(
                &mut p.modules[0].modulation[0].sources[0]
            )));
        }
        // The slot that plays the notes modulates the one that hears them.
        assert!(refuses(&|p| {
            p.modules[1].modulation = vec![Modulation {
                sources: vec![Source {
                    slot: 2,
                    port: 0,
                    amount: 1.0,
                }],
                ..p.modules[0].modulation[0].clone()
            }];
            p.modules[2].modulation = vec![Modulation {
                sources: vec![Source {
                    slot: 1,
                    port: 0,
                    amount: 1.0,
                }],
                ..p.modules[0].modulation[0].clone()
            }];
        }));
    }

    /// A lane's own sequencer sends its slot nothing, renders first all the
    /// same, and is no other thing than a sequencer, in both forms.
    #[test]
    fn perform_record_held_effects_a_lane_names_any_sequencer() {
        let json = |seq: &str| {
            format!(
                r#"{{"modules":[{{"slot":0,"type":"confu.osc","modulation":[{{"param":"level",
                "lanes":[{{"pattern":7,"points":[[0,0,0]]{seq}}}]}}]}},
                {{"slot":1,"type":"confu.seq"}},{{"slot":2,"type":"confu.osc"}}],"cables":[]}}"#
            )
        };
        let patch = Patch::from_json(&json(r#","seq":1"#), &MODULES).unwrap();
        let bytes = patch.to_prepared(&MODULES).unwrap();
        let decoded = Patch::from_prepared(&bytes, &MODULES).unwrap();
        assert_eq!(decoded.order, [1, 0, 2]);
        let modulation = &decoded.patch.modules[0].modulation;
        assert_eq!(modulation, &patch.modules[0].modulation);
        assert_eq!(modulation[0].lanes[0].seq, Some(1));
        assert_eq!(modulation[0].lanes[0].pattern, 7);
        for seq in ["", r#","seq":0"#, r#","seq":2"#, r#","seq":9"#] {
            assert!(Patch::from_json(&json(seq), &MODULES).is_err(), "{seq}");
        }
        for seq in [None, Some(0), Some(2), Some(9)] {
            let mut patch = patch.clone();
            patch.modules[0].modulation[0].lanes[0].seq = seq;
            let bytes = patch.to_prepared(&MODULES).unwrap();
            assert!(Patch::from_prepared(&bytes, &MODULES).is_err(), "{seq:?}");
        }
    }
}
