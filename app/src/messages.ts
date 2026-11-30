// Messages between the engine host (main thread) and the worklet.

export type ToWorklet =
  | { type: 'load'; patch: Uint8Array }
  | { type: 'control'; records: Uint8Array }
  | { type: 'meters'; slots: number[] };

export type FromWorklet =
  | { type: 'ready' }
  | { type: 'loaded' }
  | { type: 'error'; message: string }
  | { type: 'telemetry'; position: number; playing: boolean; peaks: number[]; load: number }
  // load: worst fraction of a block's budget, or -1 if the scope has no clock;

/** Render quanta between telemetry messages (~21 ms at 48 kHz). */
export const TELEMETRY_EVERY = 8;
