// The engine host: boots the worklet and turns calls into control records.

import workletUrl from './worklet.ts?worker&url';
import engineWasmUrl from './wasm/confu_web.wasm?url';
import type { BlockId, DocumentUpdate } from './document';
import { MAX_SUBSCRIPTIONS, type EngineStartup, type FromWorklet, type SignalTap, type Telemetry, type ToWorklet } from './messages';
import { unpackTelemetry } from './telemetry-packet';
import { inputOutputTime, OutputTelemetry } from './output-telemetry';
import { PatchCompiler } from './patch-compiler';
import { TAKE_CHUNK_FRAMES, TAKE_POOL, TakeWriter, type TakeMessage } from './take';
import { Encoder } from './protocol';
import type { SamplePage } from './sample-transfer';

type MonitorTap = Omit<SignalTap, 'slot' | 'scope'> & { scope?: boolean };
type Audition = { timer: ReturnType<typeof setTimeout> | undefined; holds: number };
type RecordTarget = { pattern: number; step: number };
/** A note the engine's note repeat played, on the step it records to. */
export type RepeatHit = RecordTarget & { frame: number; pitch: number; velocity: number };
type EngineBinary = { module: WebAssembly.Module; bytes: ArrayBuffer };

export class AudioRecoveryError extends Error {}

type OrderedMessage =
  | (Extract<ToWorklet, { type: 'control' }> & { sent?: (error?: Error) => void })
  | Extract<ToWorklet, { type: 'load' }>;

// Leave headroom for the worklet's byte and batch caps. Oversized atomic
// document updates travel alone. Live loads wait for all older credit back.
const CONTROL_WINDOW_BATCHES = 8;
const CONTROL_WINDOW_BYTES = 192 * 1024;
const WAITING_PREVIEW_LIMIT = 32;
const WAITING_CONTROL_BATCHES = 64;
const WAITING_CONTROL_BYTES = 256 * 1024;
const RESPONSE_TIMEOUT_MS = 5_000;

function orderedBytes(message: OrderedMessage): number {
  return message.records.byteLength + (message.type === 'load' ? message.patch.byteLength : 0);
}

async function openAudioNode(context: AudioContext, processorOptions: EngineStartup): Promise<AudioWorkletNode> {
  const node = new AudioWorkletNode(context, 'confu', {
    numberOfInputs: 0,
    outputChannelCount: [2],
    processorOptions,
  });
  try {
    await new Promise<void>((resolve, reject) => {
      const timeout = setTimeout(() => finish(new Error('the audio thread did not respond')), 5_000);
      function finish(error?: Error): void {
        clearTimeout(timeout);
        node.port.onmessage = null;
        node.onprocessorerror = null;
        if (error) reject(error);
        else resolve();
      }
      node.port.onmessage = (event: MessageEvent<FromWorklet>) => {
        if (event.data.type === 'ready') finish();
        if (event.data.type === 'error') finish(new Error(event.data.message));
      };
      node.onprocessorerror = () => finish(new Error('the engine failed to start on the audio thread'));
    });
    return node;
  } catch (error) {
    node.port.close();
    throw error;
  }
}

/** Seconds without a reported underrun before shed analysis returns. */
const SHED_RECOVERY_SECONDS = 15;

/** Chrome's playback statistics (146+); other browsers leave it undefined. */
interface PlaybackStats { underrunEvents: number }

