import documentWasmUrl from './wasm/confu_doc_web.wasm?url';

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
  accent?: boolean;
  /** Melodic tracks: semitones above the track's root, any MIDI note (v12).
   * The track's `rows` are only its display scale. */
  note?: number;
  chance: number;
  condition: number;
  ratchet: number;
  /** Fraction of a step, -0.5..0.5. */
  micro: number;
  /** This note's gate in steps (0.05–64); absent plays the track's gate. */
  length?: number;
  /** Param id of the track's instrument → value, held for this trig. */
  locks: Record<string, number>;
  /** Melodic tracks: extra notes in semitones from `note` (v13): ascending,
   * distinct, non-zero, at most 5, within ±24. Absent plays the note alone. */
  chord?: number[];
}

export interface ArrangementRow {
  pattern: number;
  bars: number;
  /** Track ID → pattern, for tracks that play something other than `pattern`. */
  lanes?: Record<string, number>;
}

export type BlockId = number;
export interface Block {
  id: BlockId;
  module: string;
  /** An insert switched off: settings kept, signal goes around it. */
  bypass?: boolean;
  /** Bypass lets the tail ring out (time pedals); otherwise it cuts. */
  trails?: boolean;
  /** A ducker's key track: its notes restart the duck (v12). */
  key?: BlockId;
}

export interface Voice {
  channel: number;
  instrument: Block;
  effects: Block[];
  /** The group this channel feeds instead of the master (its strip ID). */
  group?: BlockId;
}

/** A group of channels (a group track): a mixer bus, its inserts and
 * a `confu.group` strip (gain, balance, mute, sends) before the master. */
export interface Group {
  strip: Block;
  name: string;
  effects: Block[];
}
/** One group per mixer bus; group names are as long as track names. */
export const GROUP_LIMITS = { groups: 4, name: 8 } as const;

/** A mixer channel's EQ: gains in dB, frequencies in Hz (Rust `EqSettings`).
 * The corners and width default to the console's when left out. */
export type EqSettings = {
  low: number; mid: number; freq: number; high: number;
  lowFreq?: number; q?: number; highFreq?: number;
  /** The channel filter: below zero a low-pass, above zero a high-pass. */
  filter?: number;
};
export type SoundPreviewKind = 'filter' | 'amp' | 'voice' | 'chorus';
export type Chain = { kind: 'voice'; instrument: BlockId } | { kind: 'group'; group: BlockId } | { kind: 'return'; send: number } | { kind: 'master' };
/** A return channel: send A..H (0..7) feeding at most one pedal. */
export type Return = { send: number; effects: Block[] };
/** Sends and return channels the mixer has (A..H). */
export const MAX_RETURNS = 8;
export const SEND_LETTERS = 'abcdefgh';
export type TrackMachine =
  | { kind: 'drum'; note: number }
  | { kind: 'melodic'; root: number; rows: number[]; gate: number };
type TrackSettings = { id: BlockId; name: string; instrument: BlockId } & TrackMachine;
type Pattern = (Step | null)[];
/** `[at, value, tension]`: a lane point in steps with a normalized value, or
 * an LFO shape point at a phase (0..1) with a value in -1..1. Tension bends
 * the segment that starts here (-1..1, 0 straight). */
export type Breakpoint = [number, number, number];
export type AutomationLane = { param: string; points: Breakpoint[] };
export type Lfo = {
  param: string;
  /** One cycle, in steps (16 = a bar). */
  rate: number;
  /** Normalized amount, -1..1. */
  depth: number;
  phase: number;
  retrigger: 'free' | 'bar' | 'note';
  shape: Breakpoint[];
};
/** A track's automation (Rust `Automation`): up to 4 lanes and 2 LFOs. */
export type Automation = { lanes: AutomationLane[]; lfos: Lfo[] };
export const AUTOMATION_LIMITS = { lanes: 4, lfos: 2, points: 32 } as const;
/** Steps a pattern holds; a track plays the first `length`. */
export const MAX_STEPS = 64;
/** Steps in one bar of a pattern; matches Rust's `BAR_STEPS`. */
export const BAR_STEPS = 16;

