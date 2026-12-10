// The master bar's clear key: delete the selected track, group or return,
// or, with the master selected, reset the mix to a neutral fresh start.
// Each is one edit, so one undo brings it back.

import type { DocumentCommand, Group, SongDocument } from '../document';
import { descriptor } from '../params';
import type { Track } from './controls';
import { paramCommands, songBlocks } from './guard';
import { groupOf, members } from './groups';
import { letterOf, returnName } from './returns';

/** Track faders after a reset: headroom for many tracks summing. Groups,
 * returns and the master sit at unity. */
export const RESET_TRACK_DB = -3;

/** Every block back to its default, track faders at `RESET_TRACK_DB`;
 * instruments keep their sound and pedals stay in place. */
export function resetMix(song: SongDocument): DocumentCommand | null {
  const channels = new Set(song.routing.voices.map((voice) => voice.channel));
  const commands = songBlocks(song).flatMap(({ block, insert }) => {
    if (!insert && !['confu.mixer', 'confu.group', 'confu.master', 'confu.limiter'].includes(block.module)) return [];
    const params = descriptor(block.module).params.map((p) => {
      const channel = /^ch(\d+)_gain$/.exec(p.id)?.[1];
      return block.module === 'confu.mixer' && channel && channels.has(Number(channel) - 1) ? RESET_TRACK_DB : p.default;
    });
    return paramCommands(song, block, params);
  });
  if (!commands.length) return null;
  return commands.length === 1 ? commands[0]! : { type: 'batch', commands };
}

/** Removing tracks, and each voice left without a track. */
function removeTracks(song: SongDocument, lanes: Track[]): DocumentCommand[] {
  const gone = new Set(lanes.map((lane) => lane.id));
  const voices = new Set(lanes.map((lane) => lane.instrument));
  return [
    ...lanes.map((lane): DocumentCommand => ({ type: 'removeTrack', track: lane.id })),
    ...[...voices].filter((voice) => song.tracks.every((lane) => lane.instrument !== voice || gone.has(lane.id)))
      .map((instrument): DocumentCommand => ({ type: 'removeVoice', instrument })),
  ];
}

export type ClearTarget =
  | { kind: 'reset'; name: string }
  | { kind: 'track'; name: string; lanes: Track[] }
  | { kind: 'group'; name: string; group: Group; lanes: Track[] }
  | { kind: 'return'; name: string; send: number };

/** What the clear key acts on, or why it cannot: a song keeps one track. */
export function clearTarget(song: SongDocument, chain: 'voice' | 'group' | 'master' | 'return', track: Track | undefined,
  send: number): ClearTarget | string {
  if (chain === 'master') return { kind: 'reset', name: 'Mix' };
  if (chain === 'return') {
    const entry = song.routing.returns.find((candidate) => candidate.send === send);
    return entry ? { kind: 'return', name: `${letterOf(send)} ${returnName(entry)}`, send } : 'No return selected';
  }
  if (!track) return 'No track selected';
  const group = chain === 'group' ? groupOf(song, track) : undefined;
  const lanes = group ? members(song, group) : [track];
  if (lanes.length >= song.tracks.length) return 'A song keeps at least one track';
  return group ? { kind: 'group', name: group.name, group, lanes } : { kind: 'track', name: track.name, lanes };
}

/** The one edit that carries out `target`. */
export function clearCommand(song: SongDocument, target: ClearTarget): DocumentCommand | null {
  switch (target.kind) {
    case 'reset': return resetMix(song);
    case 'return': return { type: 'removeReturn', send: target.send };
    case 'track': return { type: 'batch', commands: removeTracks(song, target.lanes) };
    case 'group': return { type: 'batch', commands: [{ type: 'ungroup', group: target.group.strip.id }, ...removeTracks(song, target.lanes)] };
  }
}

/** The screen's warning: what goes, in a few words. */
export function clearWarning(target: ClearTarget): string {
  switch (target.kind) {
    case 'reset': return 'Faders, EQ, sends and pedal settings go back to neutral. The music keeps playing.';
    case 'return': return `Return ${target.name} and its pedal go; every send to it stops.`;
    case 'track': return `${target.name}, its patterns and its pedals go.`;
    case 'group': return `The group, its pedals and its ${target.lanes.length} track${target.lanes.length === 1 ? '' : 's'} with their patterns go.`;
  }
}
