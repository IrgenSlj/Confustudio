import type { EngineStartup } from './messages';

export type CompileRequest =
  | { type: 'start'; engine: EngineStartup }
  | { type: 'prepare'; id: number; patch: Uint8Array<ArrayBuffer> };

export interface CompileReply {
  id: number;
  bytes: Uint8Array<ArrayBuffer> | undefined;
}

/** One compiler per audio host, reused across edits. If the worker becomes
 * unavailable, the host can still use the existing JSON patch path. */
export class PatchCompiler {
  private id = 0;
  private active = true;
  private readonly pending = new Map<number, (bytes?: Uint8Array<ArrayBuffer>) => void>();

  static start(engine: { module: WebAssembly.Module; bytes: ArrayBuffer }): PatchCompiler | undefined {
    try {
      return new PatchCompiler(engine);
    } catch {
      return undefined;
    }
  }

  private constructor(
    engine: { module: WebAssembly.Module; bytes: ArrayBuffer },
    private readonly worker = new Worker(new URL('./patch-compiler.worker.ts', import.meta.url), { type: 'module' }),
  ) {
    worker.onmessage = ({ data }: MessageEvent<CompileReply>) => this.pending.get(data.id)?.(data.bytes);
    worker.onerror = () => this.close();
    worker.onmessageerror = () => this.close();
    try {
      worker.postMessage({ type: 'start', engine: { module: engine.module } } satisfies CompileRequest);
    } catch {
      try {
        worker.postMessage({ type: 'start', engine: { bytes: engine.bytes } } satisfies CompileRequest);
      } catch {
        this.close();
      }
    }
  }

  prepare(patch: Uint8Array<ArrayBuffer>): Promise<Uint8Array<ArrayBuffer> | undefined> {
    if (!this.active) return Promise.resolve(undefined);
    const id = ++this.id;
    return new Promise((resolve) => {
      const timeout = setTimeout(() => this.close(), 1000);
      this.pending.set(id, (bytes) => {
        clearTimeout(timeout);
        this.pending.delete(id);
        resolve(bytes);
      });
      // Keep the original bytes for the JSON fallback.
      try {
        this.worker.postMessage({ type: 'prepare', id, patch } satisfies CompileRequest);
      } catch {
        this.close();
      }
    });
  }

  close(): void {
    if (!this.active) return;
    this.active = false;
    this.worker.terminate();
    for (const complete of this.pending.values()) complete();
  }
}
