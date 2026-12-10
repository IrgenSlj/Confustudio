import type { SamplePage } from './sample-transfer';

// Messages between the engine host (main thread) and the worklet.

export type EngineStartup = { module: WebAssembly.Module } | { bytes: ArrayBuffer };

export interface SignalTap {
  block: number;
  slot: number;
  scope: boolean;
  spectrum?: boolean;
  noteOns?: boolean;
  /** Read the module's own telemetry (a synth's live cutoff and level) and
   * the live values of its automated params. */
  sound?: boolean;
  master?: boolean;
  gainReduction?: boolean;
  /** Per-channel post-fader meters of a mixer or bus slot. */
  channels?: boolean;
}

export interface BlockSignal {
  block: number;
  rms: number;
  peak: number;
  truePeak: number;
  lufs: number;
  reduction: number;
  /** Peak-hold mark (2 s, then follows the bar). */
  hold: number;
  /** Display frames since the tap began with a sample at or above full scale. */
  overs: number;
  /** Master stereo correlation, -1 (cancels in mono) to +1 (mono-safe). */
  correlation: number;
  /** Per channel: [sine-calibrated RMS, peak bar, hold, overs] x 16. */
  channels?: Float32Array<ArrayBuffer>;
  scope?: Float32Array<ArrayBuffer>;
  spectrum?: Float32Array<ArrayBuffer>;
  spectrumPeak?: Float32Array<ArrayBuffer>;
}

export interface Telemetry {
  /** End of this render quantum, in AudioContext seconds. */
  renderTime: number;
  position: number;
  playing: boolean;
  /** A count-in is clicking before playback starts. */
  countingIn?: boolean;
  /** Control transactions still waiting, engine blocks that deferred work,
   * and musical events lost to full engine queues since the engine started
   * (note releases are never the ones lost). */
  controlQueue?: {
    pending: number; deferredBlocks: number; droppedEvents: number; rejectedBatches: number;
    coalescedPreviews: number; droppedPreviews: number;
    /** Frames the engine left unrendered, faded out instead of cut. */
    shortFrames?: number;
  };
  /** Blocks the engine silenced for bad audio (NaN, infinity or a runaway
   * level), with the params that last played clean, in descriptor order.
   * An insert among them has switched itself off and takes those params
   * when switched on; any other block already has. */
  tripped?: { block: number; params: number[] }[];
  /** Visual frames skipped because the main thread had all packet buffers. */
  skippedTelemetry?: number;
  /** Optional per-block RMS and scope, addressed by stable document ID. */
  signals: BlockSignal[];
  /** Monitored lanes that emitted a note-on in this quantum. */
  noteOns: number[];
  /** Monitored lanes' playheads: the step under the playhead and the loops
   * the pattern has completed (what trig conditions count). Empty while
   * stopped. Each lane loops on its own length. */
  heads: { block: number; pattern: number; step: number; lap: number }[];
  /** Sound taps' module telemetry, as the module writes it (see each
   * module's `TELEMETRY`). Empty for a module that is silent. */
  sounds: { block: number; values: number[]; modulated: number[] }[];
}

export type ToWorklet =
  | { type: 'load'; id: number; patch: Uint8Array<ArrayBuffer>; prepared?: boolean; live: boolean; records: Uint8Array; taps: SignalTap[] }
  | { type: 'control'; records: Uint8Array; previewKey?: number; ticket?: number }
  | { type: 'samplePage'; id: number; page: SamplePage }
  | { type: 'recordTarget'; id: number; graph: number; slot: number; frame: number }
  | { type: 'repeatHits'; id: number; graph: number; slot: number; seq: number; since: number }
  /** Fade out and clear every voice, tail and delay line. */
  | { type: 'silence' }
  | { type: 'signals'; taps: SignalTap[] }
  | { type: 'recycleTelemetry'; buffer: ArrayBuffer }
  | { type: 'take'; bars: number; buffers: Float32Array<ArrayBuffer>[]; reply: MessagePort }
  | { type: 'takeStop' };

export type FromWorklet =
  | { type: 'ready' }
  | { type: 'loaded'; id: number }
  | { type: 'samplePage'; id: number; status: number }
  | { type: 'recordTarget'; id: number; target: number }
  /** `[frame, pattern, step, pitch, velocity]` per note repeat hit. */
  | { type: 'repeatHits'; id: number; hits: number[] }
  | { type: 'controlsDrained'; ticket: number }
  | { type: 'warning'; message: string }
  | { type: 'error'; id?: number; message: string }
  | TelemetryPacket;

export interface TelemetryPacket {
  type: 'telemetry';
  buffer: ArrayBuffer;
  graph: number;
  renderTime: number;
  position: number;
  playing: boolean;
  countingIn: boolean;
  skipped: number;
  /** Slots the engine's guard silenced for bad audio since the last packet. */
  trips?: { slot: number; params: number[] }[] | undefined;
}

/** Render quanta between telemetry messages (~21 ms at 48 kHz). */
export const TELEMETRY_EVERY = 8;
export const SCOPE_VALUES = 320;
export const SPECTRUM_BANDS = 64;
export const DISPLAY_METRICS = 8;
export const CHANNEL_METERS = 16;
export const CHANNEL_VALUES = 4;

export const MAX_SIGNAL_TAPS = 32;
export const MAX_SUBSCRIPTIONS = 64;
export const TAP_FLAGS = { scope: 1, master: 2, reduction: 4, spectrum: 8, channels: 16 } as const;
