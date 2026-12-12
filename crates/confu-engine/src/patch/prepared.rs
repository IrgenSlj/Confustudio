//! Runtime-only graph wire format. The producer and consumer use the same
//! engine build, so registry indices refer to the same module descriptors.
//! All words are little endian. Persisted patches continue to use JSON.

use super::*;

const MAGIC: &[u8; 4] = b"CFP1";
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
        let mut w = Writer(MAGIC.to_vec());
        w.double(self.tempo);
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
                w.word(usize::from(modulation.lane.is_some()))?;
                if let Some(lane) = &modulation.lane {
                    w.double(lane.span);
                    w.points(&lane.points)?;
                }
                w.word(modulation.lfos.len())?;
                for lfo in &modulation.lfos {
                    w.double(lfo.period);
                    w.float(lfo.depth);
                    w.double(lfo.phase);
                    w.word(match lfo.retrigger {
                        Retrigger::Free => 0,
                        Retrigger::Bar => 1,
                        Retrigger::Note => 2,
                    })?;
                    w.points(&lfo.shape)?;
                }
            }
        }
        w.word(self.cables.len())?;
        for &cable in &self.cables {
            let (src, dst, out, input) = match cable {
                Cable::Audio { from, to } => (from.0, to.0, from.1, to.1),
                Cable::Events { from, to } => (from, to, NONE, NONE),
            };
            for field in [src, dst, out, input] {
                w.word(field)?;
            }
        }
        w.word(self.output.map_or(NONE, |out| out.slot))?;
        if let Some(out) = self.output {
            w.word(out.left)?;
            w.word(out.right)?;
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
            w.word(usize::from(route.pitch.is_some()))?;
            w.float(route.pitch.unwrap_or(0.0));
        }
        let mut occupied = [false; MAX_SLOTS];
        let mut span = 0;
        for m in &self.modules {
            *occupied.get_mut(m.slot).ok_or(BAD)? = true;
            span = span.max(m.slot + 1);
        }
        let order = crate::execution_order(span, &self.cables, |slot| {
            occupied.get(slot).copied().unwrap_or(false)
        });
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
        let mut r = Reader(
            bytes
                .strip_prefix(MAGIC)
                .ok_or("unsupported prepared graph version")?,
        );
        let tempo = r.double()?;
        if !(TEMPO_RANGE.0..=TEMPO_RANGE.1).contains(&tempo) {
            return Err(BAD);
        }
        let count = r.word()?;
        let mut descriptors = [None; MAX_SLOTS];
        let modules = r.list(count, MAX_SLOTS, 20, |r| {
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
                let lane = match r.word()? {
                    0 => None,
                    1 => Some(Lane {
                        span: r.double()?,
                        points: r.points()?,
                    }),
                    _ => return Err(BAD),
                };
                let len = r.word()?;
                let lfos = r.list(len, MAX_LFOS, 28, |r| {
                    let period = r.double()?;
                    let depth = r.float()?;
                    let phase = r.double()?;
                    let retrigger = match r.word()? {
                        0 => Retrigger::Free,
                        1 => Retrigger::Bar,
                        2 => Retrigger::Note,
                        _ => return Err(BAD),
                    };
                    Ok(Lfo {
                        period,
                        depth,
                        phase,
                        retrigger,
                        shape: r.points()?,
                    })
                })?;
                let spec = Modulation { param, lane, lfos };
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
            })
        })?;

        let descriptor = |slot: usize| descriptors.get(slot).copied().flatten().ok_or(BAD);
        let count = r.word()?;
        let cables = r.list(count, usize::MAX, 16, |r| {
            let (src, dst, out, input) = (r.word()?, r.word()?, r.word()?, r.word()?);
            let (source, destination) = (descriptor(src)?, descriptor(dst)?);
            if out == NONE && input == NONE {
                Ok(Cable::Events { from: src, to: dst })
            } else if out < source.outputs.len() && input < destination.inputs.len() {
                Ok(Cable::Audio {
                    from: (src, out),
                    to: (dst, input),
                })
            } else {
                Err(BAD)
            }
        })?;
        let slot = r.word()?;
        let output = if slot == NONE {
            None
        } else {
            let (left, right) = (r.word()?, r.word()?);
            let count = descriptor(slot)?.outputs.len();
            if left >= count || right >= count {
                return Err(BAD);
            }
            Some(PatchOutput { slot, left, right })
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
        let midi = r.list(count, MAX_SLOTS, 20, |r| {
            let (track, slot, channel) = (r.word()? as u32, r.word()?, r.word()?);
            descriptor(slot)?;
            let channel = match channel {
                NONE => None,
                0..16 => Some(channel as u8),
                _ => return Err(BAD),
            };
            let (fixed, pitch) = (r.word()?, r.float()?);
            let pitch = match fixed {
                0 => None,
                1 if pitch.is_finite() => Some(pitch),
                _ => return Err(BAD),
            };
            Ok(Route {
                track,
                slot,
                channel,
                pitch,
            })
        })?;
        if (1..midi.len()).any(|i| midi[..i].iter().any(|m| m.track == midi[i].track)) {
            return Err(BAD);
        }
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
                modules,
                cables,
                output,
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
            "midi":[{"track":4000000000,"slot":0,"channel":10,"pitch":0.25},{"track":3,"slot":2}]}"#;
        let patch = Patch::from_json(json, &confu_modules::MODULES).unwrap();
        let route = |track, slot, channel, pitch| Route {
            track,
            slot,
            channel,
            pitch,
        };
        assert_eq!(
            patch.midi,
            [
                route(4_000_000_000, 0, Some(9), Some(0.25)),
                route(3, 2, None, None)
            ]
        );
        let decoded = Patch::from_prepared(
            &patch.to_prepared(&confu_modules::MODULES).unwrap(),
            &confu_modules::MODULES,
        )
        .unwrap();
        assert_eq!(decoded.patch.midi, patch.midi);
        for bad in [
            route(5, 1, None, None),
            route(5, 0, Some(16), None),
            route(5, 0, None, Some(f32::NAN)),
            route(3, 0, None, None),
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
}
