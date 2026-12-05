// The audio thread: runs the WASM engine one render quantum at a time.
//
// Control transactions are applied in port order between engine blocks.
// A patch load is an ordering barrier for records addressed to the old graph.

import { DISPLAY_METRICS, type FromWorklet, SCOPE_VALUES, SPECTRUM_BANDS, type SignalTap, TELEMETRY_EVERY, type ToWorklet } from './messages';

import { RecentAudio } from './recent-audio';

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
  confu_dropped_events(e: number): number;
  confu_display_tap(e: number, index: number, block: number, slot: number, flags: number): void;
  confu_display_due(e: number): number;
  confu_display_frame(e: number, index: number): number;
  confu_telemetry(e: number, slot: number): number;
  confu_modulated(e: number, slot: number): number;
}

const BLOCK = 128;
const TELEMETRY_FRAMES = BLOCK * TELEMETRY_EVERY;
// Copy at most 32 KiB before each engine block. That outruns the ring's
// writer by at least 32×, even if the request takes the entire live history.
const KEEP_COPY_SAMPLES = 8192;
const CONTROL_BATCHES_PER_BLOCK = 16;
const CONTROL_BYTES_PER_BLOCK = 12 * 1024;
const MAX_QUEUED_BATCHES = 128;
const MAX_QUEUED_BYTES = 256 * 1024;

