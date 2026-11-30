// The song: what the user edits. Compiles to the engine's EnginePatch.
// Runtime state (play state, playhead, meters) never lives here.

import { descriptor, fromNormalized, toNormalized } from './params';

export const STEPS = 16;
export const PATTERNS = 16;
/** Steps reserved per pattern in the engine sequencer. */
const SEQ_STEPS = 64;
/** Sequencer param indices (see crates/confu-modules/src/seq.rs). */
export const SeqParam = { swing: 2, pattern: 5, fill: 6, song: 7, mute: 8 } as const;
export const MAX_LOCKS = 4;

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
  punch: 14,
} as const;

/** Trig conditions, with the engine's codes. */
export const CONDITIONS: { code: number; label: string }[] = [
  { code: 0, label: 'always' },
  { code: 3, label: 'first' },
  { code: 4, label: 'not first' },
  { code: 1, label: 'fill' },
  { code: 2, label: 'not fill' },
  ...[2, 3, 4, 8].flatMap((b) =>
    Array.from({ length: b }, (_, a) => ({ code: 10 * b + a + 1, label: `${a + 1} of ${b}` })),
  ),
];

export interface Step {
  velocity: number;
  /** Melodic tracks: row index into the track's scale. */
  row?: number;
  chance: number;
  condition: number;
  ratchet: number;
  /** Fraction of a step, -0.5..0.5. */
  micro: number;
  /** Param id of the track's instrument → value, held for this trig. */
  locks: Record<string, number>;
}

interface TrackBase {
  name: string;
  seqSlot: number;
  /** The instrument the track plays (and its locks address). */
  target: number;
  targetType: string;
  /** `patterns[p][i]`: step `i` of pattern `p`, or null. */
  patterns: (Step | null)[][];
}

export interface DrumTrack extends TrackBase {
  kind: 'drum';
  /** Semitone above C4 that selects the drum voice. */
  note: number;
}

export interface MelodicTrack extends TrackBase {
  kind: 'melodic';
  /** Pitch of the lowest row, in octaves relative to C4. */
  root: number;
  /** Semitones above the root for each row, low to high. */
  rows: number[];
  /** Gate length in steps. */
  gate: number;
}

export type Track = DrumTrack | MelodicTrack;

export interface ArrangementRow {
  pattern: number;
  bars: number;
}

/** Param values for some params of the fixed modules (slot → id → value). */
export interface Scene {
  params: Record<number, Record<string, number>>;
}

export const SCENES = 8;

export interface Song {
  version: 4;
  tempo: number;
  swing: number;
  tracks: Track[];
  /** Song mode: patterns in order, each for some bars; loops. */
  arrangement: ArrangementRow[];
  /** Param overrides per slot, by param id. */
  params: Record<number, Record<string, number>>;
  /** Exactly SCENES scenes; morph between two with one control. */
  scenes: Scene[];
}

const emptyScenes = (): Scene[] => Array.from({ length: SCENES }, () => ({ params: {} }));

/** Module type of a fixed slot (mirrors confu-doc's layout). */
export function slotType(slot: number): string | null {
  const fixed: Record<number, string> = {
    [Slot.drums]: 'confu.drums',
    [Slot.bass]: 'confu.synth',
    [Slot.lead]: 'confu.synth',
    [Slot.mixer]: 'confu.mixer',
    [Slot.delay]: 'confu.delay',
    [Slot.reverb]: 'confu.reverb',
    [Slot.master]: 'confu.master',
    [Slot.punch]: 'confu.punch',
  };
  return fixed[slot] ?? null;
}

/**
 * Param values at morph position `x` (0 = scene `a`, 1 = scene `b`), along
 * each param's curve. Mirrors confu-doc's `morph` (checked by doc.test.ts).
 */
export function morph(song: Song, a: number, b: number, x: number): { slot: number; index: number; value: number }[] {
  const t = Math.min(1, Math.max(0, x));
  const pa = song.scenes[a]?.params ?? {};
  const pb = song.scenes[b]?.params ?? {};
  const keys = new Set<string>();
  for (const m of [pa, pb]) for (const [slot, ids] of Object.entries(m)) for (const id of Object.keys(ids)) keys.add(`${slot}:${id}`);
  const out: { slot: number; index: number; value: number }[] = [];
  for (const key of keys) {
    const [s, id] = key.split(':') as [string, string];
    const slot = Number(s);
    const type = slotType(slot);
    if (!type) continue;
    const params = descriptor(type).params;
    const index = params.findIndex((p) => p.id === id);
    const p = params[index];
    if (!p) continue;
    const base = song.params[slot]?.[id] ?? p.default;
    const na = toNormalized(p, pa[slot]?.[id] ?? base);
    const nb = toNormalized(p, pb[slot]?.[id] ?? base);
    out.push({ slot, index, value: fromNormalized(p, na + (nb - na) * t) });
  }
  return out.sort((u, v) => u.slot - v.slot || u.index - v.index);
}

