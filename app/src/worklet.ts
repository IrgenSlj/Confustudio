// The audio thread: runs the WASM engine one render quantum at a time.
//
// Control transactions are applied in port order between engine blocks.
// A patch load is an ordering barrier for records addressed to the old graph.

import {
  CHANNEL_METERS, CHANNEL_VALUES,
  DISPLAY_METRICS, type EngineStartup, type FromWorklet, MAX_SIGNAL_TAPS, MAX_SUBSCRIPTIONS,
  SCOPE_VALUES, SPECTRUM_BANDS, TAP_FLAGS, type SignalTap, TELEMETRY_EVERY,
  type TelemetryPacket, type ToWorklet,
} from './messages';
import { TakeRecorder } from './take';
import { applySamplePage, type SampleExports } from './sample-transfer';
import { TELEMETRY_BYTES, TELEMETRY_HEADER } from './telemetry-packet';

interface Exports extends SampleExports {
  memory: WebAssembly.Memory;
  confu_create(sampleRate: number, maxBlock: number): number;
  confu_buffer(e: number, len: number): number;
  confu_load_patch(e: number, len: number): number;
  confu_load_prepared(e: number, len: number): number;
  confu_error_ptr(e: number): number;
  confu_error_len(e: number): number;
  confu_apply(e: number, len: number): number;
  confu_process(e: number, frames: number): number;
  confu_output_ptr(e: number, channel: number): number;
  confu_position(e: number): number;
  confu_click_ptr(e: number): number;
  confu_counting_in(e: number): number;
  confu_record_target(e: number, slot: number, framesBack: number): number;
  confu_repeat_hits(e: number, slot: number, seq: number, sinceBack: number): number;
  confu_hits_ptr(e: number): number;
  confu_reset(e: number): void;
  confu_capture_clock(e: number): number;
  confu_emitted_note_on(e: number, slot: number): number;
  confu_dropped_events(e: number): number;
  confu_trips(e: number): number;
  confu_slot_count(e: number): number;
  confu_take_trip(e: number, slot: number): number;
  confu_clean_params(e: number, slot: number): number;
  confu_clean_count(e: number, slot: number): number;
  confu_display_tap(e: number, index: number, block: number, slot: number, flags: number): void;
  confu_display_due(e: number): number;
  confu_display_frame(e: number, index: number): number;
  confu_telemetry(e: number, slot: number): number;
  confu_modulated(e: number, slot: number): number;
}

const BLOCK = 128;
const TELEMETRY_FRAMES = BLOCK * TELEMETRY_EVERY;
// Frames the output ramps over when the engine stops short: about 1.3 ms
// at 48 kHz, long enough to remove the step and shorter than one block.
const FADE_FRAMES = 64;
const CONTROL_BATCHES_PER_BLOCK = 16;
const CONTROL_BYTES_PER_BLOCK = 12 * 1024;
const MAX_QUEUED_BATCHES = 128;
const MAX_QUEUED_BYTES = 256 * 1024;
// Reserve part of the ordered queue for committed edits and releases.
const PREVIEW_BATCH_LIMIT = MAX_QUEUED_BATCHES - CONTROL_BATCHES_PER_BLOCK;
const PREVIEW_BYTE_LIMIT = MAX_QUEUED_BYTES - CONTROL_BYTES_PER_BLOCK;

const TELEMETRY_BUFFERS = 4;

// Audio QA builds reserve the right output for a -18 dBFS pilot. It
// advances on the worklet clock even when the song transport is stopped.
const pilot = import.meta.env.MODE === 'audio-qa'
  ? Float32Array.from({ length: sampleRate }, (_, i) => 0.125 * Math.sin(2 * Math.PI * 3_000 * i / sampleRate))
  : undefined;

class PacketBuffer {
  readonly words: Uint32Array<ArrayBuffer>;
  readonly floats: Float32Array<ArrayBuffer>;
  readonly message: TelemetryPacket;
  readonly transfer: [ArrayBuffer];

