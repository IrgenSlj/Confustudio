import type { SongDocument } from './document';
import { resolveAsset, saveAssets, type Asset } from './sample-assets';

const MAX_SAMPLE = 8 * 1024 * 1024 + 16;
const MAX_PROJECT = 32 * 1024 * 1024;
const MAX_MANIFEST = 8 * 1024 * 1024;
const SAMPLE_HEADER = 16;
type AssetSizes = Record<string, number>;
const BUNDLE_TAG = 'CFP-BND1';

/** A small manifest followed by the canonical assets in declared order. */
export async function packProject(song: SongDocument): Promise<Blob> {
  const assets = await assetsFor(sampleSizes(song));
  const manifest = new TextEncoder().encode(JSON.stringify({
    song, assets: assets.map(({ hash, pcm }) => ({ hash, bytes: pcm.size })),
  }));
  if (manifest.length > MAX_MANIFEST) throw new Error('Project manifest exceeds the 8 MiB limit.');
  const header = new Uint8Array(12);
  header.set(new TextEncoder().encode(BUNDLE_TAG));
  new DataView(header.buffer).setUint32(8, manifest.length, true);
  return new Blob([header, manifest, ...assets.map(({ pcm }) => pcm)], { type: 'application/octet-stream' });
}

export async function readProject(file: File, validate: (song: unknown) => Promise<SongDocument>): Promise<unknown> {
  const header = await file.slice(0, 12).arrayBuffer();
  const decoder = new TextDecoder();
  if (decoder.decode(header.slice(0, 8)) !== BUNDLE_TAG) {
    if (file.size > MAX_PROJECT) throw new Error('Song files must be 32 MiB or smaller.');
    try { return JSON.parse(await file.text()) as unknown; }
    catch { throw new Error('This file is not a readable song or project.'); }
  }
  if (header.byteLength !== 12 || file.size > 12 + MAX_MANIFEST + MAX_PROJECT) throw new Error('Invalid project size.');
  const length = new DataView(header).getUint32(8, true);
  if (length === 0 || length > MAX_MANIFEST || 12 + length > file.size) throw new Error('Invalid project manifest size.');
  const manifest = JSON.parse(await file.slice(12, 12 + length).text()) as { song: unknown; assets: unknown };
  if (!manifest || !Array.isArray(manifest.assets)) throw new Error('Invalid project asset list.');
  const song = await validate(manifest.song);
  const expected = new Map(Object.entries(sampleSizes(song)));
  if (manifest.assets.length !== expected.size) throw new Error('Project samples do not match its song.');
  const assets: Asset[] = [];
  let offset = 12 + length;
  for (const ref of manifest.assets as { hash: string; bytes: number }[]) {
    if (!ref || !expected.has(ref.hash) || expected.get(ref.hash) !== ref.bytes ||
        ref.bytes > MAX_SAMPLE || ref.bytes < SAMPLE_HEADER + 4 || offset + ref.bytes > file.size) {
      throw new Error('Invalid project sample size or identity.');
    }
    const pcm = file.slice(offset, offset + ref.bytes);
    assets.push({ hash: ref.hash, pcm });
    expected.delete(ref.hash);
    offset += ref.bytes;
  }
  if (offset !== file.size || expected.size) throw new Error('Invalid project asset payload.');
  // All manifest and asset checks pass before one atomic asset transaction.
  const { validateAssets } = await import('./wave-import');
  await validateAssets(assets);
  await saveAssets(assets);
  return manifest.song;
}

export async function assetsFor(sizes: AssetSizes): Promise<Asset[]> {
  const assets: Asset[] = [];
  for (const [hash, bytes] of Object.entries(sizes)) {
    const pcm = await resolveAsset(hash, bytes);
    if (!pcm) throw new Error('A project sample is missing. Import its project bundle or reload the WAV.');
    assets.push({ hash, pcm });
  }
  return assets;
}

export function sampleSizes(song: SongDocument): AssetSizes {
  return Object.fromEntries((song.samples ?? []).map(({ hash, bytes }) => [hash, bytes]));
}
