import { readFile } from 'node:fs/promises';
import { expect, test } from 'vitest';
import { BAR_STEPS, DocumentCore, type DocumentUpdate } from './document';
import { descriptor } from './params';
import { CHORDS, chordId } from './gb1/chords';
import { Encoder } from './protocol';

const artifact = (name: string) => readFile(new URL(`./wasm/${name}.wasm`, import.meta.url));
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
    expect(original.version).toBe(17);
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

test('tempo edits update the live clock and the fresh patch without changing scene records', async () => {
  const doc = await DocumentCore.instantiate(await artifact('confu_doc_web'));
  try {
    doc.open(await fixture('rich-song'));
    doc.morph({ a: 0, b: 1, position: 0.75 });
    const snapshot = doc.snapshot().song;
    const before = doc.engine();
    const update = doc.apply({ type: 'setTempo', value: 137 });
    expect(update).toMatchObject({ kind: 'records', changed: true, songTempo: 137 });
    expect(update.records).toEqual(new Encoder().tempo(137).take());
    expect(doc.engine()).toMatchObject({ kind: 'patch', patch: { tempo: 137 }, records: before.records });
    expect(doc.snapshot().song).toEqual({ ...snapshot, tempo: 137 });
    expect(doc.undo().records).toEqual(new Encoder().tempo(snapshot.tempo).take());
    expect(doc.redo().records).toEqual(update.records);
  } finally {
    doc.close();
  }
});

test('every chord the step screen offers is a canonical v13 chord the core accepts', async () => {
  const doc = await DocumentCore.instantiate(await artifact('confu_doc_web'));
  try {
    doc.factory();
    const bass = doc.snapshot().song.tracks.find((t) => t.kind === 'melodic')!;
    doc.apply({ type: 'editStep', track: bass.id, pattern: 0, step: 0, edit: { note: 0 } });
    for (const chord of CHORDS) {
      doc.apply({ type: 'editStep', track: bass.id, pattern: 0, step: 0, edit: { chord: [...chord.intervals] } });
      const step = doc.snapshot().song.tracks.find((t) => t.id === bass.id)!.patterns[0]![0]!;
      expect(step.chord).toEqual(chord.intervals);
      expect(chordId(step.chord)).toBe(chord.id);
    }
    expect(doc.snapshot().song.version).toBe(17);
    doc.apply({ type: 'editStep', track: bass.id, pattern: 0, step: 0, edit: { chord: [] } });
    expect(doc.snapshot().song.tracks.find((t) => t.id === bass.id)!.patterns[0]![0]!.chord).toBeUndefined();
    expect(() => doc.apply({ type: 'editStep', track: bass.id, pattern: 0, step: 0, edit: { chord: [7, 4] } })).toThrow();
    expect(chordId([1, 2])).toBe('custom');
    expect(new Set(CHORDS.map((c) => c.short)).size).toBe(CHORDS.length);
  } finally {
    doc.close();
  }
});

test('a recorded chord replaces notes and velocity in one undo step', async () => {
  const doc = await DocumentCore.instantiate(await artifact('confu_doc_web'));
  try {
    doc.factory();
    const bass = doc.snapshot().song.tracks.find((track) => track.kind === 'melodic')!;
    const address = { track: bass.id, pattern: 0, step: 0 };
    const current = () => doc.snapshot().song.tracks.find((track) => track.id === bass.id)!.patterns[0]![0];
    const initial = { note: 0, velocity: 0.5, chance: 0.75, condition: 0, ratchet: 2, micro: -0.2, length: 1.5, locks: { cutoff: 600 } };
    doc.apply({ type: 'setStep', ...address, value: initial });
    const record = (note: number, chord: number[], velocity: number) =>
      doc.apply({ type: 'editStep', ...address, edit: { played: { note, chord, velocity } } }, { time: 0, coalesce: true });

    record(2, [3, 7], 0.9);
    const chord = { ...initial, note: 2, chord: [3, 7], velocity: 0.9 };
    expect(current()).toEqual(chord);
    record(2, [3, 7], 0.9);
    expect(() => record(2, [7, 3], 0.8)).toThrow();
    expect(() => doc.apply({
      type: 'editStep', ...address, step: bass.length, edit: { played: { note: 2, chord: [3, 7], velocity: 0.9 } },
    })).toThrow(/outside the track length/);
    expect(current()).toEqual(chord);
    record(4, [], 0.8);
    expect(current()).toEqual({ ...initial, note: 4, velocity: 0.8 });
    doc.undo();
    expect(current()).toEqual(chord);
    doc.undo();
    expect(current()).toEqual(initial);
    doc.redo();
    expect(current()).toEqual(chord);
    doc.redo();
    expect(current()).toEqual({ ...initial, note: 4, velocity: 0.8 });
  } finally {
    doc.close();
  }
});