  constructor(buffer = new ArrayBuffer(TELEMETRY_BYTES)) {
    this.words = new Uint32Array(buffer);
    this.floats = new Float32Array(buffer);
    this.message = {
      type: 'telemetry', buffer, graph: 0, renderTime: 0, position: 0, playing: false, countingIn: false, skipped: 0,
    };
    this.transfer = [buffer];
  }
}

class ConfuProcessor extends AudioWorkletProcessor {
  private x: Exports;
  private engine: number;
  private readonly take = new TakeRecorder();
  private readonly queue = new Array<Uint8Array | undefined>(MAX_QUEUED_BATCHES);
  private readonly tickets: number[] = new Array(MAX_QUEUED_BATCHES).fill(0);
  private readonly drained: Extract<FromWorklet, { type: 'controlsDrained' }> = { type: 'controlsDrained', ticket: 0 };
  private pendingLoad: number | undefined;
  private readonly previewKeys = new Int32Array(MAX_QUEUED_BATCHES).fill(-1);
  private coalescedPreviews = 0;
  private droppedPreviews = 0;
  private queueHead = 0;
  private queueLength = 0;
  private queuedBytes = 0;
  private deferredBlocks = 0;
  private rejectedBatches = 0;
  private nextWarningFrame = 0;
  private rejectedTicket = 0;
  private readonly taps: SignalTap[] = new Array(MAX_SIGNAL_TAPS);
  private readonly tapFlags = new Uint8Array(MAX_SIGNAL_TAPS);
  private readonly noteTaps: SignalTap[] = new Array(MAX_SUBSCRIPTIONS);
  private readonly soundTaps: SignalTap[] = new Array(MAX_SUBSCRIPTIONS);
  private readonly noteHits = new Uint8Array(MAX_SUBSCRIPTIONS);
  private tapCount = 0;
  private noteCount = 0;
  private soundCount = 0;
  private graphId = 0;
  private renderedEnd = 0;
  private skippedTelemetry = 0;
  private lastTrips = 0;
  private availablePackets = TELEMETRY_BUFFERS;
  private readonly packets: (PacketBuffer | undefined)[] =
    Array.from({ length: TELEMETRY_BUFFERS }, () => new PacketBuffer());
  private lastPlaying = false;
  private lastCounting = false;
  private framesSinceTelemetry = 0;
  /** The last sample the player heard on each side, the start of a fade. */
  private lastLeft = 0;
  private lastRight = 0;
  /** Frames the engine did not render since it started. */
  private shortFrames = 0;
  /** An engine fault, raised on the quantum after the fade-out. */
  private fault: unknown;
  /** Set by a silence request: the next block fades out, then the engine resets. */
  private silencing = false;
  private memory!: Uint8Array<ArrayBuffer>;
  private wasmFloats!: Float32Array<ArrayBuffer>;
  private left!: Float32Array<ArrayBuffer>;
  private right!: Float32Array<ArrayBuffer>;
  private click!: Float32Array<ArrayBuffer>;

  constructor(options: AudioWorkletNodeOptions) {
    super(options);
    const engine = options.processorOptions as EngineStartup;
    const module = 'module' in engine ? engine.module : new WebAssembly.Module(engine.bytes);
    this.x = new WebAssembly.Instance(module, {}).exports as unknown as Exports;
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
    this.wasmFloats = new Float32Array(buffer);
    this.left = new Float32Array(buffer, this.x.confu_output_ptr(this.engine, 0), BLOCK);
    this.right = new Float32Array(buffer, this.x.confu_output_ptr(this.engine, 1), BLOCK);
    this.click = new Float32Array(buffer, this.x.confu_click_ptr(this.engine), BLOCK);
  }

  /** Copies bytes into the engine's input buffer; returns the length. */
  private put(bytes: Uint8Array): number {
    const ptr = this.x.confu_buffer(this.engine, bytes.length);
    this.refreshViews();
    this.memory.set(bytes, ptr);
    return bytes.length;
  }

