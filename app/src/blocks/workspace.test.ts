import { readFile } from 'node:fs/promises';
import { expect, test, vi } from 'vitest';
import { DocumentCore, type DocumentUpdate } from '../document';
import { BlocksWorkspace } from './workspace';

const insert = {
  type: 'insertBlock',
  chain: { kind: 'voice', instrument: 8 },
  index: 0,
  block: { id: 700, module: 'confu.delay' },
} as const;

async function workspace(onAudioError = vi.fn()) {
  const wasm = await readFile(new URL('../../public/confu_doc_web.wasm', import.meta.url));
  return new BlocksWorkspace(await DocumentCore.instantiate(wasm), vi.fn(), onAudioError);
}

test('the design view uses real descriptors and waits for patch acknowledgements', async () => {
  const app = await workspace();
  try {
    let finish!: () => void;
    const loaded = new Promise<void>((resolve) => { finish = resolve; });
    const applied: DocumentUpdate['kind'][] = [];
    const attaching = app.attachAudio({
      applyDocumentUpdate(update) {
        applied.push(update.kind);
        return applied.length === 1 ? loaded : Promise.resolve();
      },
      monitor: vi.fn(),
    });
    const drum = app.chains().voices[0]!;
    expect(drum.instrument.definition.id).toBe('confu.drums');
    // The factory kit is split: every drum lane has its own voice.
    expect(drum.sequencers).toHaveLength(1);
    expect(app.chains().voices.filter((voice) => voice.instrument.definition.id === 'confu.drums')).toHaveLength(5);
    expect(app.preview({ ...insert, block: { ...insert.block, module: 'confu.synth' } }).valid).toBe(false);

    const patch = app.apply(insert);
    const records = app.apply({ type: 'setParam', block: 700, param: 'feedback', value: 0.6 });
    await Promise.resolve();
    expect(applied).toEqual(['patch']);
    finish();
    await Promise.all([attaching, patch, records]);
    expect(applied).toEqual(['patch', 'patch', 'records']);
    expect(app.chains().voices[1]?.effects[0]?.definition.id).toBe('confu.delay');
    expect(app.parameters(700)).toContainEqual({ id: 'dry', default: 1, value: 1 });
    expect(app.state.canUndo).toBe(true);
  } finally {
    await app.close();
  }
});

test('a failed patch detaches the worklet and a fresh attachment gets the latest document', async () => {
  const onError = vi.fn();
  const app = await workspace(onError);
  const applyDocumentUpdate = vi.fn(async (_update: DocumentUpdate) => {});
  try {
    await expect(app.attachAudio({
      applyDocumentUpdate: vi.fn().mockRejectedValue(new Error('worklet stopped')),
      monitor: vi.fn(),
    })).rejects.toThrow('worklet stopped');
    expect(onError).toHaveBeenCalledOnce();
    await app.apply(insert);
    await app.attachAudio({ applyDocumentUpdate, monitor: vi.fn() });
    expect(applyDocumentUpdate).toHaveBeenCalledWith(expect.objectContaining({
      kind: 'patch',
      slots: expect.objectContaining({ 700: expect.any(Number) }),
    }));
  } finally {
    await app.close();
  }
});