/** A focused step edit (Rust `StepEdit`). */
export type StepEdit =
  | { reset: true }
  | { velocity: number }
  | { note: number }
  | { played: { note: number; chord: number[]; velocity: number } }
  | { micro: number }
  | { chance: number }
  | { condition: number }
  | { ratchet: number }
  | { length: number | null }
  | { accent: boolean }
  /** Canonical intervals (see `Step.chord`); `[]` removes the chord. */
  | { chord: number[] }
  /** Semitones from the voice's tuning, as a lock; 0 removes it. */
  | { pitch: number }
  | { lock: string; value: number | null };

/** A step-lock edit from the pad screen, for every picked step. */
export type LockEdit = { note: number } | { pitch: number } | { velocity: number } | { micro: number } | { condition: number };

/** How a pad lights: its kind of condition and whether it plays this loop. */
export type TrigKind = 'empty' | 'plain' | 'fill' | 'loop' | 'chance';
export type StepLight = [TrigKind, boolean];
type BlockParams = Record<BlockId, Record<string, number>>;

export interface SampleReference {
  hash: string;
  name: string;
  bytes: number;
}

export interface SongDocument {
  version: 17;
  samples?: (SampleReference & { block: BlockId })[];
  tempo: number;
  swing: number;
  /** `patterns` are padded to MAX_STEPS by `snapshot()`. */
  tracks: (TrackSettings & { length: number; patterns: Pattern[]; automation?: Automation; colour?: string })[];
  routing: {
    voices: Voice[];
    mixer: BlockId;
    /** Return channels by send, in send order. */
    returns: Return[];
    /** `confu.master`: the returns and the master gain. */
    bus: BlockId;
    /** Master inserts, between the bus and the limiter. */
    master: Block[];
    /** `confu.limiter`, always the last stage. */
    limiter: BlockId;
    /** Groups in bus order (A, B, …); absent when there are none. */
    groups?: Group[];
  };
  arrangement: ArrangementRow[];
  params: BlockParams;
  scenes: { params: BlockParams }[];
}

export type DocumentCommand =
  | { type: 'setTempo' | 'setSwing'; value: number }
  | { type: 'setTrackName'; track: BlockId; name: string }
  | { type: 'setTrackColour'; track: BlockId; colour: string | null }
  | { type: 'setParam'; block: BlockId; param: string; value: number | null }
  | { type: 'setStep'; track: BlockId; pattern: number; step: number; value: Step | null }
  | { type: 'moveNote'; track: BlockId; pattern: number; from: number; to: number; note: number }
  | { type: 'editStep'; track: BlockId; pattern: number; step: number; edit: StepEdit }
  | { type: 'setLength'; track: BlockId; length: number }
  | { type: 'setAutomation'; track: BlockId; automation: Automation }
  | { type: 'setPattern'; track: BlockId; pattern: number; steps: Pattern }
  /** One bar (`BAR_STEPS` steps) of a track's pattern; the rest is kept. */
  | { type: 'setBar'; track: BlockId; pattern: number; bar: number; steps: (Step | null)[] }
  | { type: 'setArrangement'; rows: ArrangementRow[] }
  | { type: 'setScene'; index: number; params: BlockParams }
  | { type: 'insertBlock'; chain: Chain; index: number; block: Block }
  | { type: 'removeBlock'; block: BlockId }
  | { type: 'addReturn'; send: number; block: Block }
  | { type: 'removeReturn'; send: number }
  | { type: 'setBypass'; block: BlockId; bypass: boolean }
  | { type: 'setTrails'; block: BlockId; trails: boolean }
  | { type: 'setKey'; block: BlockId; key: BlockId | null }
  | { type: 'moveBlock'; block: BlockId; chain: Chain; index: number }
  | { type: 'replaceInstrument'; block: BlockId; module: string }
  | { type: 'setSample'; block: BlockId; sample: SampleReference | null }
  | { type: 'replaceTrackMachine'; track: BlockId; machine: TrackMachine }
  | { type: 'insertTrack'; index: number; track: TrackSettings; voice?: Voice }
  | { type: 'moveTrack'; track: BlockId; index: number }
  | { type: 'removeTrack'; track: BlockId }
  | { type: 'removeVoice'; instrument: BlockId }
  /** Give a lane that shares its instrument its own voice and mixer channel. */
  | { type: 'splitTrack'; track: BlockId; instrument: BlockId; channel: number }
  /** Group tracks: their voices feed a new group, and they move together. */
  | { type: 'groupTracks'; tracks: BlockId[]; strip: BlockId; name: string }
  | { type: 'ungroup'; group: BlockId }
  | { type: 'setTrackGroup'; track: BlockId; group: BlockId | null }
  | { type: 'moveGroup'; group: BlockId; step: number }
  | { type: 'resizeGroup'; group: BlockId; grow: boolean }
  | { type: 'renameGroup'; group: BlockId; name: string }
  | { type: 'batch'; commands: DocumentCommand[] };

