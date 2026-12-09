import type { Return, SongDocument } from '../document';
import { MAX_RETURNS, SEND_LETTERS } from '../document';
import { blockDescriptor } from '../params';

/** Short pedal names for keys, strip heads and send knobs. */
const SHORT: Record<string, string> = {
  'confu.delay': 'Delay', 'confu.reverb': 'Reverb', 'confu.echo': 'Echo', 'confu.saturator': 'Sat',
  'confu.fuzz': 'Fuzz', 'confu.ensemble': 'Chorus', 'confu.overdrive': 'Drive', 'confu.distortion': 'Dist', 'confu.compressor': 'Comp',
  'confu.ducker': 'Duck', 'confu.eq': 'EQ', 'confu.punch': 'Punch',
};

/** A return's capital letter, A..H. */
export function letterOf(send: number): string {
  return SEND_LETTERS[send]!.toUpperCase();
}

/** What a return is called: its pedal's short name, or its letter while empty. */
export function returnName(entry: Return): string {
  const pedal = entry.effects[0];
  return pedal ? SHORT[pedal.module] ?? blockDescriptor(pedal.module).name : `Return ${letterOf(entry.send)}`;
}

/** The first send with no return, or none when all eight are open. */
export function freeSend(song: SongDocument): number | null {
  const used = new Set(song.routing.returns.map((entry) => entry.send));
  for (let send = 0; send < MAX_RETURNS; send++) if (!used.has(send)) return send;
  return null;
}

/** A return pedal's two strip knobs: its first controls past the blend,
 * which a return always runs fully wet. */
export function stripKnobs(module: string): string[] {
  return blockDescriptor(module).block.controls.filter((id) => id !== 'mix' && id !== 'dry').slice(0, 2);
}