export class EngineHost {
  private records = new Encoder();
  private flushQueued = false;
  private readonly pending = new Map<number, { resolve: () => void; reject: (e: Error) => void }>();
  private readonly ordered: OrderedMessage[] = [];
  private waitingBytes = 0;
  private readonly inFlight = new Map<number, number>();
  private inFlightBytes = 0;
  private responseTimer: ReturnType<typeof setTimeout> | undefined;
  private sendingLoad: number | undefined;
  private ticket = 0;
  private loadId = 0;
  private acknowledgedLoad = 0;
  private nodeDisconnected = false;
  private slots: Record<BlockId, number> = {};
  private subscriptions: MonitorTap[] = [];
  private readonly output = new OutputTelemetry();
  private readonly lifecycle = new AbortController();
  private readonly auditions = new Map<BlockId, Map<number, Audition>>();
  /** Note repeat grids (ticks) and patterns by block; re-sent to slots a new patch creates. */
  private readonly repeats = new Map<BlockId, [interval: number, pattern: number]>();
  private samplePageId = 0;
  private sampleReply: { id: number; finish(status: number): void } | undefined;
  private readonly residentSamples = new Set<string>();
  private recordId = 0;
  private readonly recordRequests = new Map<number, (target?: RecordTarget) => void>();
  private readonly hitRequests = new Map<number, (hits?: number[]) => void>();
  private underruns = 0;
  private lastUnderrun = -Infinity;
  /** Spectrum and non-master scopes are paused after reported underruns. */
  private shedding = false;
  onError: ((error: Error) => void) | null = null;
  onWarning: ((message: string) => void) | null = null;
  onStateChange: ((state: AudioContextState) => void) | null = null;
  telemetry: ((t: Telemetry) => void) | null = null;

  private constructor(
    private readonly context: AudioContext,
    private readonly node: AudioWorkletNode,
    private readonly compiler?: PatchCompiler,
    private readonly binary?: EngineBinary,
  ) {
    node.port.onmessage = (e: MessageEvent<FromWorklet>) => this.receive(e.data);
    const watch = setInterval(() => this.watchUnderruns(), 1000);
    this.lifecycle.signal.addEventListener('abort', () => clearInterval(watch));
  }

  /** Dropouts the browser reported since audio started, where it reports them. */
  get underrunEvents(): number {
    return this.underruns;
  }

  /** Display analysis is paused to give the audio thread headroom. */
  get sheddingAnalysis(): boolean {
    return this.shedding;
  }

  // Audio first: the first thing an overloaded audio thread gives up is
  // analysis the player only sees. Sound quality is never shed here.
  private watchUnderruns(): void {
    const stats = (this.context as AudioContext & { playbackStats?: PlaybackStats }).playbackStats;
    const events = stats?.underrunEvents;
    if (typeof events !== 'number') return;
    const now = this.context.currentTime;
    if (events > this.underruns) {
      this.underruns = events;
      this.lastUnderrun = now;
      if (!this.shedding) this.setShedding(true);
    } else if (this.shedding && now - this.lastUnderrun > SHED_RECOVERY_SECONDS) {
      this.setShedding(false);
    }
  }

  private setShedding(on: boolean): void {
    this.shedding = on;
    if (on) this.onWarning?.('Audio dropouts reported: spectrum and track scopes are paused.');
    if (this.pending.size === 0) this.post({ type: 'signals', taps: this.taps(this.slots) });
  }

  /** Boots audio. Call from a user gesture (browsers require one). */
  static async start(progress: (step: string) => void = () => {}): Promise<EngineHost> {
    // iOS: play as media, so the ring/silent switch does not mute us
    // (Safari 16.4+; ignored elsewhere). Must precede the context.
    const session = (navigator as Navigator & { audioSession?: { type: string } }).audioSession;
    if (session) session.type = 'playback';
    const context = new AudioContext({ latencyHint: 'interactive' });
    // iOS only honours a resume made inside the gesture, before any await.
    const resumed = context.resume().catch(() => {});
    try {
      progress('loading engine…');
      const [engine] = await Promise.all([
        fetch(new URL(engineWasmUrl, document.baseURI)).then(async (r) => {
          if (!r.ok) throw new Error(`engine: HTTP ${r.status}`);
          const bytes = await r.arrayBuffer();
          return { bytes, module: await WebAssembly.compile(bytes) };
        }),
        context.audioWorklet.addModule(workletUrl),
      ]);
      progress('starting audio thread…');
      // Some browser versions cannot clone a compiled module into a worklet.
      // Keep the byte-based startup as a fallback for those versions.
      const host = await this.connect(context, engine);
      progress(`waiting for audio output (${context.state})…`);
      // Some environments never settle resume() without an output device.
      await Promise.race([resumed, new Promise((r) => setTimeout(r, 2_000))]);
      return host;
    } catch (error) {
      await context.close().catch(() => {});
      throw error;
    }
  }

