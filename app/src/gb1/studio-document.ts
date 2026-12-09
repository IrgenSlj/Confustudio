import type { SongDocument } from '../document';

/** Reserve IDs for one atomic document command. */
export function freshIds(song: SongDocument, count: number): number[] {
  const occupied = new Set([
    ...song.tracks.map((lane) => lane.id),
    ...song.routing.voices.flatMap((voice) => [voice.instrument.id, ...voice.effects.map((effect) => effect.id)]),
    song.routing.mixer, ...song.routing.returns.flatMap((r) => r.effects.map((effect) => effect.id)), song.routing.bus, song.routing.limiter, ...song.routing.master.map((effect) => effect.id),
    ...(song.routing.groups ?? []).flatMap((group) => [group.strip.id, ...group.effects.map((effect) => effect.id)]),
  ]);
  const ids = [];
  for (let id = 0; ids.length < count; id++) {
    if (!occupied.has(id)) ids.push(id);
  }
  return ids;
}

/** Mixer channels free for new voices, lowest first. */
export function freeChannels(song: SongDocument, total: number): number[] {
  const used = new Set(song.routing.voices.map((voice) => voice.channel));
  return Array.from({ length: total }, (_, i) => i).filter((i) => !used.has(i));
}

/** Splits every lane but the first off a shared instrument: each gets its own
 * voice and mixer channel. None when there are not enough free channels. */
export function splitCommands(song: SongDocument, instrument: number, total: number) {
  const lanes = song.tracks.filter((lane) => lane.instrument === instrument).slice(1);
  const channels = freeChannels(song, total);
  if (!lanes.length || channels.length < lanes.length) return null;
  const ids = freshIds(song, lanes.length);
  return lanes.map((lane, i) => ({ type: 'splitTrack' as const, track: lane.id, instrument: ids[i]!, channel: channels[i]! }));
}
