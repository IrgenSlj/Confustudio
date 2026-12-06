import { readFile } from 'node:fs/promises';
import { expect, test, vi } from 'vitest';
import { DocumentCore, type DocumentUpdate } from '../document';
import { BlocksWorkspace } from './workspace';
import { putSong, type SongEntry } from '../store';
import { Encoder } from '../protocol';

vi.mock('../store', () => ({
  putSong: vi.fn(async (entry: SongEntry) => ({
    entry: { ...entry, storageRevision: 'committed' }, originalId: entry.id, previous: undefined,
  })),
}));

const insert = {
  type: 'insertBlock',
  chain: { kind: 'voice', instrument: 8 },
  index: 0,
  block: { id: 700, module: 'confu.delay' },
} as const;

async function workspace(
  onAudioError = vi.fn(),
  onAudioResync = vi.fn(),
  liveRuntimeRecords?: ConstructorParameters<typeof BlocksWorkspace>[5],
) {
  const wasm = await readFile(new URL('../wasm/confu_doc_web.wasm', import.meta.url));
  return new BlocksWorkspace(await DocumentCore.instantiate(wasm), vi.fn(), onAudioError, undefined, onAudioResync, liveRuntimeRecords);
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

test('a stalled attachment folds excess edits into the latest live graph', async () => {
  const resynced = vi.fn();
  const runtime = new Encoder().setParam(0, 5, 3).take();
  const runtimeRecords = vi.fn(() => runtime);
  const app = await workspace(vi.fn(), resynced, runtimeRecords);
  let release!: () => void;
  const stall = new Promise<void>((resolve) => { release = resolve; });
  const applyDocumentUpdate = vi.fn(async (_update: DocumentUpdate) => {});
  applyDocumentUpdate.mockImplementationOnce(() => stall);
  try {
    const attaching = app.attachAudio({ applyDocumentUpdate, monitor: vi.fn() });
    const edits = [app.apply(insert)];
    for (let bpm = 121; bpm <= 190; bpm++) {
      edits.push(app.apply({ type: 'setTempo', value: bpm }));
    }
    expect(applyDocumentUpdate).toHaveBeenCalledTimes(1);
    release();
    await Promise.all([attaching, ...edits]);
    expect(applyDocumentUpdate).toHaveBeenCalledTimes(2);
    const latest = app.renderPatch();
    expect(applyDocumentUpdate).toHaveBeenLastCalledWith(expect.objectContaining({
      patch: { ...latest.patch, carry: [] },
      slots: latest.slots,
      records: runtime,
    }));
    expect(runtimeRecords).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
      sequencers: app.snapshot().song.tracks.map((track) => track.id),
    }), true);
    expect(resynced).toHaveBeenCalledOnce();
    await app.apply({ type: 'setTempo', value: 191 });
    expect(applyDocumentUpdate).toHaveBeenLastCalledWith(expect.objectContaining({ kind: 'records' }));
  } finally {
    release();
    await app.close();
  }
});

test('overflow retains a song switch as a fresh graph', async () => {
  const resynced = vi.fn();
  const app = await workspace(vi.fn(), resynced);
  let release!: () => void;
  const stall = new Promise<void>((resolve) => { release = resolve; });
  const applyDocumentUpdate = vi.fn(async (_update: DocumentUpdate) => {});
  applyDocumentUpdate.mockImplementationOnce(() => stall);
  try {
    const attaching = app.attachAudio({ applyDocumentUpdate, monitor: vi.fn() });
    const opening = app.open({ id: 'other', name: 'Other', updated: 1, song: app.snapshot().song });
    const edits = Array.from({ length: 60 }, (_, i) => app.apply({ type: 'setTempo', value: 130 + i }));
    release();
    await Promise.all([attaching, opening, ...edits]);
    expect(applyDocumentUpdate).toHaveBeenCalledTimes(2);
    expect(applyDocumentUpdate).toHaveBeenLastCalledWith(expect.objectContaining({
      patch: app.renderPatch().patch,
    }));
    expect(resynced).not.toHaveBeenCalled();
  } finally {
    release();
    await app.close();
  }
});

