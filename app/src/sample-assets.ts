import { ASSETS, run } from './store';

type AssetEntry = { id: string; pcm: Blob };
export type Asset = { hash: string; pcm: Blob };

export async function saveAssets(assets: Asset[]): Promise<void> {
  if (!assets.length) return;
  await run('readwrite', (store) => {
    let request!: IDBRequest<IDBValidKey>;
    for (const { hash, pcm } of assets) request = store.put({ id: hash, pcm } satisfies AssetEntry);
    return request;
  }, ASSETS);
}

export async function resolveAsset(hash: string, bytes: number): Promise<Blob | undefined> {
  const entry = await run('readonly', (store) => store.get(hash) as IDBRequest<AssetEntry | undefined>, ASSETS);
  if (entry?.pcm instanceof Blob && entry.pcm.size === bytes) return entry.pcm;
}