  private monitor(taps: SignalTap[]): void {
    const previous = this.tapCount;
    this.tapCount = this.noteCount = this.soundCount = 0;
    this.noteHits.fill(0);
    for (let i = 0; i < Math.min(taps.length, MAX_SUBSCRIPTIONS); i++) {
      const tap = taps[i]!;
      if (tap.sound) this.soundTaps[this.soundCount++] = tap;
      if (tap.noteOns) this.noteTaps[this.noteCount++] = tap;
      else if (this.tapCount < MAX_SIGNAL_TAPS) {
        const index = this.tapCount++;
        const flags = (tap.scope ? TAP_FLAGS.scope : 0) | (tap.master ? TAP_FLAGS.master : 0)
          | (tap.gainReduction ? TAP_FLAGS.reduction : 0) | (tap.spectrum ? TAP_FLAGS.spectrum : 0)
          | (tap.channels ? TAP_FLAGS.channels : 0);
        this.taps[index] = tap;
        this.tapFlags[index] = flags;
        this.x.confu_display_tap(this.engine, index, tap.block, tap.slot, flags);
      }
    }
    for (let i = this.tapCount; i < previous; i++) this.x.confu_display_tap(this.engine, i, 0, 0xffffffff, 0);
  }

  private receive(m: ToWorklet): void {
    if (m.type === 'control') {
      this.enqueueControls(m.records, m.previewKey, m.ticket);
    } else if (m.type === 'samplePage') {
      const status = applySamplePage(this.x, this.engine, m.page, (bytes) => this.put(bytes));
      this.post({ type: 'samplePage', id: m.id, status });
    } else if (m.type === 'recordTarget') {
      const back = this.renderedEnd - m.frame;
      const target = m.graph === this.graphId && back > 0 && back <= 2 * sampleRate
        ? this.x.confu_record_target(this.engine, m.slot, back) : -1;
      this.post({ type: 'recordTarget', id: m.id, target });
    } else if (m.type === 'silence') {
      this.silencing = true;
    } else if (m.type === 'repeatHits') {
      const end = this.renderedEnd;
      const n = m.graph === this.graphId && end > 0
        ? this.x.confu_repeat_hits(this.engine, m.slot, m.seq, Math.max(0, end - m.since)) : 0;
      const hits = Array.from(new Float64Array(this.x.memory.buffer, this.x.confu_hits_ptr(this.engine), n * 5));
      for (let i = 0; i < hits.length; i += 5) hits[i] = end - hits[i]!;
      this.post({ type: 'repeatHits', id: m.id, hits });
    } else if (m.type === 'signals') {
      this.monitor(m.taps);
    } else if (m.type === 'recycleTelemetry') {
      if (m.buffer.byteLength === TELEMETRY_BYTES && this.availablePackets < TELEMETRY_BUFFERS) {
        this.packets[this.availablePackets++] = new PacketBuffer(m.buffer);
      }
    } else if (m.type === 'take') {
      this.take.start(m.bars, m.buffers, m.reply);
    } else if (m.type === 'takeStop') {
      this.take.stop();
    } else if (m.type === 'load') {
      // The sender waits for old-graph credits before replacing the graph.
      // Keep that drain under the normal per-block control budget.
      if (this.queueLength || this.pendingLoad !== undefined) {
        this.post({ type: 'error', id: m.id, message: 'Audio controls must drain before changing the graph.' });
        return;
      }
      const size = this.put(m.patch);
      const result = m.prepared ? this.x.confu_load_prepared(this.engine, size) : this.x.confu_load_patch(this.engine, size);
      if (result === 0) {
        if (!m.live) {
          this.take.stop();
        }
        this.enqueueControls(m.records);
        this.monitor(m.taps);
        this.framesSinceTelemetry = TELEMETRY_FRAMES;
        this.graphId = m.id;
        if (this.queueLength) this.pendingLoad = m.id;
        else this.post({ type: 'loaded', id: m.id });
      } else {
        const bytes = new Uint8Array(
          this.x.memory.buffer,
          this.x.confu_error_ptr(this.engine),
          this.x.confu_error_len(this.engine),
        );
        // No TextDecoder in worklet scope; error messages are ASCII.
        let message = '';
        for (let at = 0; at < bytes.length; at += 1024) {
          message += String.fromCharCode(...bytes.subarray(at, at + 1024));
        }
        this.post({ type: 'error', id: m.id, message });
      }
    }
  }

