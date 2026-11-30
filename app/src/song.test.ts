import { expect, test } from 'vitest';
import { compile, defaultSong, encodeStep, migrateV1, newStep, stepOffset, type MelodicTrack } from './song';
import { descriptor } from './params';

test('steps encode to the engine record layout', () => {
  const song = defaultSong();
  const kick = song.tracks[0]!;
  const cutoff = descriptor('confu.drums').params.findIndex((p) => p.id === 'kick_tune');
  const step = { ...newStep(0.5), chance: 0.25, condition: 22, ratchet: 3, micro: 0.1, locks: { kick_tune: 60 } };
  expect(encodeStep(kick, step)).toEqual([0, 0.5, 0.25, 0.1, 0.5, 22, 3, cutoff, 60, -1, 0, -1, 0, -1, 0]);
  expect(encodeStep(kick, null)).toEqual([0, 0]);
  const bass = song.tracks.find((t) => t.name === 'Bass') as MelodicTrack;
  expect(encodeStep(bass, newStep(1, 7))[0]).toBeCloseTo(-2.25 + 1);
  expect(stepOffset(2, 5)).toBe(133);
});

test('compile writes only the steps that exist', () => {
  const patch = compile(defaultSong()) as { modules: { slot: number; data?: number[][] }[] };
  const kickSeq = patch.modules.find((m) => m.slot === 0)!;
  expect(kickSeq.data!.map((d) => d[0])).toEqual([0, 4, 8, 12, 15]);
  expect(kickSeq.data![0]!.length).toBe(16);
});

test('a v1 song becomes pattern 1 of v2', () => {
  const v1 = {
    version: 1 as const,
    tempo: 99,
    swing: 0.1,
    drums: [{ name: 'Kick', note: 0, steps: [1, 0, 0.4, ...Array(13).fill(0)] }],
    bass: { steps: [3, ...Array(15).fill(null)] },
    lead: { steps: Array(16).fill(null) },
    params: {},
  };
  const song = migrateV1(v1);
  expect(song.version).toBe(4);
  expect(song.tempo).toBe(99);
  const kick = song.tracks[0]!.patterns[0]!;
  expect(kick[0]?.velocity).toBe(1);
  expect(kick[1]).toBeNull();
  expect(kick[2]?.velocity).toBe(0.4);
  expect(song.tracks.find((t) => t.name === 'Bass')!.patterns[0]![0]?.row).toBe(3);
  expect(song.tracks[0]!.patterns[1]!.every((s) => s === null)).toBe(true);
});
