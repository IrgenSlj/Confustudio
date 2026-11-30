// The engine host: boots the worklet and turns calls into control records.

import workletUrl from './worklet.ts?worker&url';
import type { FromWorklet, ToWorklet } from './messages';
import { Encoder } from './protocol';

export interface Telemetry {
  position: number;
  playing: boolean;
  /** Peak since the previous message, per metered slot. */
  peaks: number[];
  /** Worst fraction of a block's time budget spent rendering; -1 if unknown. */
  load: number;
}

export class EngineHost {
  private records = new Encoder();
  private flushQueued = false;
  private pending: { resolve: () => void; reject: (e: Error) => void } | null = null;
  telemetry: ((t: Telemetry) => void) | null = null;

  private constructor(
    readonly context: AudioContext,
    private readonly node: AudioWorkletNode,
  ) {
    node.port.onmessage = (e: MessageEvent<FromWorklet>) => this.receive(e.data);
  }

  /** Boots audio. Call from a user gesture (browsers require one). */
  static async start(progress: (step: string) => void = () => {}): Promise<EngineHost> {
    // iOS: play as media, so the ring/silent switch does not mute us
    // (Safari 16.4+; ignored elsewhere). Must precede the context.
    const session = (navigator as Navigator & { audioSession?: { type: string } }).audioSession;
    if (session) session.type = 'playback';
    const context = new AudioContext({ latencyHint: 'interactive' });
    // iOS only honours a resume made inside the gesture, before any await.
    const resumed = context.resume();
    progress('loading engine…');
    const [bytes] = await Promise.all([
      fetch(new URL('confu_web.wasm', document.baseURI)).then((r) => {
        if (!r.ok) throw new Error(`engine: HTTP ${r.status}`);
        return r.arrayBuffer();
      }),
      context.audioWorklet.addModule(workletUrl),
    ]);
    // Bytes, not a compiled module: every engine can clone an ArrayBuffer
    // into the worklet, and compiling off the main thread is allowed.
    const node = new AudioWorkletNode(context, 'confu', {
      numberOfInputs: 0,
      outputChannelCount: [2],
      processorOptions: { bytes },
    });
    progress('starting audio thread…');
    const host = new EngineHost(context, node);
    await new Promise<void>((resolve, reject) => {
      node.onprocessorerror = () => reject(new Error('the engine failed to start on the audio thread'));
      const first = (e: MessageEvent<FromWorklet>) => {
        if (e.data.type === 'ready') resolve();
        if (e.data.type === 'error') reject(new Error(e.data.message));
        node.port.removeEventListener('message', first);
      };
      node.port.addEventListener('message', first);
    });
    node.connect(context.destination);
    progress(`waiting for audio output (${context.state})…`);
    // Without an output device resume() can stay pending forever. Carry on
    // after a moment: keepAlive retries on the next tap.
    await Promise.race([resumed, new Promise((r) => setTimeout(r, 2_000))]);
    host.keepAlive();
    return host;
  }

  /**
   * Safari suspends or "interrupts" audio on calls, backgrounding and
   * device changes. Resume when the page is visible again, and on the next
   * touch (iOS needs a gesture).
   */
  private keepAlive(): void {
    const resume = () => {
      if (this.context.state !== 'running') void this.context.resume();
    };
    document.addEventListener('visibilitychange', () => document.visibilityState === 'visible' && resume());
    document.addEventListener('pointerdown', resume, { capture: true });
  }

  private post(m: ToWorklet, transfer: Transferable[] = []): void {
    this.node.port.postMessage(m, transfer);
  }

  private receive(m: FromWorklet): void {
    if (m.type === 'telemetry') this.telemetry?.(m);
    else if (m.type === 'loaded') this.pending?.resolve();
    else if (m.type === 'error') this.pending?.reject(new Error(m.message));
    if (m.type === 'loaded' || m.type === 'error') this.pending = null;
  }

  /** Replaces the running patch (JSON `EnginePatch`). Stops the transport. */
  load(patch: object): Promise<void> {
    this.flush();
    const bytes = new TextEncoder().encode(JSON.stringify(patch));
    return new Promise((resolve, reject) => {
      this.pending = { resolve, reject };
      this.post({ type: 'load', patch: bytes }, [bytes.buffer]);
    });
  }

  /** Slots whose output peaks telemetry reports, in this order. */
  meter(slots: number[]): void {
    this.post({ type: 'meters', slots });
  }

  /** Queues records; they are sent together at the end of this task. */
  private queue(write: (e: Encoder) => void): void {
    write(this.records);
    if (!this.flushQueued) {
      this.flushQueued = true;
      queueMicrotask(() => this.flush());
    }
  }

  private flush(): void {
    this.flushQueued = false;
    if (this.records.size === 0) return;
    const records = this.records.take();
    this.post({ type: 'control', records }, [records.buffer]);
  }

  play(): void {
    this.queue((e) => e.play());
  }
  stop(): void {
    this.queue((e) => e.stop());
  }
  seek(tick: number): void {
    this.queue((e) => e.seek(tick));
  }
  tempo(bpm: number): void {
    this.queue((e) => e.tempo(bpm));
  }
  setParam(slot: number, param: number, value: number): void {
    this.queue((e) => e.setParam(slot, param, value));
  }
  note(slot: number, on: boolean, pitch: number, velocity = 0.8): void {
    this.queue((e) => e.note(slot, on, pitch, velocity));
  }
  /** Sets a param on the sample the playhead reaches `tick`. */
  setParamAt(slot: number, param: number, value: number, tick: number): void {
    this.queue((e) => e.setParamAt(slot, param, value, tick));
  }

  writeData(slot: number, offset: number, values: ArrayLike<number>): void {
    this.queue((e) => e.writeData(slot, offset, values));
  }
}