type UpdateBody = {
  revision: number;
  changed: boolean;
  canUndo: boolean;
  canRedo: boolean;
  /** Present when tempo is the only change to the canonical song. */
  songTempo?: number;
} & (
  | {
      kind: 'patch';
      patch: { carry?: [number, number][] };
      slots: Record<BlockId, number>;
      sequencers: BlockId[];
    }
  | { kind: 'none' | 'records' }
);

export type DocumentUpdate = UpdateBody & { records: Uint8Array<ArrayBuffer>; wireBytes: number };

interface Exports extends WebAssembly.Exports {
  memory: WebAssembly.Memory;
  confu_doc_create(): number;
  confu_doc_input(handle: number, size: number): number;
  confu_doc_request(handle: number): number;
  confu_doc_decode_wave(handle: number): number;
  confu_doc_check_sample(handle: number): number;
  confu_doc_output(handle: number): number;
  confu_doc_output_len(handle: number): number;
  confu_doc_records(handle: number): number;
  confu_doc_records_len(handle: number): number;
  confu_doc_destroy(handle: number): void;
}

/** Main-thread client of confu-doc. Every edit and preview is validated in Rust. */
export class DocumentCore {
  private readonly encoder = new TextEncoder();
  private readonly decoder = new TextDecoder();
  private handle: number;

  private constructor(private readonly wasm: Exports) {
    this.handle = wasm.confu_doc_create();
  }

  static async load(url = new URL(documentWasmUrl, document.baseURI)): Promise<DocumentCore> {
    const response = await fetch(url);
    if (!response.ok) throw new Error(`document engine: HTTP ${response.status}`);
    return DocumentCore.instantiate(await response.arrayBuffer());
  }

  static async instantiate(bytes: BufferSource): Promise<DocumentCore> {
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return new DocumentCore(instance.exports as Exports);
  }

  sampleFile(bytes: Uint8Array, operation: 'decode' | 'validate'): Uint8Array<ArrayBuffer> {
    const ptr = this.wasm.confu_doc_input(this.handle, bytes.length);
    if (!ptr) throw new DocumentError('WAV exceeds the import limit.');
    new Uint8Array(this.wasm.memory.buffer, ptr, bytes.length).set(bytes);
    const status = operation === 'decode' ? this.wasm.confu_doc_decode_wave(this.handle)
      : this.wasm.confu_doc_check_sample(this.handle);
    const sample = new Uint8Array(this.wasm.memory.buffer, this.wasm.confu_doc_output(this.handle), this.wasm.confu_doc_output_len(this.handle));
    if (status !== 0) throw new DocumentError(this.decoder.decode(sample));
    return sample.slice();
  }

  open(song: unknown): DocumentUpdate {
    return this.update({ type: 'open', song });
  }

  factory(): DocumentUpdate {
    return this.update({ type: 'factory' });
  }

  snapshot(): { revision: number; song: SongDocument } {
    const read = this.request({ type: 'snapshot' }).body as { revision: number; song: SongDocument };
    // Rust stores patterns trimmed; the view indexes every step.
    for (const track of read.song.tracks) {
      track.patterns = track.patterns.map((pattern) =>
        pattern.length === MAX_STEPS ? pattern : [...pattern, ...Array<null>(MAX_STEPS - pattern.length).fill(null)]);
    }
    return read;
  }

  /** Pad lights for a track's pattern on loop `lap` (Rust decides conditions). */
  stepLights(track: BlockId, pattern: number, lap: number, fill: boolean): StepLight[] {
    return this.request({ type: 'stepLights', track, pattern, lap, fill }).body as StepLight[];
  }

  /** What a reset step holds, and the param a drum pitch drag locks. */
  trackInfo(track: BlockId): { pitchParam: string | null; defaultVelocity: number; defaultNote: number | null } {
    return this.request({ type: 'trackInfo', track }).body as { pitchParam: string | null; defaultVelocity: number; defaultNote: number | null };
  }

