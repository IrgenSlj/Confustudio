import { readFile } from 'node:fs/promises';
import { expect, test } from 'vitest';
import { DocumentCore, type DocumentUpdate } from './document';
import { descriptor } from './params';

const artifact = (name: string) => readFile(new URL(`../public/${name}.wasm`, import.meta.url));
const fixture = async (name: string): Promise<unknown> =>
  JSON.parse(await readFile(new URL(`../../tests/doc/${name}.json`, import.meta.url), 'utf8'));

interface EngineExports {
  memory: WebAssembly.Memory;
  confu_create(rate: number, block: number): number;
  confu_destroy(handle: number): void;
  confu_buffer(handle: number, size: number): number;
  confu_process(handle: number, frames: number): number;
  confu_apply(handle: number, size: number): number;
  confu_load_patch(handle: number, size: number): number;
  confu_signal(handle: number, slot: number, points: number): number;
  confu_position(handle: number): number;
  confu_playing(handle: number): number;
}

async function makeEngine() {
  const wasm = await WebAssembly.compile(await artifact('confu_web'));
  expect(WebAssembly.Module.imports(wasm)).toHaveLength(0);
  const x = (await WebAssembly.instantiate(wasm, {})).exports as unknown as EngineExports;
  const handle = x.confu_create(48_000, 128);
  const put = (bytes: Uint8Array) => {
    const ptr = x.confu_buffer(handle, bytes.length);
    new Uint8Array(x.memory.buffer, ptr, bytes.length).set(bytes);
    return bytes.length;
  };
  return {
    respond(update: DocumentUpdate) {
      if (update.kind === 'patch') {
        const bytes = new TextEncoder().encode(JSON.stringify(update.patch));
        expect(x.confu_load_patch(handle, put(bytes))).toBe(0);
      }
      if (update.records.length) {
        expect(x.confu_apply(handle, put(update.records))).toBeGreaterThan(0);
      }
    },
    play() {
      expect(x.confu_apply(handle, put(new Uint8Array([3, 0, 0, 0])))).toBe(1);
    },
    playing: () => x.confu_playing(handle) === 1,
    position: () => x.confu_position(handle),
    render() {
      expect(x.confu_process(handle, 128)).toBe(128);
    },
    signal(slot: number) {
      return Array.from(new Float32Array(x.memory.buffer, x.confu_signal(handle, slot, 32), 33));
    },
    close: () => x.confu_destroy(handle),
  };
}

test('the document ABI validates Blocks and drives the real audio WASM', async () => {
  const bytes = await artifact('confu_doc_web');
  expect(WebAssembly.Module.imports(await WebAssembly.compile(bytes))).toHaveLength(0);
  const doc = await DocumentCore.instantiate(bytes);
  const engine = await makeEngine();
  try {
    const opened = doc.open(await fixture('rich-song'));
    expect(opened.kind).toBe('patch');
    engine.respond(opened);
    const original = doc.snapshot().song;
    expect(original.version).toBe(5);
    expect(original.routing.voices[0]?.instrument.module).toBe('confu.drums');

    const chain = { kind: 'voice', instrument: 8 } as const;
    const insert = { type: 'insertBlock', chain, index: 0, block: { id: 700, module: 'confu.delay' } } as const;
    const invalid = { ...insert, block: { ...insert.block, module: 'confu.synth' } };
    expect(doc.preview(invalid)).toMatchObject({ valid: false });
    expect(() => doc.apply(invalid)).toThrow('cannot be inserted');
    expect(doc.snapshot().song).toEqual(original);
    expect(doc.preview(insert)).toEqual({ valid: true });
    expect(doc.snapshot().song).toEqual(original);

    const graph = doc.apply(insert);
    if (graph.kind !== 'patch') throw new Error('inserting an effect should replace the graph');
    expect(graph.slots[700]).toBeDefined();
    expect(doc.parameters(700)).toContainEqual({ id: 'dry', default: 1, value: 1 });
    expect(doc.parameters(11)).toContainEqual({ id: 'dry', default: 0, value: 0 });
    engine.respond(graph);
    engine.play();
    for (let i = 0; i < 80; i++) engine.render();
    const [rms, ...scope] = engine.signal(graph.slots[700]!);
    expect(rms).toBeGreaterThan(0);
    expect(scope).toHaveLength(32);
    expect(scope.every(Number.isFinite)).toBe(true);
    expect(scope.some((sample) => sample !== 0)).toBe(true);

    const update = doc.apply({ type: 'setParam', block: 700, param: 'feedback', value: 0.6 });
    expect(update.kind).toBe('records');
    const before = engine.position();
    engine.respond(update);
    engine.render();
    expect(engine.playing()).toBe(true);
    expect(engine.position()).toBeGreaterThan(before);
    expect(doc.undo().kind).toBe('records');
    const undo = doc.undo();
    expect(undo.kind).toBe('patch');
    // A graph edit is live: surviving blocks are carried and playback continues.
    expect(undo.kind === 'patch' && 'carry' in undo.patch).toBe(true);
    const held = engine.position();
    engine.respond(undo);
    engine.render();
    expect(engine.playing()).toBe(true);
    expect(engine.position()).toBeGreaterThan(held);
    expect(doc.snapshot().song).toEqual(original);
    expect(doc.redo().kind).toBe('patch');
    expect(doc.snapshot().song.routing.voices[1]?.effects).toEqual([insert.block]);
    const roundTrip = doc.snapshot().song;
    doc.open(roundTrip);
    expect(doc.snapshot().song).toEqual(roundTrip);
  } finally {
    engine.close();
    doc.close();
  }
});

