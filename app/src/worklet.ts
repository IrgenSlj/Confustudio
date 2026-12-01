// The audio thread: runs the WASM engine one render quantum at a time.
//
// Control records from the main thread are queued and applied at the start of
// the next quantum, so every change lands between blocks. (PLAN §2.3 moves
// this to a SharedArrayBuffer ring; the record format stays the same.)

import { type FromWorklet, SCOPE_POINTS, type SignalTap, TELEMETRY_EVERY, type ToWorklet } from './messages';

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
  confu_emitted_note_on(e: number, slot: number): number;
  confu_peak(e: number, slot: number, channel: number): number;
  confu_signal(e: number, slot: number, points: number): number;
}

const BLOCK = 128;

class ConfuProcessor extends AudioWorkletProcessor {
  private x: Exports;
  private engine: number;
  private queue: Uint8Array[] = [];
  private meterSlots: number[] = [];
  private taps: SignalTap[] = [];
  private noteTaps: SignalTap[] = [];
  private noteOns: number[] = [];
  private lastPlaying = false;
  private blocks = 0;
  private busy = 0;
  private memory!: Uint8Array<ArrayBuffer>;
  private left!: Float32Array<ArrayBuffer>;
  private right!: Float32Array<ArrayBuffer>;

  constructor(options: AudioWorkletNodeOptions) {
    super(options);
    const bytes = (options.processorOptions as { bytes: ArrayBuffer }).bytes;
    this.x = new WebAssembly.Instance(new WebAssembly.Module(bytes), {}).exports as unknown as Exports;
    this.engine = this.x.confu_create(sampleRate, BLOCK);
    this.refreshViews();
    this.port.onmessage = (e: MessageEvent<ToWorklet>) => this.receive(e.data);
    this.post({ type: 'ready' });
  }

  private post(m: FromWorklet): void {
    this.port.postMessage(m);
  }

  private refreshViews(): void {
    const buffer = this.x.memory.buffer;
    if (this.memory?.buffer === buffer) return;
    this.memory = new Uint8Array(buffer);
    this.left = new Float32Array(buffer, this.x.confu_output_ptr(this.engine, 0), BLOCK);
    this.right = new Float32Array(buffer, this.x.confu_output_ptr(this.engine, 1), BLOCK);
  }

  /** Copies bytes into the engine's input buffer; returns the length. */
  private put(bytes: Uint8Array): number {
    const ptr = this.x.confu_buffer(this.engine, bytes.length);
    this.refreshViews();
    this.memory.set(bytes, ptr);
    return bytes.length;
  }

  private monitor(taps: SignalTap[]): void {
    this.taps = taps.filter((tap) => !tap.noteOns);
    this.noteTaps = taps.filter((tap) => tap.noteOns);
  }

  private receive(m: ToWorklet): void {
    if (m.type === 'control') {
      // Grow the reusable input buffer on receipt, before rendering.
      this.x.confu_buffer(this.engine, m.records.length);
      this.refreshViews();
      this.queue.push(m.records);
    } else if (m.type === 'meters') {
      this.meterSlots = m.slots;
    } else if (m.type === 'signals') {
      this.monitor(m.taps);
    } else if (m.type === 'load') {
      if (this.x.confu_load_patch(this.engine, this.put(m.patch)) === 0) {
        this.queue.length = 0;
        if (m.records?.length) this.queue.push(m.records);
        if (m.taps) this.monitor(m.taps);
        this.blocks = TELEMETRY_EVERY - 1;
        this.post({ type: 'loaded', id: m.id });
      } else {
        const bytes = new Uint8Array(
          this.x.memory.buffer,
          this.x.confu_error_ptr(this.engine),
          this.x.confu_error_len(this.engine),
        );
        // No TextDecoder in worklet scope; error messages are ASCII.
        this.post({ type: 'error', id: m.id, message: String.fromCharCode(...bytes) });
      }
    }
  }

  process(_inputs: Float32Array[][], outputs: Float32Array[][]): boolean {
    const start = currentTimeMs();
    for (const records of this.queue) {
      if (this.x.confu_apply(this.engine, this.put(records)) === 0xffffffff) {
        this.post({ type: 'error', message: 'invalid engine control records' });
      }
    }
    this.queue.length = 0;

    const out = outputs[0];
    const frames = out?.[0]?.length ?? BLOCK;
    const n = this.x.confu_process(this.engine, frames);
    this.refreshViews();
    out?.[0]?.set(n === BLOCK ? this.left : this.left.subarray(0, n));
    out?.[1]?.set(n === BLOCK ? this.right : this.right.subarray(0, n));

    const playing = this.x.confu_playing(this.engine) === 1;
    for (const tap of this.noteTaps) {
      if (this.x.confu_emitted_note_on(this.engine, tap.slot)) this.noteOns.push(tap.block);
    }
    if (HAS_CLOCK) {
      const elapsed = currentTimeMs() - start;
      this.busy = Math.max(this.busy, elapsed / ((1000 * frames) / sampleRate));
    }
    if (++this.blocks >= TELEMETRY_EVERY || playing !== this.lastPlaying || this.noteOns.length) {
      const peaks: number[] = [];
      for (const slot of this.meterSlots) {
        peaks.push(
          Math.max(this.x.confu_peak(this.engine, slot, 0), this.x.confu_peak(this.engine, slot, 1)),
        );
      }
      const signals = this.taps.map((tap) => {
        const points = tap.scope ? SCOPE_POINTS : 0;
        const ptr = this.x.confu_signal(this.engine, tap.slot, points);
        const view = new Float32Array(this.memory.buffer, ptr, 1 + points);
        return points
          ? { block: tap.block, rms: view[0]!, scope: view.slice(1) }
          : { block: tap.block, rms: view[0]! };
      });
      this.post({
        type: 'telemetry',
        signals,
        renderTime: (currentFrame + n) / sampleRate,
        position: this.x.confu_position(this.engine),
        playing,
        noteOns: this.noteOns,
        peaks,
        load: HAS_CLOCK ? this.busy : -1,
      });
      this.noteOns.length = 0;
      this.lastPlaying = playing;
      this.blocks = 0;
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
