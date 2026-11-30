// The audio thread: runs the WASM engine one render quantum at a time.
//
// Control records from the main thread are queued and applied at the start of
// the next quantum, so every change lands between blocks. (PLAN §2.3 moves
// this to a SharedArrayBuffer ring; the record format stays the same.)

import { type FromWorklet, TELEMETRY_EVERY, type ToWorklet } from './messages';

interface Exports {
  memory: WebAssembly.Memory;
  confu_create(sampleRate: number, maxBlock: number): number;
  confu_buffer(e: number, len: number): number;
  confu_load_patch(e: number, len: number): number;
  confu_error_ptr(e: number): number;
  confu_error_len(e: number): number;
  confu_apply(e: number, len: number): number;
  confu_process(e: number, frames: number): number;
  confu_output_ptr(e: number, channel: number): number;
  confu_position(e: number): number;
  confu_playing(e: number): number;
  confu_peak(e: number, slot: number, channel: number): number;
}

const BLOCK = 128;

class ConfuProcessor extends AudioWorkletProcessor {
  private x: Exports;
  private engine: number;
  private queue: Uint8Array[] = [];
  private meterSlots: number[] = [];
  private blocks = 0;
  private busy = 0;

  constructor(options: AudioWorkletNodeOptions) {
    super(options);
    const bytes = (options.processorOptions as { bytes: ArrayBuffer }).bytes;
    this.x = new WebAssembly.Instance(new WebAssembly.Module(bytes), {}).exports as unknown as Exports;
    this.engine = this.x.confu_create(sampleRate, BLOCK);
    this.port.onmessage = (e: MessageEvent<ToWorklet>) => this.receive(e.data);
    this.post({ type: 'ready' });
  }

  private post(m: FromWorklet): void {
    this.port.postMessage(m);
  }

  /** Copies bytes into the engine's input buffer; returns the length. */
  private put(bytes: Uint8Array): number {
    const ptr = this.x.confu_buffer(this.engine, bytes.length);
    new Uint8Array(this.x.memory.buffer, ptr, bytes.length).set(bytes);
    return bytes.length;
  }

  private receive(m: ToWorklet): void {
    if (m.type === 'control') {
      this.queue.push(m.records);
    } else if (m.type === 'meters') {
      this.meterSlots = m.slots;
    } else if (m.type === 'load') {
      this.queue.length = 0;
      if (this.x.confu_load_patch(this.engine, this.put(m.patch)) === 0) {
        this.post({ type: 'loaded' });
      } else {
        const bytes = new Uint8Array(
          this.x.memory.buffer,
          this.x.confu_error_ptr(this.engine),
          this.x.confu_error_len(this.engine),
        );
        // No TextDecoder in worklet scope; error messages are ASCII.
        this.post({ type: 'error', message: String.fromCharCode(...bytes) });
      }
    }
  }

  process(_inputs: Float32Array[][], outputs: Float32Array[][]): boolean {
    const start = currentTimeMs();
    for (const records of this.queue) this.x.confu_apply(this.engine, this.put(records));
    this.queue.length = 0;

    const out = outputs[0];
    const frames = out?.[0]?.length ?? BLOCK;
    const n = this.x.confu_process(this.engine, frames);
    // Views are made per block: a patch load may have grown memory.
    const mem = this.x.memory.buffer;
    out?.[0]?.set(new Float32Array(mem, this.x.confu_output_ptr(this.engine, 0), n));
    out?.[1]?.set(new Float32Array(mem, this.x.confu_output_ptr(this.engine, 1), n));

    if (HAS_CLOCK) {
      const elapsed = currentTimeMs() - start;
      this.busy = Math.max(this.busy, elapsed / ((1000 * frames) / sampleRate));
    }
    if (++this.blocks % TELEMETRY_EVERY === 0) {
      const peaks: number[] = [];
      for (const slot of this.meterSlots) {
        peaks.push(
          Math.max(this.x.confu_peak(this.engine, slot, 0), this.x.confu_peak(this.engine, slot, 1)),
        );
      }
      this.post({
        type: 'telemetry',
        position: this.x.confu_position(this.engine),
        playing: this.x.confu_playing(this.engine) === 1,
        peaks,
        load: HAS_CLOCK ? this.busy : -1,
      });
      this.busy = 0;
    }
    return true;
  }
}

/** Chrome's worklet scope has no `performance`; then load is unknown. */
const HAS_CLOCK = typeof performance !== 'undefined';

/** Milliseconds from a monotonic clock, if the scope has one. */
function currentTimeMs(): number {
  return typeof performance === 'undefined' ? 0 : performance.now();
}

registerProcessor('confu', ConfuProcessor);