  private rejectControls(message: string): void {
    this.rejectedBatches++;
    if (currentFrame >= this.nextWarningFrame) {
      this.nextWarningFrame = currentFrame + sampleRate;
      this.post({ type: 'warning', message });
    }
  }

  private enqueueControls(records: Uint8Array, previewKey = -1, ticket = 0): void {
    if (!records.length) return;
    if (previewKey >= 0) {
      // Only replace the tail. A note, a commit, or another preview in
      // between can observe the earlier value.
      const tail = (this.queueHead + this.queueLength - 1 + MAX_QUEUED_BATCHES) % MAX_QUEUED_BATCHES;
      if (this.queueLength && this.previewKeys[tail] === previewKey
          && this.queue[tail]?.length === records.length) {
        this.queue[tail] = records;
        this.tickets[tail] = ticket;
        this.coalescedPreviews++;
        return;
      }
      if (this.queueLength >= PREVIEW_BATCH_LIMIT || this.queuedBytes + records.length > PREVIEW_BYTE_LIMIT) {
        this.droppedPreviews++;
        return;
      }
    }
    // One atomic transaction may exceed the backlog byte limit. The limit
    // prevents accumulating further work behind it before playback catches up.
    if (this.queueLength === MAX_QUEUED_BATCHES
        || (this.queueLength && this.queuedBytes + records.length > MAX_QUEUED_BYTES)) {
      // The host's credit window keeps normal traffic below this cap. If
      // an unmatched sender exceeds it, preserve the accepted batch order.
      this.rejectedTicket = Math.max(this.rejectedTicket, ticket);
      this.rejectControls('Audio control backlog exceeded. Playback continues.');
      return;
    }
    // Grow the reusable input buffer on receipt, outside the render callback.
    this.x.confu_buffer(this.engine, records.length);
    this.refreshViews();
    const index = (this.queueHead + this.queueLength++) % MAX_QUEUED_BATCHES;
    this.queue[index] = records;
    this.previewKeys[index] = previewKey;
    this.tickets[index] = ticket;
    this.queuedBytes += records.length;
  }

  private applyQueue(): void {
    let ticket = this.drained.ticket;
    let batches = 0;
    let bytes = 0;
    while (this.queueLength) {
      const records = this.queue[this.queueHead]!;
      // Apply whole transactions even when the first one exceeds the budget.
      if (batches && (batches === CONTROL_BATCHES_PER_BLOCK || bytes + records.length > CONTROL_BYTES_PER_BLOCK)) {
        this.deferredBlocks++;
        break;
      }
      ticket = Math.max(ticket, this.tickets[this.queueHead]!);
      this.queue[this.queueHead] = undefined;
      this.queueHead = (this.queueHead + 1) % MAX_QUEUED_BATCHES;
      this.queueLength--;
      this.queuedBytes -= records.length;
      // A WebAssembly i32 arrives in JS as a signed number.
      if (this.x.confu_apply(this.engine, this.put(records)) === -1) {
        if (this.pendingLoad !== undefined) {
          this.post({ type: 'error', id: this.pendingLoad, message: 'The new audio graph rejected its initial controls.' });
          this.pendingLoad = undefined;
        } else this.rejectControls('Invalid audio controls ignored. Playback continues.');
      }
      batches++;
      bytes += records.length;
    }
    if (!this.queueLength) {
      ticket = Math.max(ticket, this.rejectedTicket);
      this.rejectedTicket = 0;
    }
    if (ticket !== this.drained.ticket) {
      this.drained.ticket = ticket;
      this.post(this.drained);
    }
    if (!this.queueLength && this.pendingLoad !== undefined) {
      const id = this.pendingLoad;
      this.pendingLoad = undefined;
      this.post({ type: 'loaded', id });
    }
  }

