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
  static async start(): Promise<EngineHost> {
    const context = new AudioContext({ latencyHint: 'interactive' });
    const [module] = await Promise.all([
      WebAssembly.compileStreaming(fetch(new URL('confu_web.wasm', document.baseURI))),
      context.audioWorklet.addModule(workletUrl),
    ]);
    const node = new AudioWorkletNode(context, 'confu', {
      numberOfInputs: 0,
      outputChannelCount: [2],
      processorOptions: { module },
    });
    const host = new EngineHost(context, node);
    await new Promise<void>((resolve) => {
      const first = (e: MessageEvent<FromWorklet>) => {
        if (e.data.type === 'ready') {
          node.port.removeEventListener('message', first);
          resolve();
        }
      };
      node.port.addEventListener('message', first);
    });
    node.connect(context.destination);
    await context.resume();
    return host;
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
  writeData(slot: number, offset: number, values: ArrayLike<number>): void {
    this.queue((e) => e.writeData(slot, offset, values));
  }
}
