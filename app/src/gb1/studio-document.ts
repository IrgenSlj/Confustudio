import type { SongDocument } from '../document';

/** Reserve IDs for one atomic document command. */
export function freshIds(song: SongDocument, count: number): number[] {
  const occupied = new Set([
    ...song.tracks.map((lane) => lane.id),
    ...song.routing.voices.flatMap((voice) => [voice.instrument.id, ...voice.effects.map((effect) => effect.id)]),
    song.routing.mixer, ...song.routing.returns, song.routing.limiter, ...song.routing.master.map((effect) => effect.id),
  ]);
  const ids = [];
  for (let id = 0; ids.length < count; id++) {
    if (!occupied.has(id)) ids.push(id);
  }
  return ids;
}
