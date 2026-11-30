// Messages between the engine host (main thread) and the worklet.

export interface SignalTap {
  block: number;
  slot: number;
  scope: boolean;
}

export interface BlockSignal {
  block: number;
  rms: number;
  scope?: Float32Array<ArrayBuffer>;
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
  | { type: 'telemetry'; position: number; playing: boolean; peaks: number[]; load: number; signals: BlockSignal[] };

/** Render quanta between telemetry messages (~21 ms at 48 kHz). */
export const TELEMETRY_EVERY = 8;
export const SCOPE_POINTS = 32;