  private static async connect(context: AudioContext, engine: EngineBinary): Promise<EngineHost> {
    const node = await openAudioNode(context, { module: engine.module })
      .catch(() => openAudioNode(context, { bytes: engine.bytes }));
    const host = new EngineHost(context, node, PatchCompiler.start(engine), engine);
    node.onprocessorerror = () => host.fail(new AudioRecoveryError('The audio processor stopped.'));
    node.connect(context.destination);
    host.keepAlive();
    return host;
  }

  /** Recreate a failed processor inside the already unlocked audio context. */
  async rebuild(): Promise<EngineHost> {
    if (!this.lifecycle.signal.aborted || this.context.state === 'closed' || !this.binary) {
      throw new Error('The previous audio context cannot be recovered.');
    }
    this.disconnectNode();
    try {
      return await EngineHost.connect(this.context, this.binary);
    } catch (error) {
      await this.context.close().catch(() => {});
      throw error;
    }
  }

  /**
   * Safari suspends or "interrupts" audio on calls, backgrounding and
   * device changes. Resume when the page is visible again, and on the next
   * touch (iOS needs a gesture).
   */
  private keepAlive(): void {
    const resume = () => {
      if (this.context.state !== 'running') void this.context.resume().catch(() => {});
    };
    const signal = this.lifecycle.signal;
    this.context.addEventListener('statechange', () => {
      const state = this.context.state;
      if (state !== 'running') this.output.clear();
      this.watchResponse();
      this.onStateChange?.(state);
    }, { signal });
    document.addEventListener('visibilitychange', () => document.visibilityState === 'visible' && resume(), { signal });
    document.addEventListener('pointerdown', resume, { capture: true, signal });
  }

  get audioState(): AudioContextState {
    return this.context.state;
  }

  private post(m: ToWorklet, transfer: Transferable[] = []): void {
    this.node.port.postMessage(m, transfer);
  }

  private sendOrdered(message: OrderedMessage): void {
    if (this.lifecycle.signal.aborted) {
      if (message.type === 'control') message.sent?.(new Error('audio engine is closed'));
      return;
    }
    const bytes = orderedBytes(message);
    if (message.type === 'control' && message.previewKey !== undefined) {
      const tail = this.ordered.at(-1);
      if (tail?.type === 'control' && tail.previewKey === message.previewKey) {
        const total = this.waitingBytes - orderedBytes(tail) + bytes;
        if (total <= WAITING_CONTROL_BYTES) {
          this.waitingBytes = total;
          this.ordered[this.ordered.length - 1] = message;
        }
        return;
      }
      if (this.ordered.length >= WAITING_PREVIEW_LIMIT || this.waitingBytes + bytes > WAITING_CONTROL_BYTES) return;
    }
    if (this.ordered.length && (this.ordered.length >= WAITING_CONTROL_BATCHES
        || this.waitingBytes + bytes > WAITING_CONTROL_BYTES)) {
      // Rebuild the graph and release momentary controls together. Dropping
      // individual ordered batches could leave a held note or punch behind.
      const error = new AudioRecoveryError('The audio control backlog exceeded its limit.');
      if (message.type === 'control') message.sent?.(error);
      this.fail(error);
      return;
    }
    this.ordered.push(message);
    this.waitingBytes += bytes;
    this.pumpControls();
  }

