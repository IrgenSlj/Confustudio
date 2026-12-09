import { describe, expect, it } from 'vitest';
import type { SongDocument } from './document';
import { readTrackFile, trackFile } from './track-file';

const song = {
  tracks: [
    { id: 4, name: 'Rhino', instrument: 9, kind: 'melodic', root: -1, rows: [0, 1, 2], gate: 0.75 },
    { id: 5, name: 'Snare', instrument: 10, kind: 'drum', note: 1 },
  ],
  routing: { voices: [
    { channel: 0, instrument: { id: 9, module: 'confu.mono' }, effects: [] },
    { channel: 1, instrument: { id: 10, module: 'confu.drums' }, effects: [] },
  ] },
  params: { 9: { glide: 0.2 } },
} as unknown as SongDocument;

describe('track files', () => {
  it('round-trips one track\'s machine, module and params', () => {
    const file = trackFile(song, 4)!;
    expect(file).toMatchObject({ format: 'confustudio-track', version: 1, name: 'Rhino', module: 'confu.mono',
      machine: { kind: 'melodic', root: -1, rows: [0, 1, 2], gate: 0.75 }, params: { glide: 0.2 } });
    expect(readTrackFile(JSON.parse(JSON.stringify(file)))).toEqual({ name: 'Rhino', module: 'confu.mono', machine: file.machine, params: { glide: 0.2 } });
    expect(readTrackFile(trackFile(song, 5))).toMatchObject({ module: 'confu.drums', machine: { kind: 'drum', note: 1 } });
  });

  it('refuses other files and unknown modules, drops unknown params and clamps the rest', () => {
    expect(readTrackFile({ format: 'confustudio-presets', presets: [] })).toBeUndefined();
    expect(readTrackFile({ ...trackFile(song, 4), module: 'confu.nothing' })).toBeUndefined();
    expect(readTrackFile({ ...trackFile(song, 4), module: 'confu.echo' })).toBeUndefined();
    expect(readTrackFile({ ...trackFile(song, 4), module: 'confu.drums' })).toBeUndefined();
    const read = readTrackFile({ ...trackFile(song, 4), params: { glide: 1e9, gone: 1 } })!;
    expect(Object.keys(read.params)).toEqual(['glide']);
    expect(read.params.glide).toBeLessThan(1e9);
  });
});
