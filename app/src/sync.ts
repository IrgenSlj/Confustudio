// Keeps a running engine in step with the song: the engine state a song
// implies is derived from `compile()`, and moving from one song to another
// sends only the records that differ. Undo, redo and song switches use it,
// so they work while playing.

import { descriptor } from './params';

export type EngineOp =
  | { kind: 'data'; slot: number; offset: number; values: number[] }
  | { kind: 'param'; slot: number; index: number; value: number }
  | { kind: 'tempo'; bpm: number };

interface CompiledModule {
  slot: number;
  type: string;
  params?: Record<string, number>;
  data?: number[][];
}

interface Compiled {
  tempo: number;
  modules: CompiledModule[];
}

/** Everything the engine holds for a patch, as comparable keys. */
export function engineState(patch: object): Map<string, string> {
  const p = patch as Compiled;
  const state = new Map<string, string>();
  state.set('tempo', String(p.tempo));
  for (const m of p.modules) {
    descriptor(m.type).params.forEach((d, i) => {
      state.set(`p:${m.slot}:${i}`, String(m.params?.[d.id] ?? d.default));
    });
    for (const [offset, ...values] of m.data ?? []) {
      state.set(`d:${m.slot}:${offset}`, JSON.stringify(values));
    }
  }
  return state;
}

/** Records that turn the engine state of `prev` into that of `next`. */
export function diff(prev: Map<string, string>, next: Map<string, string>): EngineOp[] {
  const ops: EngineOp[] = [];
  const op = (key: string, value: string | undefined): void => {
    const [kind, slot, index] = key.split(':');
    if (key === 'tempo') ops.push({ kind: 'tempo', bpm: Number(value) });
    else if (kind === 'p') ops.push({ kind: 'param', slot: Number(slot), index: Number(index), value: Number(value) });
    else if (kind === 'd') {
      // A removed record is written as "empty": an off step, or an
      // arrangement row of 0 bars (the end marker).
      const values = value === undefined ? [0, 0] : (JSON.parse(value) as number[]);
      ops.push({ kind: 'data', slot: Number(slot), offset: Number(index), values });
    }
  };
  for (const [key, value] of next) if (prev.get(key) !== value) op(key, value);
  for (const key of prev.keys()) if (!next.has(key)) op(key, undefined);
  return ops;
}

/** The state after applying `ops` (what the engine ends up holding). */
export function applyOps(state: Map<string, string>, ops: EngineOp[]): Map<string, string> {
  const out = new Map(state);
  for (const o of ops) {
    if (o.kind === 'tempo') out.set('tempo', String(o.bpm));
    else if (o.kind === 'param') out.set(`p:${o.slot}:${o.index}`, String(o.value));
    else if (o.values.length === 2 && o.values[0] === 0 && o.values[1] === 0) out.delete(`d:${o.slot}:${o.offset}`);
    else out.set(`d:${o.slot}:${o.offset}`, JSON.stringify(o.values));
  }
  return out;
}