  process(_inputs: Float32Array[][], outputs: Float32Array[][]): boolean {
    const out = outputs[0];
    const frames = out?.[0]?.length ?? BLOCK;
    // A trapped engine has unknown state: fade this quantum out, then raise
    // the error on the next one so the host's processor-error recovery runs
    // against silence instead of a step.
    if (this.fault !== undefined) throw this.fault;
    for (let offset = 0; offset < frames; offset += BLOCK) {
      try {
        this.applyQueue();
        const n = Math.min(frames - offset, BLOCK);
        this.render(n, out, offset);
        if (this.silencing) this.silence(out, offset, n);
      } catch (error) {
        this.fault = error ?? new Error('the engine faulted');
        this.fadeOut(out, offset, frames);
        break;
      }
    }
    if (pilot && out?.[1]) {
      const right = out[1];
      let phase = currentFrame % pilot.length;
      for (let i = 0; i < right.length; i++) {
        right[i] = pilot[phase++]!;
        if (phase === pilot.length) phase = 0;
      }
    }
    return true;
  }

  private render(frames: number, out: Float32Array[] | undefined, offset: number): void {
    const n = this.x.confu_process(this.engine, frames);
    this.refreshViews();
    if (n) this.renderedEnd = currentFrame + offset + n;
    const left = out?.[0];
    const right = out?.[1];
    // The metronome joins what the player hears here, after the program
    // was captured for a Keep take and never inside the master chain.
    const click = this.click;
    if (left) for (let i = 0; i < n; i++) left[offset + i] = this.left[i]! + click[i]!;
    if (right) for (let i = 0; i < n; i++) right[offset + i] = this.right[i]! + click[i]!;
    if (n) {
      this.lastLeft = left ? left[offset + n - 1]! : 0;
      this.lastRight = right ? right[offset + n - 1]! : 0;
    }
    if (n < frames) {
      this.shortFrames += frames - n;
      this.fadeOut(out, offset + n, offset + frames);
    }

    const barOffset = this.x.confu_capture_clock(this.engine);
    const playing = barOffset !== -2;
    this.take.push(this.left, this.right, n, barOffset);
    let hit = false;
    for (let i = 0; i < this.noteCount; i++) {
      if (this.x.confu_emitted_note_on(this.engine, this.noteTaps[i]!.slot)) {
        this.noteHits[i] = 1;
        hit = true;
      }
    }
    const display = this.x.confu_display_due(this.engine) === 1;
    const counting = this.x.confu_counting_in(this.engine) === 1;
    this.framesSinceTelemetry += n;
    if (this.framesSinceTelemetry >= TELEMETRY_FRAMES || playing !== this.lastPlaying
        || counting !== this.lastCounting || hit || display) {
      if (this.availablePackets) this.publishTelemetry(display, playing, counting, offset + n);
      else {
        this.skippedTelemetry++;
        this.noteHits.fill(0);
      }
      this.lastPlaying = playing;
      this.lastCounting = counting;
      this.framesSinceTelemetry = 0;
    }
  }

  /** Fades the block just rendered to zero, then clears every voice, tail
   * and delay line, so the kill neither clicks nor leaves anything ringing. */
  private silence(out: Float32Array[] | undefined, offset: number, n: number): void {
    for (const channel of out ?? []) {
      for (let i = 0; i < n; i++) channel[offset + i]! *= 1 - (i + 1) / n;
    }
    this.x.confu_reset(this.engine);
    this.lastLeft = 0;
    this.lastRight = 0;
    this.silencing = false;
  }

  /** Ramps from the last heard sample to silence over `[from, to)`. */
  private fadeOut(out: Float32Array[] | undefined, from: number, to: number): void {
    const left = out?.[0];
    const right = out?.[1];
    for (let i = from; i < to; i++) {
      const gain = Math.max(0, 1 - (i - from + 1) / FADE_FRAMES);
      if (left) left[i] = this.lastLeft * gain;
      if (right) right[i] = this.lastRight * gain;
    }
    if (to - from >= FADE_FRAMES) this.lastLeft = this.lastRight = 0;
    else {
      const gain = Math.max(0, 1 - (to - from) / FADE_FRAMES);
      this.lastLeft *= gain;
      this.lastRight *= gain;
    }
  }

