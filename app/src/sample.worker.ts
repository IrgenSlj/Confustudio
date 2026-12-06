import { DocumentCore } from './document';
import wasmUrl from './wasm/confu_doc_web.wasm?url';
import { digest } from './sample-hash';
import type { SampleImportRequest } from './wave-import';

self.onmessage = async ({ data }: MessageEvent<SampleImportRequest>) => {
  try {
    const doc = await DocumentCore.load(new URL(wasmUrl, self.location.href));
    try {
      if (data.operation === 'decode') {
        const file = new Uint8Array(await data.file.arrayBuffer());
        const sample = doc.sampleFile(file, 'decode');
        self.postMessage(sample.buffer, { transfer: [sample.buffer] });
      } else {
        for (const { hash, pcm } of data.assets) {
          const bytes = await pcm.arrayBuffer();
          if (await digest(bytes) !== hash) throw new Error('Project sample failed its content hash.');
          doc.sampleFile(new Uint8Array(bytes), 'validate');
        }
        self.postMessage(null);
      }
    } finally { doc.close(); }
  } catch (error) {
    self.postMessage(error instanceof Error ? error.message : String(error));
  }
};