test('step gestures, track length, pad lights and the EQ curve come from Rust', async () => {
  const doc = await DocumentCore.instantiate(await artifact('confu_doc_web'));
  try {
    doc.factory();
    const kick = doc.snapshot().song.tracks[0]!;
    expect(kick.length).toBe(16);
    expect(kick.patterns[0]).toHaveLength(64);

    doc.apply({ type: 'setLength', track: kick.id, length: 24 });
    doc.apply({ type: 'editStep', track: kick.id, pattern: 0, step: 20, edit: { velocity: 0.4 } });
    doc.apply({ type: 'editStep', track: kick.id, pattern: 0, step: 0, edit: { pitch: 12 } });
    let song = doc.snapshot().song;
    expect(song.tracks[0]!.length).toBe(24);
    expect(song.tracks[0]!.patterns[0]![20]).toMatchObject({ velocity: 0.4 });
    expect(song.tracks[0]!.patterns[0]![0]!.locks).toEqual({ kick_tune: 96 });
    doc.undo();
    song = doc.snapshot().song;
    expect(song.tracks[0]!.patterns[0]![0]!.locks).toEqual({});

    expect(doc.trackInfo(kick.id)).toEqual({ pitchParam: 'kick_tune', defaultVelocity: 0.8, defaultNote: null });
    const lights = doc.stepLights(kick.id, 0, 0, false);
    expect(lights).toHaveLength(24);
    expect(lights[0]).toEqual(['plain', true]);
    expect(lights[15]).toEqual(['loop', false]);
    expect(doc.stepLights(kick.id, 0, 1, false)[15]).toEqual(['loop', true]);

    const flat = doc.eqCurve({ low: 0, mid: 0, freq: 1000, high: 0 }, 32);
    expect(flat.every((db) => db === 0)).toBe(true);
    const bass = doc.eqCurve({ low: 9, mid: 0, freq: 1000, high: 0 }, 32);
    expect(bass[0]).toBeGreaterThan(8.5);
    expect(bass[31]).toBeCloseTo(0, 1);
    const shelf = doc.eqCurve({ low: 9, mid: 0, freq: 1000, high: 0, lowFreq: 400 }, 32);
    expect(shelf[12]!).toBeGreaterThan(bass[12]!);

    // Sound graphics come from the modules' own DSP.
    const melodic = song.tracks.find((lane) => lane.kind === 'melodic')!;
    const filter = doc.soundPreview(melodic.instrument, 'filter', 48);
    expect(filter.rest).toHaveLength(48);
    expect(filter.rest[0]!).toBeCloseTo(filter.peak[0]!, 0);
    expect(filter.rest[47]!).toBeLessThan(-40);
    const amp = doc.soundPreview(melodic.instrument, 'amp', 48);
    expect(Math.max(...amp.levels)).toBeGreaterThan(0.9);
    const voice = doc.soundPreview(kick.instrument, 'voice', 48, kick.kind === 'drum' ? kick.note : 0);
    expect(voice.levels[0]!).toBeGreaterThan(voice.levels[47]!);
    expect(() => doc.soundPreview(kick.instrument, 'filter', 48)).toThrow();
  } finally {
    doc.close();
  }
});

test('automation lanes and LFOs travel through Rust to the engine and undo exactly', async () => {
  const doc = await DocumentCore.instantiate(await artifact('confu_doc_web'));
  const engine = await makeEngine();
  try {
    engine.respond(doc.factory());
    const bass = doc.snapshot().song.tracks.find((lane) => lane.name === 'Bass')!;
    const automation = {
      lanes: [{ param: 'cutoff', points: [[0, 0.1, 0], [8, 0.9, 0.5]] as [number, number, number][] }],
      lfos: [{ param: 'resonance', rate: 4, depth: 0.3, phase: 0, retrigger: 'note' as const, shape: [[0, -1, 0], [0.5, 1, 0]] as [number, number, number][] }],
    };
    const update = doc.apply({ type: 'setAutomation', track: bass.id, automation });
    // A live patch carries every module and brings the modulation along.
    expect(update.kind).toBe('patch');
    expect(update.kind === 'patch' && JSON.stringify(update.patch)).toContain('"modulation"');
    engine.respond(update);
    engine.render();
    expect(doc.snapshot().song.tracks.find((lane) => lane.id === bass.id)?.automation).toEqual(automation);
    expect(() => doc.apply({ type: 'setAutomation', track: bass.id, automation: { lanes: [{ param: 'nope', points: [[0, 0.5, 0]] }], lfos: [] } }))
      .toThrow('no param');
    doc.undo();
    expect(doc.snapshot().song.tracks.find((lane) => lane.id === bass.id)?.automation).toBeUndefined();
  } finally {
    engine.close();
    doc.close();
  }
});

test('bar paste replaces one bar on every track in one undo step', async () => {
  const doc = await DocumentCore.instantiate(await artifact('confu_doc_web'));
  try {
    doc.factory();
    const before = doc.snapshot().song;
    const lanes = before.tracks.slice(0, 2);
    const bar = (velocity: number) => Array.from({ length: BAR_STEPS }, (_, i) => (i === 0 ? { velocity, chance: 1, condition: 0, ratchet: 1, micro: 0, locks: {} } : null));
    doc.apply({ type: 'batch', commands: lanes.map((lane) => ({ type: 'setBar', track: lane.id, pattern: 0, bar: 1, steps: bar(0.4) })) });
    const after = doc.snapshot().song;
    for (const lane of lanes) {
      const steps = after.tracks.find((t) => t.id === lane.id)!.patterns[0]!;
      expect(steps[BAR_STEPS]?.velocity).toBe(0.4);
      for (let i = BAR_STEPS + 1; i < 2 * BAR_STEPS; i++) expect(steps[i] ?? null).toBeNull();
      expect(steps.slice(0, BAR_STEPS)).toEqual(lane.patterns[0]!.slice(0, BAR_STEPS));
    }
    expect(() => doc.apply({ type: 'setBar', track: lanes[0]!.id, pattern: 0, bar: 4, steps: bar(0.4) })).toThrow();
    expect(() => doc.apply({ type: 'setBar', track: lanes[0]!.id, pattern: 0, bar: 0, steps: bar(0.4).slice(1) })).toThrow();
    doc.undo();
    expect(doc.snapshot().song.tracks).toEqual(before.tracks);
  } finally {
    doc.close();
  }
});