const MINOR = [0, 2, 3, 5, 7, 8, 10, 12];

export function newStep(velocity = 0.85, row?: number): Step {
  const s: Step = { velocity, chance: 1, condition: 0, ratchet: 1, micro: 0, locks: {} };
  if (row !== undefined) s.row = row;
  return s;
}

const emptyPatterns = (): (Step | null)[][] =>
  Array.from({ length: PATTERNS }, () => Array.from({ length: STEPS }, () => null));

function drum(name: string, note: number, k: number, hits: number[] | ((i: number) => number)): DrumTrack {
  const patterns = emptyPatterns();
  for (let i = 0; i < STEPS; i++) {
    const v = typeof hits === 'function' ? hits(i) : hits.includes(i) ? 0.85 : 0;
    if (v > 0) patterns[0]![i] = newStep(v);
  }
  return { kind: 'drum', name, note, seqSlot: Slot.drumSeqs[k] ?? 0, target: Slot.drums, targetType: 'confu.drums', patterns };
}

function melodic(name: string, seqSlot: number, target: number, root: number, gate: number, rows: (number | null)[]): MelodicTrack {
  const patterns = emptyPatterns();
  rows.forEach((r, i) => {
    if (r !== null) patterns[0]![i] = newStep(0.85, r);
  });
  return { kind: 'melodic', name, seqSlot, target, targetType: 'confu.synth', root, rows: MINOR, gate, patterns };
}

export function defaultSong(): Song {
  const kick = drum('Kick', 0, 0, [0, 4, 8, 12]);
  // A taste of the sequencer: a ratchet into the downbeat on the last step,
  // played on every second loop.
  kick.patterns[0]![15] = { ...newStep(0.6), ratchet: 3, condition: 22 };
  const hat = drum('Hat', 2, 3, (i) => (i === 10 ? 0 : i % 2 === 0 ? 0.8 : 0.45));
  for (const i of [1, 5, 9, 13]) hat.patterns[0]![i]!.chance = 0.75;
  return {
    version: 4,
    tempo: 122,
    swing: 0.2,
    arrangement: [],
    tracks: [
      kick,
      drum('Snare', 1, 1, [4, 12]),
      drum('Clap', 4, 2, [12]),
      hat,
      drum('Open', 3, 4, [10]),
      melodic('Bass', Slot.bassSeq, Slot.bass, -2.25, 0.6, [0, null, null, 0, null, null, 7, null, 2, null, 0, 6, null, null, 4, null]),
      melodic('Lead', Slot.leadSeq, Slot.lead, 0.75, 0.4, [0, null, null, 4, null, null, 2, null, 6, null, 0, null, null, 2, 4, null]),
    ],
    params: {
      [Slot.bass]: { waveform: 0, detune: 0.05, cutoff: 260, resonance: 0.45, env_amount: 3.5, filter_decay: 180, attack: 1, decay: 250, sustain: 0.4, release: 80, level: 1 },
      [Slot.lead]: { waveform: 1, pulse_width: 0.35, cutoff: 1400, resonance: 0.3, env_amount: 2.5, filter_decay: 220, attack: 2, decay: 220, sustain: 0.2, release: 300, level: 0.5 },
      [Slot.mixer]: { ch1_send_b: 0.08, ch3_gain: -5, ch3_pan: 0.2, ch3_send_a: 0.35, ch3_send_b: 0.3 },
      [Slot.delay]: { time: 2, feedback: 0.4 },
      [Slot.reverb]: { size: 0.7, decay: 2.5 },
      [Slot.master]: { gain: 3 },
    },
    scenes: emptyScenes(),
  };
}

export function pitchOf(track: MelodicTrack, row: number): number {
  return track.root + (track.rows[row] ?? 0) / 12;
}

/** The engine's 15-value step record (see seq.rs). */
export function encodeStep(track: Track, step: Step | null): number[] {
  if (!step) return [0, 0];
  const pitch = track.kind === 'drum' ? track.note / 12 : pitchOf(track, step.row ?? 0);
  const length = track.kind === 'drum' ? 0.5 : track.gate;
  const params = descriptor(track.targetType).params;
  const locks = Object.entries(step.locks)
    .map(([id, v]) => [params.findIndex((p) => p.id === id), v] as const)
    .filter(([i]) => i >= 0)
    .slice(0, MAX_LOCKS);
  const lockFields = Array.from({ length: MAX_LOCKS }, (_, k) => locks[k] ?? ([-1, 0] as const)).flat();
  return [pitch, step.velocity, step.chance, step.micro, length, step.condition, step.ratchet, ...lockFields];
}

