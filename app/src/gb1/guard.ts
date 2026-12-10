// The app side of the engine guard (crates/confu-engine/src/guard.rs): a
// block that made bad audio is shown and written into the song.
//
// - A tripped insert switches off in the song (one edit), so a reload never
//   replays the fault, and its light flashes red until switched on.
//   Switching it on restores the params that last played clean and turns it
//   on, as one undoable edit.
// - Any other block already took its clean params in the engine; the song
//   follows in one edit.

import type { Block, BlockId, DocumentCommand, SongDocument } from '../document';
import { descriptor } from '../params';

export interface Trip {
  block: BlockId;
  /** Clean params in descriptor order. */
  params: number[];
}

/** Every block of the song, inserts flagged. */
export function songBlocks(song: SongDocument): { block: Block; insert: boolean }[] {
  const { routing } = song;
  const inserts = (effects: Block[]) => effects.map((block) => ({ block, insert: true }));
  return [
    ...routing.voices.flatMap((v) => [{ block: v.instrument, insert: false }, ...inserts(v.effects)]),
    ...(routing.groups ?? []).flatMap((g) => [{ block: g.strip, insert: false }, ...inserts(g.effects)]),
    ...routing.returns.flatMap((r) => inserts(r.effects)),
    ...inserts(routing.master),
    { block: { id: routing.mixer, module: 'confu.mixer' }, insert: false },
    { block: { id: routing.bus, module: 'confu.master' }, insert: false },
    { block: { id: routing.limiter, module: 'confu.limiter' }, insert: false },
  ];
}

/** Commands that set `block`'s song params to `params` (defaults as null). */
export function paramCommands(song: SongDocument, block: Block, params: readonly number[]): DocumentCommand[] {
  const current = song.params[block.id] ?? {};
  return descriptor(block.module).params.flatMap((p, i) => {
    const v = params[i];
    if (v === undefined) return [];
    const value = v === p.default ? null : v;
    return (current[p.id] ?? null) === value ? [] : [{ type: 'setParam', block: block.id, param: p.id, value }];
  });
}

function one(commands: DocumentCommand[]): DocumentCommand | null {
  if (commands.length === 0) return null;
  return commands.length === 1 ? commands[0]! : { type: 'batch', commands };
}

export class Guard {
  /** Tripped inserts and the params switching them on restores. */
  private inserts = new Map<BlockId, number[]>();
  /** Other blocks whose engine params the song has yet to follow. */
  private others = new Map<BlockId, number[]>();

  /** Records trips; read the edit they need with `pending`. */
  trip(trips: readonly Trip[]): void {
    for (const { block, params } of trips) {
      // Stored until the song says what the block is.
      this.others.set(block, params);
    }
  }

  /** Tripped inserts, for their lights. */
  tripped(): ReadonlySet<BlockId> {
    return new Set(this.inserts.keys());
  }

  /** The one edit that writes the trips into `song`, if any is due. Call
   * `settled` once it applies. */
  pending(song: SongDocument): DocumentCommand | null {
    const commands: DocumentCommand[] = [];
    const blocks = new Map(songBlocks(song).map((entry) => [entry.block.id, entry]));
    for (const [id, params] of this.others) {
      const entry = blocks.get(id);
      if (!entry) this.others.delete(id);
      else if (entry.insert) {
        this.inserts.set(id, params);
        this.others.delete(id);
      } else commands.push(...paramCommands(song, entry.block, params));
    }
    for (const id of this.inserts.keys()) {
      const block = blocks.get(id)?.block;
      if (!block) this.inserts.delete(id);
      else if (!block.bypass) commands.push({ type: 'setBypass', block: id, bypass: true });
    }
    return one(commands);
  }

  forget(id: BlockId): void {
    this.inserts.delete(id);
  }

  /** The trip edit applied. */
  settled(): void {
    this.others.clear();
  }

  /** Switching a tripped insert on: its clean params and on, as one edit.
   * Null when `id` is not tripped. Call `forget` once it applies. */
  switchOn(song: SongDocument, id: BlockId): DocumentCommand | null {
    const params = this.inserts.get(id);
    const block = songBlocks(song).find((entry) => entry.block.id === id)?.block;
    if (!params || !block) return null;
    return { type: 'batch', commands: [...paramCommands(song, block, params), { type: 'setBypass', block: id, bypass: false }] };
  }
}