  private pumpControls(): void {
    if (this.lifecycle.signal.aborted || this.sendingLoad !== undefined) return;
    while (this.ordered.length) {
      const message = this.ordered[0]!;
      const bytes = message.records.length;
      if (message.type === 'load') {
        if (this.inFlight.size !== 0) return;
        this.ordered.shift();
        this.waitingBytes -= orderedBytes(message);
        this.sendingLoad = message.id;
        if (this.compiler) {
          void this.compiler.prepare(message.patch).then((prepared) => this.postLoad(message, prepared));
        } else this.postLoad(message);
        return;
      }
      if (this.inFlight.size >= CONTROL_WINDOW_BATCHES
          || (this.inFlight.size && this.inFlightBytes + bytes > CONTROL_WINDOW_BYTES)) return;
      this.ordered.shift();
      this.waitingBytes -= bytes;
      const ticket = ++this.ticket;
      this.inFlight.set(ticket, bytes);
      this.inFlightBytes += bytes;
      if (this.inFlight.size === 1) this.watchResponse();
      const { sent, ...control } = message;
      try {
        this.post({ ...control, ticket }, [control.records.buffer as ArrayBuffer]);
      } catch {
        const error = new AudioRecoveryError('The audio control batch could not be sent.');
        sent?.(error);
        this.fail(error);
        return;
      }
      sent?.();
    }
  }

  private postLoad(message: Extract<OrderedMessage, { type: 'load' }>, prepared?: Uint8Array<ArrayBuffer>): void {
    if (this.lifecycle.signal.aborted || this.sendingLoad !== message.id) return;
    const patch = prepared ?? message.patch;
    const transfer = [patch.buffer];
    if (message.records.length) transfer.push(message.records.buffer as ArrayBuffer);
    try {
      this.post({ ...message, patch, prepared: prepared !== undefined }, transfer);
      this.watchResponse();
    } catch {
      this.fail(new AudioRecoveryError('The audio graph could not be sent.'));
    }
  }

  private receive(m: FromWorklet): void {
    if (m.type === 'telemetry') {
      try {
        if (m.graph === this.acknowledgedLoad) {
          const telemetry = unpackTelemetry(m);
          if (m.trips?.length) {
            const blocks = new Map(Object.entries(this.slots).map(([block, slot]) => [slot, Number(block)]));
            telemetry.tripped = m.trips.flatMap(({ slot, params }) => {
              const block = blocks.get(slot);
              return block === undefined ? [] : [{ block, params }];
            });
          }
          this.output.push(telemetry);
          this.telemetry?.(telemetry);
        }
      } finally {
        if (!this.lifecycle.signal.aborted) {
          this.post({ type: 'recycleTelemetry', buffer: m.buffer }, [m.buffer]);
        }
      }
    } else if (m.type === 'samplePage') {
      if (this.sampleReply?.id === m.id) this.sampleReply.finish(m.status);
    } else if (m.type === 'recordTarget') {
      this.recordRequests.get(m.id)?.(m.target < 0 ? undefined : {
        pattern: m.target >>> 8, step: m.target & 255,
      });
    } else if (m.type === 'repeatHits') {
      this.hitRequests.get(m.id)?.(m.hits);
    } else if (m.type === 'controlsDrained') {
      const before = this.inFlight.size;
      for (const [ticket, bytes] of this.inFlight) {
        if (ticket > m.ticket) break;
        this.inFlight.delete(ticket);
        this.inFlightBytes -= bytes;
      }
      if (this.inFlight.size !== before) this.watchResponse();
      this.pumpControls();
    } else if (m.type === 'warning') {
      this.onWarning?.(m.message);
    } else if (m.type === 'loaded' || m.type === 'error') {
      if (m.id === undefined) {
        if (m.type === 'error') this.fail(new Error(m.message));
        return;
      }
      const load = this.pending.get(m.id);
      if (!load) return;
      if (m.type === 'error') {
        this.fail(new AudioRecoveryError(m.message));
        return;
      }
      this.pending.delete(m.id);
      this.watchResponse();
      this.sendingLoad = undefined;
      this.acknowledgedLoad = m.id;
      this.output.clear();
      load.resolve();
      this.pumpControls();
    }
  }

  /** Reads the newest frame due at the audio output. */
  readOutputTelemetry(): Telemetry | undefined {
    return this.output.read(this.context, performance.now());
  }