test('continuous edits save within the dirty deadline and then resume normal autosave', async () => {
  const app = await workspace();
  vi.useFakeTimers();
  vi.mocked(putSong).mockClear();
  try {
    await app.create({ id: 'ongoing', name: 'Ongoing', updated: Date.now() });
    const tracks = app.snapshot().song.tracks;
    for (let bpm = 130; bpm <= 133; bpm++) {
      await vi.advanceTimersByTimeAsync(350);
      await app.apply({ type: 'setTempo', value: bpm });
    }
    expect(app.snapshot().song.tracks).toBe(tracks);
    expect(app.state.saveStatus).toBe('saving…');
    expect(putSong).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(100);
    expect(putSong).toHaveBeenLastCalledWith(expect.objectContaining({ song: expect.objectContaining({ tempo: 133 }) }), null);
    expect(app.state.saveStatus).toBe('saved');

    await app.apply({ type: 'setTempo', value: 134 });
    await vi.advanceTimersByTimeAsync(400);
    expect(putSong).toHaveBeenCalledTimes(2);
    expect(putSong).toHaveBeenLastCalledWith(expect.objectContaining({ song: expect.objectContaining({ tempo: 134 }) }), 'committed');
  } finally {
    await app.close();
    vi.useRealTimers();
  }
});

test('scene morph keeps the saved revision and export patch while recovery restores the blend', async () => {
  const app = await workspace();
  const saved = JSON.parse(await readFile(new URL('../../../tests/doc/rich-song.json', import.meta.url), 'utf8'));
  const save = vi.mocked(putSong);
  save.mockClear();
  try {
    await app.open({ id: 'morph', name: 'Morph', updated: 1, song: saved });
    const snapshot = app.snapshot();
    const exported = app.renderPatch();
    const history = app.state;
    await app.morph({ a: 0, b: 1, position: 0.75 });
    expect(app.state).toEqual(history);
    expect(app.snapshot()).toBe(snapshot);
    expect(app.renderPatch()).toEqual(exported);
    await app.flush();
    expect(save).not.toHaveBeenCalled();

    const applyDocumentUpdate = vi.fn(async (_update: DocumentUpdate) => {});
    await app.attachAudio({ applyDocumentUpdate, monitor: vi.fn() });
    expect(applyDocumentUpdate).toHaveBeenLastCalledWith(expect.objectContaining({
      patch: exported.patch, records: expect.any(Uint8Array),
    }));
    expect(applyDocumentUpdate.mock.lastCall?.[0].records.length).toBeGreaterThan(0);

    const reopened = JSON.parse(JSON.stringify(app.snapshot().song));
    await app.open({ id: 'morph-copy', name: 'Morph copy', updated: 2, song: reopened });
    expect(app.snapshot()).not.toBe(snapshot);
    expect(app.snapshot().song).toEqual(snapshot.song);
    expect(applyDocumentUpdate.mock.lastCall?.[0].records).toHaveLength(0);
    await app.captureScene(2);
    expect(app.snapshot().song).not.toEqual(snapshot.song);
    await app.undo();
    expect(app.snapshot().song).toEqual(snapshot.song);
  } finally {
    await app.close();
  }
});

test('a queued edit follows a recovered draft, and retry preserves the current document', async () => {
  const app = await workspace();
  const save = vi.mocked(putSong);
  save.mockClear();
  let recover!: () => void;
  const gate = new Promise<void>((resolve) => { recover = resolve; });
  save.mockImplementationOnce(async (entry) => {
    await gate;
    return {
      entry: { ...entry, id: 'recovery', name: 'Draft (recovered)', storageRevision: 'copy' },
      originalId: entry.id, previous: undefined,
    };
  });
  try {
    await app.create({ id: 'original', name: 'Draft', updated: Date.now() });
    const first = app.flush();
    await app.apply({ type: 'setTempo', value: 134 });
    const second = app.flush();
    recover();
    await Promise.all([first, second]);
    expect(save).toHaveBeenLastCalledWith(expect.objectContaining({
      id: 'recovery', song: expect.objectContaining({ tempo: 134 }),
    }), 'copy');
    expect(app.state.song?.id).toBe('recovery');
    expect(app.state.saveStatus).toBe('saved as a recovery copy');

    save.mockRejectedValueOnce(new Error('quota'));
    await app.apply({ type: 'setTempo', value: 135 });
    await app.flush();
    expect(app.state.saveStatus).toBe('not saved (storage unavailable)');
    await app.retrySave();
    expect(save).toHaveBeenLastCalledWith(expect.objectContaining({
      id: 'recovery', song: expect.objectContaining({ tempo: 135 }),
    }), 'committed');
    expect(app.state.saveStatus).toBe('saved as a recovery copy');
    expect(app.state.canUndo).toBe(true);
  } finally {
    recover();
    await app.close();
  }
});