/** Sequencer data offset of arrangement row `r` (see seq.rs SONG_BASE). */
export const songRowOffset = (r: number): number => PATTERNS * SEQ_STEPS + r;
export const SONG_ROWS = 64;

/** Sequencer data offset of a step. */
export const stepOffset = (pattern: number, i: number): number => pattern * SEQ_STEPS + i;

export function compile(song: Song): object {
  const module = (slot: number, type: string) => ({ slot, type, params: song.params[slot] ?? {} });
  const cable = (from: [number, string], to: [number, string]) => ({ from, to });
  const seqs = song.tracks.map((t) => ({
    slot: t.seqSlot,
    type: 'confu.seq',
    params: { swing: song.swing },
    data: [
      ...t.patterns.flatMap((steps, p) => steps.flatMap((s, i) => (s ? [[stepOffset(p, i), ...encodeStep(t, s)]] : []))),
      ...song.arrangement.slice(0, SONG_ROWS).map((row, r) => [songRowOffset(r), row.pattern, row.bars]),
    ],
  }));
  return {
    tempo: song.tempo,
    modules: [
      ...seqs,
      module(Slot.drums, 'confu.drums'),
      module(Slot.bass, 'confu.synth'),
      module(Slot.lead, 'confu.synth'),
      module(Slot.mixer, 'confu.mixer'),
      module(Slot.delay, 'confu.delay'),
      module(Slot.reverb, 'confu.reverb'),
      module(Slot.master, 'confu.master'),
      module(Slot.punch, 'confu.punch'),
    ],
    cables: [
      ...song.tracks.map((t) => cable([t.seqSlot, 'events'], [t.target, 'events'])),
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
      cable([Slot.master, 'l'], [Slot.punch, 'l']),
      cable([Slot.master, 'r'], [Slot.punch, 'r']),
    ],
    output: [Slot.punch, 'l', 'r'],
  };
}

// ---------------------------------------------------------------- versions

const KEY_V1 = 'confu.song.v1';
const KEY_V2 = 'confu.song.v2';

interface SongV1 {
  version: 1;
  tempo: number;
  swing: number;
  drums: { name: string; note: number; steps: number[] }[];
  bass: { steps: (number | null)[] };
  lead: { steps: (number | null)[] };
  params: Song['params'];
}

type SongV3 = Omit<Song, 'version' | 'scenes'> & { version: 3 };
type SongV2 = Omit<SongV3, 'version' | 'arrangement'> & { version: 2 };

/** v1 had one pattern per track; it becomes pattern 1. */
export function migrateV1(old: SongV1): Song {
  const song = defaultSong();
  song.tempo = old.tempo;
  song.swing = old.swing;
  song.params = old.params;
  for (const track of song.tracks) {
    const p0 = track.patterns[0]!;
    if (track.kind === 'drum') {
      const row = old.drums.find((d) => d.note === track.note);
      for (let i = 0; i < STEPS; i++) {
        const v = row?.steps[i] ?? 0;
        p0[i] = v > 0 ? newStep(v) : null;
      }
    } else {
      const steps = track.name === 'Bass' ? old.bass.steps : old.lead.steps;
      for (let i = 0; i < STEPS; i++) {
        const r = steps[i];
        p0[i] = r === null || r === undefined ? null : newStep(0.85, r);
      }
    }
  }
  return song;
}

/** v3 had no scenes. */
export function migrateV3(old: SongV3): Song {
  return { ...old, version: 4, scenes: emptyScenes() };
}

/** v2 had no arrangement. */
export function migrateV2(old: SongV2): Song {
  return migrateV3({ ...old, version: 3, arrangement: [] });
}

/** Any saved version to the current one; null if unrecognised. */
export function migrate(doc: unknown): Song | null {
  const v = (doc as { version?: number } | null)?.version;
  if (v === 4) return doc as Song;
  if (v === 3) return migrateV3(doc as SongV3);
  if (v === 2) return migrateV2(doc as SongV2);
  if (v === 1) return migrateV1(doc as SongV1);
  return null;
}

/** A song saved by earlier versions in localStorage, if any. */
export function loadLegacySong(): Song | null {
  try {
    for (const key of [KEY_V2, KEY_V1]) {
      const text = localStorage.getItem(key);
      if (text) return migrate(JSON.parse(text));
    }
  } catch {
    // Unreadable storage: nothing to import.
  }
  return null;
}