  recordTarget(block: BlockId, timestamp: number): Promise<RecordTarget | undefined> {
    const slot = this.slots[block];
    const graph = this.acknowledgedLoad;
    const time = inputOutputTime(this.context, timestamp, performance.now());
    if (slot === undefined || graph !== this.loadId || time === undefined ||
        this.lifecycle.signal.aborted || this.recordRequests.size >= 64) return Promise.resolve(undefined);
    const id = ++this.recordId;
    return new Promise((resolve) => {
      const finish = (target?: RecordTarget) => {
        clearTimeout(timeout);
        this.recordRequests.delete(id);
        resolve(graph === this.loadId ? target : undefined);
      };
      const timeout = setTimeout(finish, 1000);
      this.recordRequests.set(id, finish);
      this.post({ type: 'recordTarget', id, graph, slot, frame: Math.floor(time * this.context.sampleRate) });
    });
  }

  /** The audio frame of an input event's `timestamp` (see `recordTarget`). */
  frameAt(timestamp: number): number | undefined {
    const time = inputOutputTime(this.context, timestamp, performance.now());
    return time === undefined ? undefined : Math.floor(time * this.context.sampleRate);
  }

  /** The notes `instrument`'s note repeat played after audio frame `since`,
   * oldest first, each on the step of sequencer `lane` it records to. Notes
   * whose step is not decided yet come in a later call. */
  repeatHits(instrument: BlockId, lane: BlockId, since: number): Promise<RepeatHit[] | undefined> {
    const slot = this.slots[instrument];
    const seq = this.slots[lane];
    const graph = this.acknowledgedLoad;
    if (slot === undefined || seq === undefined || graph !== this.loadId ||
        this.lifecycle.signal.aborted || this.hitRequests.size >= 16) return Promise.resolve(undefined);
    const id = ++this.recordId;
    return new Promise((resolve) => {
      const finish = (flat?: number[]) => {
        clearTimeout(timeout);
        this.hitRequests.delete(id);
        if (!flat || graph !== this.loadId) { resolve(undefined); return; }
        const hits: RepeatHit[] = [];
        for (let i = 0; i + 4 < flat.length; i += 5) {
          hits.push({ frame: flat[i]!, pattern: flat[i + 1]!, step: flat[i + 2]!, pitch: flat[i + 3]!, velocity: flat[i + 4]! });
        }
        resolve(hits);
      };
      const timeout = setTimeout(finish, 1000);
      this.hitRequests.set(id, finish);
      this.post({ type: 'repeatHits', id, graph, slot, seq, since });
    });
  }

  private fail(error: Error): void {
    if (this.lifecycle.signal.aborted) return;
    this.lifecycle.abort();
    this.compiler?.close();
    this.clearAuditions();
    for (const finish of this.recordRequests.values()) finish();
    this.sampleReply?.finish(1);
    for (const pending of this.pending.values()) pending.reject(error);
    this.pending.clear();
    this.clearOrdered(error);
    this.inFlight.clear();
    clearTimeout(this.responseTimer);
    this.disconnectNode();
    this.onError?.(error);
  }

  async close(): Promise<void> {
    this.lifecycle.abort();
    this.compiler?.close();
    this.clearAuditions();
    for (const finish of this.recordRequests.values()) finish();
    this.sampleReply?.finish(1);
    const error = new Error('audio engine closed');
    for (const pending of this.pending.values()) pending.reject(error);
    this.pending.clear();
    this.clearOrdered(error);
    this.inFlight.clear();
    clearTimeout(this.responseTimer);
    this.disconnectNode();
    if (this.context.state !== 'closed') await this.context.close();
  }

  private disconnectNode(): void {
    if (this.nodeDisconnected) return;
    this.nodeDisconnected = true;
    this.node.onprocessorerror = null;
    this.node.port.onmessage = null;
    this.node.disconnect();
    this.node.port.close();
  }

  private clearOrdered(error: Error): void {
    this.waitingBytes = 0;
    for (const message of this.ordered.splice(0)) {
      if (message.type === 'control') message.sent?.(error);
    }
  }

  private watchResponse(): void {
    clearTimeout(this.responseTimer);
    if (this.context.state === 'running' && (this.inFlight.size || this.pending.size)) {
      this.responseTimer = setTimeout(() => {
        if (this.context.state === 'running') {
          this.fail(new AudioRecoveryError('The audio thread did not acknowledge an update.'));
        }
      }, RESPONSE_TIMEOUT_MS);
    }
  }

