const SAMPLE_HEADER = 16;
const PAGE_BYTES = 32 * 1024;

export type SamplePage =
  | { operation: 'begin' | 'append'; bytes: Uint8Array<ArrayBuffer> }
  | { operation: 'commit' };

export interface SampleExports {
  confu_sample_begin(engine: number): number;
  confu_sample_append(engine: number, length: number): number;
  confu_sample_commit(engine: number): number;
}

export function applySamplePage(x: SampleExports, engine: number, page: SamplePage, put: (bytes: Uint8Array) => number): number {
  if (page.operation === 'commit') return x.confu_sample_commit(engine);
  const bytes = page.bytes;
  if (page.operation === 'begin') {
    if (bytes.length !== 32 + SAMPLE_HEADER) return 1;
    put(bytes);
    return x.confu_sample_begin(engine);
  }
  if (!bytes.length || bytes.length > PAGE_BYTES) return 1;
  return x.confu_sample_append(engine, put(bytes));
}

/** Run ordered, acknowledged, bounded uploads on a live or offline engine. */
export async function sendSample(hash: string, pcm: Blob, send: (page: SamplePage) => Promise<number> | number): Promise<void> {
  const head = new Uint8Array(32 + SAMPLE_HEADER);
  for (let i = 0; i < 32; i++) head[i] = Number.parseInt(hash.slice(2 * i, 2 * i + 2), 16);
  head.set(new Uint8Array(await pcm.slice(0, SAMPLE_HEADER).arrayBuffer()), 32);
  const begin = await send({ operation: 'begin', bytes: head });
  if (begin === 2) return;
  if (begin !== 0) throw new Error('Audio could not reserve space for the sample.');
  for (let offset = SAMPLE_HEADER; offset < pcm.size; offset += PAGE_BYTES) {
    const bytes = new Uint8Array(await pcm.slice(offset, offset + PAGE_BYTES).arrayBuffer());
    if (await send({ operation: 'append', bytes }) !== 0) throw new Error('Invalid sample audio page.');
  }
  if (await send({ operation: 'commit' }) !== 0) throw new Error('The sample upload did not finish.');
}


export async function loadSampleAudio(
  hash: string,
  bytes: number,
  send: (page: SamplePage) => Promise<number>,
  warn: (message: string) => void,
): Promise<boolean> {
  try {
    const { resolveAsset } = await import('./sample-assets');
    const sample = await resolveAsset(hash, bytes);
    if (!sample) {
      warn('A sample is missing. Import its project bundle or reload the WAV.');
      return false;
    }
    await sendSample(hash, sample, send);
    return true;
  } catch (error) {
    warn(error instanceof Error ? error.message : 'Could not load sample audio.');
    return false;
  }
}