  /** The exact response of a mixer channel EQ, in dB, at `points` frequencies
   * spaced evenly in octaves from 20 Hz to 20 kHz. */
  eqCurve(settings: EqSettings, points: number): number[] {
    return this.request({ type: 'eqCurve', points, ...settings }).body as number[];
  }

  /** A block's frequency response (Fabulous EQ) from its current params,
   * in dB at `points` frequencies evenly in octaves from 20 Hz to 20 kHz. */
  blockCurve(block: BlockId, points: number): number[] {
    return this.request({ type: 'blockCurve', block, points }).body as number[];
  }

  /** Curves for the screen's sound graphics, computed by the module's own
   * DSP from the block's current params (Rust `sound_preview`). */
  soundPreview(block: BlockId, kind: 'filter', points: number): { rest: number[]; peak: number[]; accent?: number[] };
  soundPreview(block: BlockId, kind: 'chorus', points: number): { hz: number; left: number[]; right: number[] };
  soundPreview(block: BlockId, kind: 'amp' | 'voice', points: number, voice?: number): { seconds: number; levels: number[] };
  soundPreview(block: BlockId, kind: SoundPreviewKind, points: number, voice = 0) {
    return this.request({ type: 'soundPreview', block, kind, points, voice }).body;
  }

  parameters(block: BlockId): { id: string; default: number; value: number }[] {
    return this.request({ type: 'parameters', block }).body as { id: string; default: number; value: number }[];
  }

  /** A full engine update for first boot or recovery after a worklet restart. */
  engine(): DocumentUpdate {
    return this.update({ type: 'engine' });
  }

  /** Uses the same validation as apply. The session and history stay unchanged. */
  preview(command: DocumentCommand): { valid: true } | { valid: false; reason: string } {
    try {
      this.request({ type: 'preview', command });
      return { valid: true };
    } catch (error) {
      if (!(error instanceof DocumentError)) throw error;
      return { valid: false, reason: error.message };
    }
  }

  apply(command: DocumentCommand, { time = performance.now(), coalesce = false } = {}): DocumentUpdate {
    return this.update({ type: 'apply', command, time, coalesce });
  }

  undo(): DocumentUpdate {
    return this.update({ type: 'undo' });
  }

  redo(): DocumentUpdate {
    return this.update({ type: 'redo' });
  }

  captureScene(index: number): DocumentUpdate {
    return this.update({ type: 'captureScene', index });
  }

  /** Clear the morph overlay with null to restore the song's base sound. */
  morph(scene: { a: number; b: number; position: number } | null): DocumentUpdate {
    return this.update({ type: 'morph', ...(scene ?? { position: null }) });
  }

  close(): void {
    if (this.handle) this.wasm.confu_doc_destroy(this.handle);
    this.handle = 0;
  }

  private update(request: object): DocumentUpdate {
    const { body, records, wireBytes } = this.request(request);
    return { ...(body as UpdateBody), records, wireBytes };
  }

  private request(request: object): { body: unknown; records: Uint8Array<ArrayBuffer>; wireBytes: number } {
    const handle = this.handle;
    if (!handle) throw new Error('document session is closed');
    const bytes = this.encoder.encode(JSON.stringify(request, (_key, value: unknown) => {
      if (typeof value === 'number' && !Number.isFinite(value)) {
        throw new DocumentError('document requests require finite numbers');
      }
      return value;
    }));
    const input = this.wasm.confu_doc_input(handle, bytes.length);
    if (!input) throw new DocumentError('document request exceeds the exchange buffer limit');
    new Uint8Array(this.wasm.memory.buffer, input, bytes.length).set(bytes);
    const status = this.wasm.confu_doc_request(handle);
    const view = this.wasm.memory.buffer;
    const output = new Uint8Array(view, this.wasm.confu_doc_output(handle), this.wasm.confu_doc_output_len(handle));
    const text = this.decoder.decode(output);
    if (status !== 0) throw new DocumentError(text);
    const records = new Uint8Array(view, this.wasm.confu_doc_records(handle), this.wasm.confu_doc_records_len(handle));
    // The next request can reuse or grow WASM memory.
    return { body: JSON.parse(text), records: records.slice(), wireBytes: output.byteLength + records.byteLength };
  }
}

export class DocumentError extends Error {}