  /**
   * Records the next `bars` bars of stereo output, from the next bar line of
   * the engine clock, as a 24-bit WAV. `stop` ends it early and keeps what was
   * recorded; so do a stopped transport and a new song. `bar` reports each
   * completed bar. Resolves undefined if nothing was recorded.
   */
  take(bars: number, bar?: (count: number) => void): { done: Promise<{ wav: Blob; dropped: number } | undefined>; stop: () => void } {
    const rate = this.context.sampleRate;
    const { port1, port2 } = new MessageChannel();
    const writer = new TakeWriter();
    const buffers = Array.from({ length: TAKE_POOL }, () => new Float32Array(2 * TAKE_CHUNK_FRAMES));
    let count = 0;
    const done = new Promise<{ wav: Blob; dropped: number } | undefined>((resolve, reject) => {
      const signal = this.lifecycle.signal;
      const closed = () => { port1.close(); reject(new Error('audio engine is closed')); };
      signal.addEventListener('abort', closed, { once: true });
      port1.onmessage = (event: MessageEvent<TakeMessage>) => {
        const m = event.data;
        if (m.type === 'chunk') {
          writer.push(m.samples, m.frames);
          port1.postMessage(m.samples, [m.samples.buffer]);
        } else if (m.type === 'bar') {
          writer.bar(m.frame);
          bar?.(++count);
        } else {
          signal.removeEventListener('abort', closed);
          port1.close();
          const wav = writer.finish(rate);
          resolve(wav && { wav, dropped: m.dropped / rate });
        }
      };
    });
    this.post({ type: 'take', bars, buffers, reply: port2 }, [port2, ...buffers.map((b) => b.buffer)]);
    return { done, stop: () => this.post({ type: 'takeStop' }) };
  }

