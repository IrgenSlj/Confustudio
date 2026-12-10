import { describe, expect, it } from 'vitest';
import type { SongDocument } from '../document';
import { descriptor } from '../params';
import { Guard } from './guard';

const drive = descriptor('confu.overdrive').params;
const song = (bypass: boolean, params: Record<string, number> = {}) => ({
  params: { 5: params },
  routing: {
    voices: [{ channel: 0, instrument: { id: 4, module: 'confu.synth' }, effects: [{ id: 5, module: 'confu.overdrive', bypass }] }],
    returns: [], master: [], mixer: 1, bus: 2, limiter: 3,
  },
}) as unknown as SongDocument;

describe('bad-audio guard', () => {
  it('switches a tripped pedal off in one edit, then on with its clean params in one edit', () => {
    const guard = new Guard();
    const clean = drive.map((p) => p.default);
    clean[0] = drive[0]!.default === drive[0]!.max ? drive[0]!.min : drive[0]!.max;
    guard.trip([{ block: 5, params: clean }]);
    expect(guard.pending(song(false))).toEqual({ type: 'setBypass', block: 5, bypass: true });
    guard.settled();
    expect(guard.tripped()).toEqual(new Set([5]));
    expect(guard.pending(song(true))).toBeNull();
    const on = guard.switchOn(song(true, { [drive[1]!.id]: 0.123 }), 5);
    expect(on).toEqual({ type: 'batch', commands: [
      { type: 'setParam', block: 5, param: drive[0]!.id, value: clean[0] },
      { type: 'setParam', block: 5, param: drive[1]!.id, value: null },
      { type: 'setBypass', block: 5, bypass: false },
    ] });
    guard.forget(5);
    expect(guard.tripped().size).toBe(0);
    expect(guard.switchOn(song(true), 5)).toBeNull();
  });

  it('writes the params the engine restored on a block with no footswitch', () => {
    const guard = new Guard();
    const synth = descriptor('confu.synth').params;
    const params = synth.map((p) => p.default);
    params[1] = synth[1]!.min === synth[1]!.default ? synth[1]!.max : synth[1]!.min;
    guard.trip([{ block: 4, params }, { block: 99, params: [] }]);
    expect(guard.pending(song(false))).toEqual({ type: 'setParam', block: 4, param: synth[1]!.id, value: params[1] });
    guard.settled();
    expect(guard.pending(song(false))).toBeNull();
    expect(guard.tripped().size).toBe(0);
  });
});
