// One track's instrument as a file: the track's name and machine, its voice's
// instrument module and that instrument's params, in the song JSON's own
// shapes (TrackSettings without ids, `voice.instrument.module`,
// `song.params[block]`). Export writes it from the instrument panel; the
// picker's Import tile reads it back as a new track. Patterns, effects and
// samples stay with the song. The Rust document validates the insert.

import type { SongDocument, TrackMachine } from './document';
import { moduleDescriptors } from './params';

export interface TrackFile {
  format: 'confustudio-track';
  version: 1;
  name: string;
  machine: TrackMachine;
  /** Registry module id of the track's instrument, e.g. `confu.mono`. */
  module: string;
  /** The module's descriptor version when the file was written. */
  moduleVersion: number;
  /** Param id → value; params left out play their default. */
  params: Record<string, number>;
}

/** The file for `trackId` in `song`, or undefined when the track has no voice. */
export function trackFile(song: SongDocument, trackId: number): TrackFile | undefined {
  const track = song.tracks.find((lane) => lane.id === trackId);
  const voice = track && song.routing.voices.find((candidate) => candidate.instrument.id === track.instrument);
  if (!track || !voice) return undefined;
  const machine: TrackMachine = track.kind === 'drum'
    ? { kind: 'drum', note: track.note }
    : { kind: 'melodic', root: track.root, rows: [...track.rows], gate: track.gate };
  const module = voice.instrument.module;
  const version = moduleDescriptors.find((d) => d.id === module)?.version ?? 0;
  return { format: 'confustudio-track', version: 1, name: track.name, machine, module, moduleVersion: version, params: { ...(song.params[voice.instrument.id] ?? {}) } };
}

/** Validates untrusted file data. Unknown modules and machines are refused;
 * params the module no longer has are dropped and the rest clamped. */
export function readTrackFile(data: unknown): Omit<TrackFile, 'format' | 'version' | 'moduleVersion'> | undefined {
  const file = data as Partial<TrackFile> | null;
  if (!file || file.format !== 'confustudio-track' || typeof file.module !== 'string') return undefined;
  const design = moduleDescriptors.find((d) => d.id === file.module);
  if (!design || design.kind !== 'instrument') return undefined;
  const machine = file.machine as Partial<TrackMachine> | undefined;
  let read: TrackMachine;
  if (machine?.kind === 'drum' && Number.isInteger(machine.note)) {
    read = { kind: 'drum', note: machine.note! };
  } else if (machine?.kind === 'melodic' && Number.isInteger(machine.root) && Array.isArray(machine.rows)
    && machine.rows.length > 0 && machine.rows.every((row) => Number.isInteger(row)) && typeof machine.gate === 'number' && Number.isFinite(machine.gate)) {
    read = { kind: 'melodic', root: machine.root!, rows: [...machine.rows], gate: machine.gate };
  } else return undefined;
  if ((read.kind === 'drum') !== (file.module === 'confu.drums')) return undefined;
  const params: Record<string, number> = {};
  for (const [id, value] of Object.entries(file.params ?? {})) {
    const param = design.params.find((p) => p.id === id);
    if (param && typeof value === 'number' && Number.isFinite(value)) params[id] = Math.max(param.min, Math.min(param.max, value));
  }
  const name = typeof file.name === 'string' && file.name.trim() ? file.name.trim().slice(0, 8) : design.name.slice(0, 8);
  return { name, machine: read, module: file.module, params };
}