class ConfuProcessor extends AudioWorkletProcessor {
  private x: Exports;
  private engine: number;
  private recent = new RecentAudio(sampleRate);
  private keepRead: { start: number; end: number; offset: number; samples: Float32Array<ArrayBuffer>; reply: MessagePort } | undefined;
  private readonly queue = new Array<Uint8Array | undefined>(MAX_QUEUED_BATCHES);
  private queueHead = 0;
  private queueLength = 0;
  private queuedBytes = 0;
  private deferredBlocks = 0;
  private failed = false;
  private taps: SignalTap[] = [];
  private noteTaps: SignalTap[] = [];
  private soundTaps: SignalTap[] = [];
  private noteOns: number[] = [];
  private lastPlaying = false;
  private framesSinceTelemetry = 0;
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
    const previous = this.taps.length;
    this.taps = taps.filter((tap) => !tap.noteOns).slice(0, 32);
    for (let index = 0; index < Math.max(previous, this.taps.length); index++) {
      const tap = this.taps[index];
      const flags = (tap?.scope ? 1 : 0) | (tap?.master ? 2 : 0) | (tap?.gainReduction ? 4 : 0);
      this.x.confu_display_tap(this.engine, index, tap?.block ?? 0, tap?.slot ?? 0xffffffff, flags);
    }
    this.noteTaps = taps.filter((tap) => tap.noteOns);
    this.soundTaps = taps.filter((tap) => tap.sound);
  }

  private receive(m: ToWorklet): void {
    if (this.failed) return;
    if (m.type === 'control') {
      this.enqueueControls(m.records);
    } else if (m.type === 'signals') {
      this.monitor(m.taps);
    } else if (m.type === 'keep') {
      this.cancelKeep();
      const { start, length } = this.recent.range(m.samples.length);
      this.keepRead = { start, end: length, offset: 0, samples: m.samples, reply: m.reply };
      this.copyKeep();
    } else if (m.type === 'load') {
      // Records sent before this patch address the running graph: apply them
      // first. A live edit keeps those modules, so a dropped release (a held
      // punch, a mute) would stick.
      if (!this.applyQueue(false)) return;
      if (this.x.confu_load_patch(this.engine, this.put(m.patch)) === 0) {
        if (!m.live) {
          this.cancelKeep();
          this.recent.clear();
        }
        this.enqueueControls(m.records);
        this.monitor(m.taps);
        this.framesSinceTelemetry = TELEMETRY_FRAMES;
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

  private fail(message: string): void {
    this.failed = true;
    this.queue.fill(undefined);
    this.cancelKeep();
    this.post({ type: 'error', message });
  }

  private enqueueControls(records: Uint8Array): void {
    if (!records.length) return;
    // One atomic transaction may exceed the backlog byte limit. The limit
    // prevents accumulating further work behind it before playback catches up.
    if (this.queueLength === MAX_QUEUED_BATCHES
        || (this.queueLength && this.queuedBytes + records.length > MAX_QUEUED_BYTES)) {
      this.fail('Audio controls are backed up. Press Play to reconnect.');
      return;
    }
    // Grow the reusable input buffer on receipt, outside the render callback.
    this.x.confu_buffer(this.engine, records.length);
    this.refreshViews();
    this.queue[(this.queueHead + this.queueLength++) % MAX_QUEUED_BATCHES] = records;
    this.queuedBytes += records.length;
  }

  private cancelKeep(): void {
    const pending = this.keepRead;
    if (!pending) return;
    this.keepRead = undefined;
    pending.reply.postMessage(null);
    pending.reply.close();
  }

  private copyKeep(): void {
    const pending = this.keepRead;
    if (!pending) return;
    const next = Math.min(pending.offset + KEEP_COPY_SAMPLES, pending.end);
    this.recent.read(pending.start, pending.samples, pending.offset, next);
    pending.offset = next;
    if (next === pending.end) {
      const samples = pending.samples.subarray(0, next);
      this.keepRead = undefined;
      pending.reply.postMessage(samples, [samples.buffer]);
      pending.reply.close();
    }
  }

  private applyQueue(budgeted: boolean): boolean {
    let batches = 0;
    let bytes = 0;
    while (this.queueLength) {
      const records = this.queue[this.queueHead]!;
      // Apply whole transactions even when the first one exceeds the budget.
      // A graph replacement drains preceding transactions as a single barrier.
      if (budgeted && batches && (batches === CONTROL_BATCHES_PER_BLOCK || bytes + records.length > CONTROL_BYTES_PER_BLOCK)) {
        this.deferredBlocks++;
        break;
      }
      this.queue[this.queueHead] = undefined;
      this.queueHead = (this.queueHead + 1) % MAX_QUEUED_BATCHES;
      this.queueLength--;
      this.queuedBytes -= records.length;
      if (this.x.confu_apply(this.engine, this.put(records)) === 0xffffffff) {
        this.fail('Invalid audio controls. Press Play to reconnect.');
        return false;
      }
      batches++;
      bytes += records.length;
    }
    return true;
  }

  process(_inputs: Float32Array[][], outputs: Float32Array[][]): boolean {
    if (this.failed) return false;
    const out = outputs[0];
    const frames = out?.[0]?.length ?? BLOCK;
    for (let offset = 0; offset < frames; offset += BLOCK) {
      if (!this.applyQueue(true)) return false;
      this.render(Math.min(frames - offset, BLOCK), out, offset);
    }
    return true;
  }

  private render(frames: number, out: Float32Array[] | undefined, offset: number): void {
    this.copyKeep();
    const n = this.x.confu_process(this.engine, frames);
    this.refreshViews();
    out?.[0]?.set(n === BLOCK ? this.left : this.left.subarray(0, n), offset);
    out?.[1]?.set(n === BLOCK ? this.right : this.right.subarray(0, n), offset);

    const playing = this.x.confu_playing(this.engine) === 1;
    if (playing && out?.[0] && out[1]) this.recent.push(this.left, this.right, n);
    for (const tap of this.noteTaps) {
      if (this.x.confu_emitted_note_on(this.engine, tap.slot)) this.noteOns.push(tap.block);
    }
    const display = this.x.confu_display_due(this.engine) === 1;
    this.framesSinceTelemetry += n;
    if (this.framesSinceTelemetry >= TELEMETRY_FRAMES || playing !== this.lastPlaying || this.noteOns.length || display) {
      const signals = display ? this.taps.map((tap, index) => {
        const ptr = this.x.confu_display_frame(this.engine, index);
        const metrics = new Float32Array(this.memory.buffer, ptr, DISPLAY_METRICS);
        const signal = {
          block: tap.block, rms: metrics[0]!, peak: metrics[1]!, truePeak: metrics[2]!, lufs: metrics[3]!, reduction: metrics[4]!,
        };
        if (!tap.scope) return signal;
        const graphics = new Float32Array(this.memory.buffer, ptr + DISPLAY_METRICS * 4, SCOPE_VALUES + SPECTRUM_BANDS * 2);
        return {
          ...signal,
          scope: graphics.slice(0, SCOPE_VALUES),
          spectrum: graphics.slice(SCOPE_VALUES, SCOPE_VALUES + SPECTRUM_BANDS),
          spectrumPeak: graphics.slice(SCOPE_VALUES + SPECTRUM_BANDS),
        };
      }) : [];
      const heads = playing ? this.noteTaps.flatMap((tap) => {
        const view = new Float32Array(this.memory.buffer, this.x.confu_telemetry(this.engine, tap.slot), 4);
        return view[0]! >= 3 ? [{ block: tap.block, pattern: view[1]!, step: view[2]!, lap: view[3]! }] : [];
      }) : [];
      const sounds = this.soundTaps.map((tap) => {
        const ptr = this.x.confu_telemetry(this.engine, tap.slot);
        const count = new Float32Array(this.memory.buffer, ptr, 1)[0]!;
        const values = Array.from(new Float32Array(this.memory.buffer, ptr + 4, count));
        const live = this.x.confu_modulated(this.engine, tap.slot);
        const pairs = new Float32Array(this.memory.buffer, live, 1)[0]!;
        return { block: tap.block, values, modulated: Array.from(new Float32Array(this.memory.buffer, live + 4, 2 * pairs)) };
      });
      this.post({
        type: 'telemetry',
        signals,
        heads,
        sounds,
        renderTime: (currentFrame + offset + n) / sampleRate,
        position: this.x.confu_position(this.engine),
        playing,
        controlQueue: { pending: this.queueLength, deferredBlocks: this.deferredBlocks, droppedEvents: this.x.confu_dropped_events(this.engine) },
        noteOns: this.noteOns,
      });
      this.noteOns.length = 0;
      this.lastPlaying = playing;
      this.framesSinceTelemetry = 0;
    }
  }
}

registerProcessor('confu', ConfuProcessor);
