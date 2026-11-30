// The song: what the user edits. Compiles to the engine's EnginePatch.
// Runtime state (play state, playhead, meters) never lives here.

export const STEPS = 16;

/** Fixed slot layout of the prototype's patch. */
export const Slot = {
  drumSeqs: [0, 1, 2, 3, 4],
  bassSeq: 5,
  leadSeq: 6,
  drums: 7,
  bass: 8,
  lead: 9,
  mixer: 10,
  delay: 11,
  reverb: 12,
  master: 13,
} as const;

export interface DrumRow {
  name: string;
  /** Semitone above C4 that selects the drum voice. */
  note: number;
  /** Velocity per step; 0 is off. */
  steps: number[];
}

export interface MelodicTrack {
  /** Pitch of the lowest row, in octaves relative to C4. */
  root: number;
  /** Semitones above the root for each row, low to high. */
  rows: number[];
  /** Row index per step, or null for a rest. */
  steps: (number | null)[];
  /** Gate length in steps. */
  gate: number;
}

export interface Song {
  version: 1;
  tempo: number;
  swing: number;
  drums: DrumRow[];
  bass: MelodicTrack;
  lead: MelodicTrack;
  /** Param overrides per slot, by param id. */
  params: Record<number, Record<string, number>>;
}

const MINOR = [0, 2, 3, 5, 7, 8, 10, 12];
const A1 = -2.25;
const A4 = 0.75;

const pattern = (on: number[], vel = 0.85): number[] =>
  Array.from({ length: STEPS }, (_, i) => (on.includes(i) ? vel : 0));

export function defaultSong(): Song {
  const hats = Array.from({ length: STEPS }, (_, i) => (i === 10 ? 0 : i % 2 === 0 ? 0.8 : 0.45));
  return {
    version: 1,
    tempo: 122,
    swing: 0.2,
    drums: [
      { name: 'Kick', note: 0, steps: pattern([0, 4, 8, 12], 1) },
      { name: 'Snare', note: 1, steps: pattern([4, 12], 0.9) },
      { name: 'Clap', note: 4, steps: pattern([12], 0.7) },
      { name: 'Hat', note: 2, steps: hats },
      { name: 'Open', note: 3, steps: pattern([10], 0.7) },
    ],
    bass: {
      root: A1,
      rows: MINOR,
      steps: [0, null, null, 0, null, null, 7, null, 2, null, 0, 6, null, null, 4, null],
      gate: 0.6,
    },
    lead: {
      root: A4,
      rows: MINOR,
      steps: [0, null, null, 4, null, null, 2, null, 6, null, 0, null, null, 2, 4, null],
      gate: 0.4,
    },
    params: {
      [Slot.bass]: { waveform: 0, detune: 0.05, cutoff: 260, resonance: 0.45, env_amount: 3.5, filter_decay: 180, attack: 1, decay: 250, sustain: 0.4, release: 80, level: 1 },
      [Slot.lead]: { waveform: 1, pulse_width: 0.35, cutoff: 1400, resonance: 0.3, env_amount: 2.5, filter_decay: 220, attack: 2, decay: 220, sustain: 0.2, release: 300, level: 0.5 },
      [Slot.mixer]: { ch1_send_b: 0.08, ch3_gain: -5, ch3_pan: 0.2, ch3_send_a: 0.35, ch3_send_b: 0.3 },
      [Slot.delay]: { time: 2, feedback: 0.4 },
      [Slot.reverb]: { size: 0.7, decay: 2.5 },
      [Slot.master]: { gain: 3 },
    },
  };
}

/** Sequencer step record: [pitch, velocity, probability, micro, length]. */
export function drumStep(row: DrumRow, i: number): number[] {
  return [row.note / 12, row.steps[i] ?? 0, 1, 0, 0.5];
}

export function melodicPitch(track: MelodicTrack, row: number): number {
  return track.root + (track.rows[row] ?? 0) / 12;
}

export function melodicStep(track: MelodicTrack, i: number): number[] {
  const row = track.steps[i];
  return row === null || row === undefined
    ? [track.root, 0, 1, 0, track.gate]
    : [melodicPitch(track, row), 0.85, 1, 0, track.gate];
}

const seq = (slot: number, swing: number, data: number[][]) => ({
  slot,
  type: 'confu.seq',
  params: { swing },
  data,
});

const steps = (record: (i: number) => number[]) =>
  Array.from({ length: STEPS }, (_, i) => [i, ...record(i)]);

export function compile(song: Song): object {
  const module = (slot: number, type: string) => ({ slot, type, params: song.params[slot] ?? {} });
  const cable = (from: [number, string], to: [number, string]) => ({ from, to });
  return {
    tempo: song.tempo,
    modules: [
      ...song.drums.map((row, k) => seq(Slot.drumSeqs[k] ?? 0, song.swing, steps((i) => drumStep(row, i)))),
      seq(Slot.bassSeq, song.swing, steps((i) => melodicStep(song.bass, i))),
      seq(Slot.leadSeq, song.swing, steps((i) => melodicStep(song.lead, i))),
      module(Slot.drums, 'confu.drums'),
      module(Slot.bass, 'confu.synth'),
      module(Slot.lead, 'confu.synth'),
      module(Slot.mixer, 'confu.mixer'),
      module(Slot.delay, 'confu.delay'),
      module(Slot.reverb, 'confu.reverb'),
      module(Slot.master, 'confu.master'),
    ],
    cables: [
      ...Slot.drumSeqs.map((s) => cable([s, 'events'], [Slot.drums, 'events'])),
      cable([Slot.bassSeq, 'events'], [Slot.bass, 'events']),
      cable([Slot.leadSeq, 'events'], [Slot.lead, 'events']),
      cable([Slot.drums, 'out'], [Slot.mixer, 'ch1']),
      cable([Slot.bass, 'out'], [Slot.mixer, 'ch2']),
      cable([Slot.lead, 'out'], [Slot.mixer, 'ch3']),
      cable([Slot.mixer, 'l'], [Slot.master, 'l']),
      cable([Slot.mixer, 'r'], [Slot.master, 'r']),
      cable([Slot.mixer, 'send_a'], [Slot.delay, 'in']),
      cable([Slot.mixer, 'send_b'], [Slot.reverb, 'in']),
      cable([Slot.delay, 'l'], [Slot.master, 'return_a_l']),
      cable([Slot.delay, 'r'], [Slot.master, 'return_a_r']),
      cable([Slot.reverb, 'l'], [Slot.master, 'return_b_l']),
      cable([Slot.reverb, 'r'], [Slot.master, 'return_b_r']),
    ],
    output: [Slot.master, 'l', 'r'],
  };
}

const KEY = 'confu.song.v1';

/** The saved song, or null. Storage can be unavailable (private mode). */
export function loadSong(): Song | null {
  try {
    const text = localStorage.getItem(KEY);
    const song = text ? (JSON.parse(text) as Song) : null;
    return song?.version === 1 ? song : null;
  } catch {
    return null;
  }
}

export function saveSong(song: Song): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(song));
  } catch {
    // Saving is a convenience; the session continues without it.
  }
}
