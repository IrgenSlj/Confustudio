// Messages between the engine host (main thread) and the worklet.

export interface SignalTap {
  block: number;
  slot: number;
  scope: boolean;
  noteOns?: boolean;
}

export interface BlockSignal {
  block: number;
  rms: number;
  scope?: Float32Array<ArrayBuffer>;
}

export interface Telemetry {
  /** End of this render quantum, in AudioContext seconds. */
  renderTime: number;
  position: number;
  playing: boolean;
  /** Peak since the previous message, per metered slot. */
  peaks: number[];
  /** Optional per-block RMS and scope, addressed by stable document ID. */
  signals: BlockSignal[];
  /** Monitored lanes that emitted a note-on in this quantum. */
  noteOns: number[];
  /** Worst fraction of a block's time budget spent rendering; -1 if unknown. */
  load: number;
}

export type ToWorklet =
  | { type: 'load'; id: number; patch: Uint8Array; records?: Uint8Array | undefined; taps?: SignalTap[] | undefined }
  | { type: 'control'; records: Uint8Array }
  | { type: 'meters'; slots: number[] }
  | { type: 'signals'; taps: SignalTap[] };

export type FromWorklet =
  | { type: 'ready' }
  | { type: 'loaded'; id: number }
  | { type: 'error'; id?: number; message: string }
  | ({ type: 'telemetry' } & Telemetry);

/** Render quanta between telemetry messages (~21 ms at 48 kHz). */
export const TELEMETRY_EVERY = 8;
export const SCOPE_POINTS = 32;