  private publishTelemetry(display: boolean, playing: boolean, counting: boolean, quantumEnd: number): void {
    const index = --this.availablePackets;
    const packet = this.packets[index]!;
    this.packets[index] = undefined;
    const { message, words, floats } = packet;
    let at = TELEMETRY_HEADER;
    words[0] = display ? this.tapCount : 0;
    if (display) {
      for (let i = 0; i < this.tapCount; i++) {
        const flags = this.tapFlags[i]!;
        words[at++] = this.taps[i]!.block;
        words[at++] = flags;
        let src = this.x.confu_display_frame(this.engine, i) >>> 2;
        for (let j = 0; j < DISPLAY_METRICS; j++) floats[at++] = this.wasmFloats[src++]!;
        if (flags & TAP_FLAGS.scope) {
          for (let j = 0; j < SCOPE_VALUES; j++) floats[at++] = this.wasmFloats[src + j]!;
        }
        src += SCOPE_VALUES;
        if (flags & TAP_FLAGS.spectrum) {
          for (let j = 0; j < SPECTRUM_BANDS * 2; j++) floats[at++] = this.wasmFloats[src + j]!;
        }
        src += SPECTRUM_BANDS * 2;
        if (flags & TAP_FLAGS.channels) {
          for (let j = 0; j < CHANNEL_METERS * CHANNEL_VALUES; j++) floats[at++] = this.wasmFloats[src + j]!;
        }
      }
    }
    let count = 0;
    for (let i = 0; i < this.noteCount; i++) {
      if (this.noteHits[i]) {
        words[at++] = this.noteTaps[i]!.block;
        this.noteHits[i] = 0;
        count++;
      }
    }
    words[1] = count;
    count = 0;
    if (playing) {
      for (let i = 0; i < this.noteCount; i++) {
        const tap = this.noteTaps[i]!;
        const src = this.x.confu_telemetry(this.engine, tap.slot) >>> 2;
        if (this.wasmFloats[src]! < 3) continue;
        words[at++] = tap.block;
        for (let j = 1; j <= 3; j++) floats[at++] = this.wasmFloats[src + j]!;
        count++;
      }
    }
    words[2] = count;
    words[3] = this.soundCount;
    for (let i = 0; i < this.soundCount; i++) {
      const tap = this.soundTaps[i]!;
      const src = this.x.confu_telemetry(this.engine, tap.slot) >>> 2;
      const live = this.x.confu_modulated(this.engine, tap.slot) >>> 2;
      const values = this.wasmFloats[src]!;
      const modulated = this.wasmFloats[live]! * 2;
      words[at++] = tap.block;
      words[at++] = values;
      words[at++] = modulated;
      for (let j = 1; j <= values; j++) floats[at++] = this.wasmFloats[src + j]!;
      for (let j = 1; j <= modulated; j++) floats[at++] = this.wasmFloats[live + j]!;
    }
    words[4] = this.queueLength;
    words[5] = this.deferredBlocks;
    words[6] = this.x.confu_dropped_events(this.engine);
    words[7] = this.rejectedBatches;
    words[8] = this.coalescedPreviews;
    words[9] = this.droppedPreviews;
    words[10] = this.shortFrames;
    message.graph = this.graphId;
    message.renderTime = (currentFrame + quantumEnd) / sampleRate;
    message.position = this.x.confu_position(this.engine);
    message.playing = playing;
    message.countingIn = counting;
    message.skipped = this.skippedTelemetry;
    message.trips = undefined;
    const trips = this.x.confu_trips(this.engine);
    if (trips !== this.lastTrips) {
      // Rare: the guard silenced a slot. Report each slot once.
      this.lastTrips = trips;
      message.trips = [];
      for (let slot = 0, count = this.x.confu_slot_count(this.engine); slot < count; slot++) {
        if (!this.x.confu_take_trip(this.engine, slot)) continue;
        const at = this.x.confu_clean_params(this.engine, slot) >>> 2;
        const count = this.x.confu_clean_count(this.engine, slot);
        message.trips.push({ slot, params: Array.from(this.wasmFloats.subarray(at, at + count)) });
      }
    }
    this.port.postMessage(message, packet.transfer);
  }

}

registerProcessor('confu', ConfuProcessor);
