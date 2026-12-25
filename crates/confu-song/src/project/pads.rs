//! A kit track's step, pad by pad: its notes name pads, and one is put on
//! it or taken off while the others stay.

use alloc::{format, string::String, vec::Vec};

use confu_json::few::{sort_few, sort_few_by};

use super::{CHORD_SPAN, Hit, MAX_CHORD, MAX_HITS, Step};

/// How long a pad put among played hits sounds, in steps: a kit's gate.
const LENGTH: f64 = 0.5;

impl Step {
    /// The pads the step plays, in order, each once.
    pub fn pads(&self) -> Vec<i32> {
        let own = self.note.unwrap_or(0);
        let mut pads: Vec<i32> = if self.hits.is_empty() {
            (core::iter::once(0).chain(self.chord.iter().copied())).collect()
        } else {
            self.hits.iter().map(|hit| hit.note).collect()
        };
        pads.iter_mut().for_each(|pad| *pad += own);
        sort_few(&mut pads);
        pads.dedup();
        pads
    }

    /// The step with `pad` on it too, at its own strength.
    ///
    /// # Errors
    /// The step is full.
    pub fn with_pad(mut self, pad: i32) -> Result<Self, String> {
        let mut pads = self.pads();
        let Err(at) = pads.binary_search(&pad) else {
            return Ok(self);
        };
        if self.hits.is_empty() {
            pads.insert(at, pad);
            return Ok(self.playing(&pads));
        }
        if self.hits.len() >= MAX_HITS {
            return Err(format!("a step keeps at most {MAX_HITS} hits"));
        }
        self.hits.push(hit(pad - self.note.unwrap_or(0)));
        sort_few_by(&mut self.hits, Hit::after);
        Ok(self)
    }

    /// The step without `pad`; none when it played nothing else.
    pub fn without_pad(mut self, pad: i32) -> Option<Self> {
        if self.hits.is_empty() {
            let mut pads = self.pads();
            pads.retain(|&p| p != pad);
            return (!pads.is_empty()).then(|| self.playing(&pads));
        }
        let own = self.note.unwrap_or(0);
        self.hits.retain(|hit| own + hit.note != pad);
        (!self.hits.is_empty()).then_some(self)
    }

    /// The step on `pads`, some in order: its own leads while it is one of
    /// them, else the first. Pads that a chord cannot hold, too many or too
    /// far apart, become hits, which neither repeat nor have one gate.
    fn playing(mut self, pads: &[i32]) -> Self {
        let own = self.note.unwrap_or(0);
        let lead = if pads.contains(&own) { own } else { pads[0] };
        let others = pads.iter().map(|pad| pad - lead).filter(|&by| by != 0);
        let chord: Vec<i32> = others.collect();
        self.note = Some(lead);
        if chord.len() <= MAX_CHORD && chord.iter().all(|by| by.abs() <= CHORD_SPAN) {
            self.chord = chord;
        } else {
            (self.chord, self.ratchet, self.length) = (Vec::new(), 1, None);
            self.hits = pads.iter().map(|pad| hit(pad - lead)).collect();
        }
        self
    }
}

/// A pad `note` from its step's own, on the step.
fn hit(note: i32) -> Hit {
    Hit {
        time: 0.0,
        note,
        velocity: 1.0,
        length: LENGTH,
    }
}