  /** Replaces the patch. A live edit (the patch has `carry`) keeps the transport
   * and the surviving modules running; otherwise the engine starts fresh and
   * stops. Any records belong to the new graph. */
  private load(patch: object, records: Uint8Array<ArrayBuffer>, taps: SignalTap[]): Promise<void> {
    if (this.lifecycle.signal.aborted) return Promise.reject(new Error('audio engine is closed'));
    this.flush();
    const bytes = new TextEncoder().encode(JSON.stringify(patch));
    const id = ++this.loadId;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      if (this.pending.size === 1 && !this.inFlight.size) this.watchResponse();
      this.sendOrdered({ type: 'load', id, patch: bytes, live: 'carry' in patch, records, taps });
    });
  }

  /** Consumes the update from the Rust document in call order. */
  async applyDocumentUpdate(update: DocumentUpdate): Promise<void> {
    if (this.lifecycle.signal.aborted) throw new Error('audio engine is closed');
    if (update.kind === 'patch') {
      // The port is ordered: records queued before this flush reach the old
      // graph, and everything addressed after it must use the new slots, even
      // before the worklet acknowledges the patch.
      const loading = this.load(update.patch, update.records.slice(), this.taps(update.slots));
      const pairs = 'carry' in update.patch && Array.isArray(update.patch.carry) ? update.patch.carry : [];
      const carry = new Map<number, number>(pairs);
      for (const [block, pitches] of this.auditions) {
        const from = this.slots[block];
        const to = update.slots[block];
        if (from !== undefined && to !== undefined && carry.get(from) === to) continue;
        this.clearAudition(block, pitches);
      }
      this.slots = update.slots;
      for (const [block, [interval, pattern]] of this.repeats) {
        const slot = this.slots[block];
        if (slot !== undefined) this.queue((e) => e.repeat(slot, interval, pattern));
      }
      await loading;
      await this.hydrateSamples(update.patch);
      if (this.pending.size === 0) this.post({ type: 'signals', taps: this.taps(this.slots) });
    } else if (update.records.length) {
      this.flush();
      const records = update.records.slice();
      // Keep at most one waiting document update in the host. The workspace
      // owns and bounds later edits until credit lets this batch leave.
      await new Promise<void>((resolve, reject) => {
        this.sendOrdered({
          type: 'control', records, sent: (error) => error ? reject(error) : resolve(),
        });
      });
    }
  }

  /** Current engine address of a stable block, once the patch is acknowledged. */
  slot(block: BlockId): number | undefined {
    return this.slots[block];
  }

  /** Select audio taps and sequencer note-on taps by stable block ID. */
  monitor(blocks: MonitorTap[]): void {
    const seen = new Set<BlockId>();
    this.subscriptions = [];
    for (const tap of blocks) {
      if (seen.has(tap.block)) continue;
      seen.add(tap.block);
      this.subscriptions.push({ ...tap });
      if (this.subscriptions.length === MAX_SUBSCRIPTIONS) break;
    }
    if (this.pending.size === 0) this.post({ type: 'signals', taps: this.taps(this.slots) });
  }

  private taps(slots: Record<BlockId, number>): SignalTap[] {
    return this.subscriptions.flatMap(({ block, scope = false, spectrum = false, noteOns = false, sound = false, master = false, gainReduction = false, channels = false }) => {
      const slot = slots[block];
      if (slot === undefined) return [];
      const shed = this.shedding;
      return [{ block, slot, scope: scope && !(shed && !master), spectrum: spectrum && !shed, noteOns, sound, master, gainReduction, channels }];
    });
  }

  /** Queues records; they are sent together at the end of this task. */
  private queue(write: (e: Encoder) => void): void {
    if (this.lifecycle.signal.aborted) return;
    write(this.records);
    if (this.records.size > WAITING_CONTROL_BYTES) {
      this.records = new Encoder();
      this.fail(new AudioRecoveryError('The audio control batch exceeded its limit.'));
      return;
    }
    if (!this.flushQueued) {
      this.flushQueued = true;
      queueMicrotask(() => this.flush());
    }
  }

  private flush(): void {
    this.flushQueued = false;
    if (this.lifecycle.signal.aborted || this.records.size === 0) return;
    const records = this.records.take();
    this.sendOrdered({ type: 'control', records });
  }

  play(): void {
    this.queue((e) => e.play());
  }
  /** Clicks `beats` beats, then starts playback on the next beat. */
  countIn(beats: number): void {
    this.queue((e) => e.countIn(beats));
  }
  /** Clicks every beat while playing. Runtime only, never saved. */
  /** Retriggers the block's held live notes every `interval` ticks on the
   * engine clock (0 is off), all together or as arpeggio `pattern`. */
  setRepeat(block: BlockId, interval: number, pattern = 0): void {
    if (interval > 0) this.repeats.set(block, [interval, pattern]);
    else this.repeats.delete(block);
    const slot = this.slots[block];
    if (slot !== undefined) this.queue((e) => e.repeat(slot, interval, pattern));
  }

  setClick(on: boolean): void {
    this.queue((e) => e.click(on));
  }
  stop(): void {
    this.releaseAuditions();
    this.queue((e) => e.stop());
  }
  /** Kills every sound at once: stops, then the worklet fades out and
   * clears voices, tails, delay lines and held repeats. */
  silence(): void {
    this.stop();
    if (!this.lifecycle.signal.aborted) this.post({ type: 'silence' });
  }
  seek(tick: number): void {
    this.queue((e) => e.seek(tick));
  }
  setParam(slot: number, param: number, value: number): void {
    this.queue((e) => e.setParam(slot, param, value));
  }
  /** An in-progress knob movement. The release sends a committed edit. */
  previewParam(slot: number, param: number, value: number): void {
    if (this.lifecycle.signal.aborted) return;
    this.flush();
    const records = new Encoder().setParam(slot, param, value).take();
    this.sendOrdered({ type: 'control', records, previewKey: slot * 65536 + param });
  }

  private async hydrateSamples(patch: object): Promise<void> {
    const assets = (patch as { assets?: Record<string, number> }).assets ?? {};
    for (const hash of this.residentSamples) if (!(hash in assets)) this.residentSamples.delete(hash);
    for (const [hash, bytes] of Object.entries(assets)) {
      if (this.residentSamples.has(hash)) continue;
      const { loadSampleAudio } = await import('./sample-transfer');
      if (await loadSampleAudio(hash, bytes, (page) => this.sendSamplePage(page), (message) => this.onWarning?.(message))) {
        this.residentSamples.add(hash);
      }
    }
  }

  private sendSamplePage(page: SamplePage): Promise<number> {
    if (this.lifecycle.signal.aborted || this.sampleReply) return Promise.resolve(1);
    const id = ++this.samplePageId;
    return new Promise((resolve) => {
      const finish = (status: number) => {
        clearTimeout(timeout);
        this.sampleReply = undefined;
        resolve(status);
      };
      const timeout = setTimeout(() => finish(1), RESPONSE_TIMEOUT_MS);
      this.sampleReply = { id, finish };
      this.post({ type: 'samplePage', id, page }, page.operation === 'commit' ? [] : [page.bytes.buffer]);
    });
  }

  /** Audition by stable block ID so note-off follows a live move. */
  audition(block: BlockId, pitch: number, velocity: number, gateMs?: number): void {
    const slot = this.slots[block];
    if (slot === undefined || this.lifecycle.signal.aborted) return;
    if (gateMs === undefined) {
      this.queue((e) => e.note(slot, true, pitch, velocity));
      return;
    }
    pitch = Math.fround(pitch);
    const note = this.liveNote(block, slot, pitch, velocity);
    if (!note.holds && note.timer !== undefined) this.queue((e) => e.note(slot, true, pitch, velocity));
    clearTimeout(note.timer);
    note.timer = setTimeout(() => {
      note.timer = undefined;
      this.releaseNote(block, pitch, note);
    }, gateMs);
  }

  /** Hold a live pitch until its last owner releases it. */
  holdNote(block: BlockId, pitch: number, velocity: number): (() => void) | undefined {
    const slot = this.slots[block];
    if (slot === undefined || this.lifecycle.signal.aborted) return;
    pitch = Math.fround(pitch);
    const note = this.liveNote(block, slot, pitch, velocity);
    note.holds++;
    let held = true;
    return () => {
      if (!held) return;
      held = false;
      note.holds--;
      this.releaseNote(block, pitch, note);
    };
  }

  private liveNote(block: BlockId, slot: number, pitch: number, velocity: number): Audition {
    let pitches = this.auditions.get(block);
    if (!pitches) {
      pitches = new Map();
      this.auditions.set(block, pitches);
    }
    let note = pitches.get(pitch);
    if (!note) {
      note = { holds: 0, timer: undefined };
      pitches.set(pitch, note);
      this.queue((e) => e.note(slot, true, pitch, velocity));
    }
    return note;
  }

  private releaseNote(block: BlockId, pitch: number, note: Audition): void {
    const pitches = this.auditions.get(block);
    if (note.holds || note.timer !== undefined || pitches?.get(pitch) !== note) return;
    pitches.delete(pitch);
    if (!pitches.size) this.auditions.delete(block);
    const slot = this.slots[block];
    if (slot !== undefined) this.queue((e) => e.note(slot, false, pitch, 0));
  }

  releaseAuditions(): void {
    for (const [block, pitches] of this.auditions) {
      const slot = this.slots[block];
      if (slot !== undefined) {
        for (const pitch of pitches.keys()) this.queue((e) => e.note(slot, false, pitch, 0));
      }
      this.clearAudition(block, pitches);
    }
  }

  private clearAudition(block: BlockId, pitches: Map<number, Audition>): void {
    for (const note of pitches.values()) clearTimeout(note.timer);
    this.auditions.delete(block);
  }

  private clearAuditions(): void {
    for (const [block, pitches] of this.auditions) this.clearAudition(block, pitches);
  }
  /** Sets a param on the sample the playhead reaches `tick`. */
  setParamAt(slot: number, param: number, value: number, tick: number): void {
    this.queue((e) => e.setParamAt(slot, param, value, tick));
  }
}
