import type { EngineStartup } from './messages';
import type { CompileRequest, CompileReply } from './patch-compiler';

interface Exports {
  memory: WebAssembly.Memory;
  confu_create(sampleRate: number, maxBlock: number): number;
  confu_buffer(engine: number, len: number): number;
  confu_compile_patch(engine: number, len: number): number;
}

let compiler: { exports: Exports; engine: number } | undefined;

function start(options: EngineStartup) {
  const module = 'module' in options ? options.module : new WebAssembly.Module(options.bytes);
  const exports = new WebAssembly.Instance(module, {}).exports as unknown as Exports;
  // The compiler never renders; keep its unused audio buffers small.
  compiler = { exports, engine: exports.confu_create(8000, 1) };
}

function prepare(patch: Uint8Array<ArrayBuffer>): Uint8Array<ArrayBuffer> | undefined {
  if (!compiler) return;
  const { exports: x, engine } = compiler;
  const input = x.confu_buffer(engine, patch.length);
  new Uint8Array(x.memory.buffer, input, patch.length).set(patch);
  const size = x.confu_compile_patch(engine, patch.length);
  if (!size) return;
  const output = x.confu_buffer(engine, size);
  return new Uint8Array(x.memory.buffer, output, size).slice();
}

const scope = self as unknown as {
  onmessage: (event: MessageEvent<CompileRequest>) => void;
  postMessage(message: CompileReply, transfer: Transferable[]): void;
};
scope.onmessage = ({ data }) => {
  if (data.type === 'start') {
    start(data.engine);
    return;
  }
  const bytes = prepare(data.patch);
  scope.postMessage({ id: data.id, bytes }, bytes ? [bytes.buffer] : []);
};
