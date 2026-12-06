import type { SampleReference } from './document';
import { saveAssets } from './sample-assets';
import { digest } from './sample-hash';

const MAX_WAV = 16 * 1024 * 1024;

export type SampleImportRequest =
  | { operation: 'decode'; file: File }
  | { operation: 'validate'; assets: { hash: string; pcm: Blob }[] };

function importInWorker(request: SampleImportRequest): Promise<ArrayBuffer | null> {
  const worker = new Worker(new URL('./sample.worker.ts', import.meta.url), { type: 'module' });
  return new Promise<ArrayBuffer | null>((resolve, reject) => {
    worker.onmessage = ({ data }: MessageEvent<ArrayBuffer | string | null>) => {
      if (typeof data === 'string') reject(new Error(data));
      else resolve(data);
    };
    worker.onerror = (error) => reject(new Error(error.message || 'The sample decoder stopped.'));
    worker.postMessage(request);
  }).finally(() => worker.terminate());
}

async function decodeWave(file: File): Promise<ArrayBuffer> {
  const pcm = await importInWorker({ operation: 'decode', file });
  if (!pcm) throw new Error('Sample decoding returned no PCM.');
  return pcm;
}

export async function validateAssets(assets: { hash: string; pcm: Blob }[]): Promise<void> {
  if (assets.length) await importInWorker({ operation: 'validate', assets });
}

export async function importWave(file: File): Promise<SampleReference> {
  if (file.size > MAX_WAV) throw new Error('WAV exceeds the 16 MiB import limit.');
  const bytes = await decodeWave(file);
  const hash = await digest(bytes);
  const name = Array.from(file.name.replace(/[\u0000-\u001f\u007f-\u009f]/g, '').trim()).slice(0, 120).join('') || 'Untitled sample';
  const pcm = new Blob([bytes]);
  await saveAssets([{ hash, pcm }]);
  return { hash, name, bytes: pcm.size };
}
