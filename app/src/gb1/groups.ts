import type { BlockId, Group, SongDocument } from '../document';
import type { Track } from './controls';

/** One column of the track rail and the console above it: a track key, or a
 * group's own key (its header, before its first member, as in Ableton). */
export type Column =
  | { kind: 'track'; lane: Track; index: number; group: Group | undefined }
  | { kind: 'group'; group: Group; bus: number; members: Track[] };

/** A run of columns drawn together: a group's header and members inside its
 * outline, or ungrouped tracks. */
export type Segment = { group: Group | undefined; columns: Column[] };

export const BUS_NAMES = ['A', 'B', 'C', 'D'] as const;

export function groupOf(song: SongDocument, lane: Track): Group | undefined {
  const strip = song.routing.voices.find((voice) => voice.instrument.id === lane.instrument)?.group;
  return strip === undefined ? undefined : song.routing.groups?.find((group) => group.strip.id === strip);
}

export function members(song: SongDocument, group: Group): Track[] {
  return song.tracks.filter((lane) => groupOf(song, lane)?.strip.id === group.strip.id);
}

/** The rail in display order. Grouping moves a group's tracks together, so
 * each group is normally one run; a group left empty sits at the end. */
export function segments(song: SongDocument, folded: ReadonlySet<BlockId> = new Set()): Segment[] {
  const groups = song.routing.groups ?? [];
  const placed = new Set<BlockId>();
  const out: Segment[] = [];
  song.tracks.forEach((lane, index) => {
    const group = groupOf(song, lane);
    const last = out.at(-1);
    const column: Column = { kind: 'track', lane, index, group };
    // A folded group shows only its own key; its tracks keep playing.
    const hidden = !!group && folded.has(group.strip.id);
    if (last && last.group?.strip.id === group?.strip.id) {
      if (!hidden) last.columns.push(column);
      return;
    }
    const head: Column[] = [];
    if (group && !placed.has(group.strip.id)) {
      placed.add(group.strip.id);
      head.push({ kind: 'group', group, bus: groups.indexOf(group), members: members(song, group) });
    }
    out.push({ group, columns: hidden ? head : [...head, column] });
  });
  for (const group of groups) {
    if (!placed.has(group.strip.id)) {
      out.push({ group, columns: [{ kind: 'group', group, bus: groups.indexOf(group), members: [] }] });
    }
  }
  return out;
}

export const columnsOf = (list: Segment[]): Column[] => list.flatMap((segment) => segment.columns);

/** Group membership after dropping a track at `index` (positions after it
 * is taken out): between two members of a group it joins that group; at a
 * group's edge it keeps what it had; elsewhere it leaves any group. */
export function groupAfterMove(song: SongDocument, id: BlockId, index: number): BlockId | null {
  const lane = song.tracks.find((candidate) => candidate.id === id);
  if (!lane) return null;
  const rest = song.tracks.filter((candidate) => candidate.id !== id);
  const left = rest[index - 1] && groupOf(song, rest[index - 1]!);
  const right = rest[index] && groupOf(song, rest[index]!);
  const own = groupOf(song, lane);
  if (left && left.strip.id === right?.strip.id) return left.strip.id;
  if (own && (left?.strip.id === own.strip.id || right?.strip.id === own.strip.id)) return own.strip.id;
  return null;
}

/** A short default name for a new group: "Group", then "Group 2" … */
export function groupName(song: SongDocument): string {
  const taken = new Set((song.routing.groups ?? []).map((group) => group.name));
  if (!taken.has('Group')) return 'Group';
  for (let n = 2; ; n++) if (!taken.has(`Group ${n}`)) return `Group ${n}`;
}
