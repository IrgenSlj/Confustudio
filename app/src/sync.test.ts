import { expect, test } from 'vitest';
import { History } from './history';
import { compile, defaultSong, newStep, PATTERNS, type Song, STEPS } from './song';
import { applyOps, diff, engineState } from './sync';

/** A deterministic pseudo-random edit, as a user might make. */
function edit(song: Song, r: () => number): void {
  const t = song.tracks[Math.floor(r() * song.tracks.length)]!;
  const p = Math.floor(r() * PATTERNS);
  const i = Math.floor(r() * STEPS);
  switch (Math.floor(r() * 6)) {
    case 0:
      t.patterns[p]![i] = t.patterns[p]![i] ? null : newStep(r(), t.kind === 'melodic' ? 3 : undefined);
      break;
    case 1: {
      const s = (t.patterns[p]![i] ??= newStep());
      s.chance = r();
      s.ratchet = 1 + Math.floor(r() * 8);
      s.locks = r() < 0.5 ? {} : { level: r() };
      break;
    }
    case 2:
      song.tempo = 60 + Math.round(r() * 120);
      break;
    case 3:
      (song.params[7] ??= {}).kick_tune = 30 + r() * 90;
      break;
    case 4:
      song.arrangement.push({ pattern: p, bars: 1 + Math.floor(r() * 4) });
      break;
    case 5:
      song.arrangement.pop();
      break;
  }
}

function rng(seed: number): () => number {
  let x = seed;
  return () => {
    x = (x * 1_103_515_245 + 12_345) % 2_147_483_648;
    return x / 2_147_483_648;
  };
}

test('diff(a, b) applied to a gives exactly b, for random edit sequences', () => {
  for (let seed = 1; seed <= 25; seed++) {
    const r = rng(seed);
    let a = defaultSong();
    for (let n = 0; n < 40; n++) {
      const b = structuredClone(a);
      for (let k = 0; k < 1 + Math.floor(r() * 3); k++) edit(b, r);
      const [sa, sb] = [engineState(compile(a)), engineState(compile(b))];
      expect(applyOps(sa, diff(sa, sb))).toEqual(sb);
      a = b;
    }
  }
});

test('undo and redo walk back and forth exactly, and drags coalesce', () => {
  const r = rng(7);
  const songs: Song[] = [defaultSong()];
  const h = new History(structuredClone(songs[0]!));
  for (let n = 0; n < 30; n++) {
    const next = structuredClone(songs.at(-1)!);
    edit(next, r);
    songs.push(next);
    h.push(structuredClone(next), null, n * 1_000);
  }
  for (let n = songs.length - 2; n >= 0; n--) expect(h.undo()).toEqual(songs[n]);
  expect(h.undo()).toBeNull();
  for (let n = 1; n < songs.length; n++) expect(h.redo()).toEqual(songs[n]);

  const d = new History(0);
  for (let v = 1; v <= 10; v++) d.push(v, 'cutoff', 50_000 + v * 20);
  expect(d.undo()).toBe(0);
});

test('undo is fast: a full-song diff stays well under 5 ms at p95', () => {
  const r = rng(3);
  const song = defaultSong();
  for (let n = 0; n < 300; n++) edit(song, r);
  const times: number[] = [];
  let prev = song;
  for (let n = 0; n < 60; n++) {
    const next = structuredClone(prev);
    edit(next, r);
    const t0 = performance.now();
    diff(engineState(compile(prev)), engineState(compile(next)));
    times.push(performance.now() - t0);
    prev = next;
  }
  times.sort((x, y) => x - y);
  expect(times[Math.floor(times.length * 0.95)]!).toBeLessThan(5);
});