test('morph is runtime-only and clears previously applied values', async () => {
  const doc = await DocumentCore.instantiate(await artifact('confu_doc_web'));
  try {
    doc.open(await fixture('rich-song'));
    const snapshot = doc.snapshot();
    expect(doc.morph({ a: 0, b: 1, position: 0.75 })).toMatchObject({ kind: 'records', changed: false });
    expect(doc.snapshot()).toEqual(snapshot);
    expect(doc.morph(null)).toMatchObject({ kind: 'records', changed: false });
    expect(doc.morph(null)).toMatchObject({ kind: 'none', changed: false });
    expect(doc.captureScene(2).canUndo).toBe(true);
    expect(Object.keys(doc.snapshot().song.scenes[2]!.params).length).toBeGreaterThan(0);
    expect(doc.undo().canRedo).toBe(true);
    expect(doc.snapshot().song).toEqual(snapshot.song);
    expect(() => doc.apply({ type: 'setParam', block: 8, param: 'cutoff', value: NaN })).toThrow('finite');

    // Both scenes lock cutoff while the fader is active. Editing the base
    // value still updates the saved song and a new patch, and clearing the
    // overlay sends the new base to a running engine.
    doc.morph({ a: 0, b: 1, position: 0.75 });
    const updated = doc.apply({ type: 'setParam', block: 8, param: 'cutoff', value: 630 });
    expect(updated).toMatchObject({ kind: 'none', changed: true });
    const synth = descriptor('confu.synth');
    const index = synth.params.findIndex((p) => p.id === 'cutoff');
    expect(doc.parameters(8)).toContainEqual({
      id: 'cutoff',
      default: synth.params[index]!.default,
      value: 630,
    });
    expect(doc.snapshot().song.params[8]?.cutoff).toBe(630);
    expect(doc.engine()).toMatchObject({
      kind: 'patch',
      patch: {
        modules: expect.arrayContaining([
          expect.objectContaining({ slot: 8, params: expect.objectContaining({ cutoff: 630 }) }),
        ]),
      },
    });
    const clear = doc.morph(null);
    const data = new DataView(clear.records.buffer);
    let cutoff: number | undefined;
    for (let cursor = 0; cursor < data.byteLength; cursor += 12) {
      expect(data.getUint16(cursor, true)).toBe(1);
      expect(data.getUint16(cursor + 2, true)).toBe(8);
      if (data.getUint16(cursor + 4, true) === 8 && data.getUint16(cursor + 6, true) === index) {
        cutoff = data.getFloat32(cursor + 8, true);
      }
    }
    expect(cutoff).toBe(630);
  } finally {
    doc.close();
  }
});
