// The TypeScript song code must agree with the Rust document core
// (crates/confu-doc) on the shared fixtures in tests/doc/, until the app
// uses confu-doc directly. Regenerate them from Rust:
//   CONFU_WRITE_FIXTURES=1 cargo test -p confu-doc --test fixtures

import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import { compile, defaultSong, migrate, morph } from './song';

const fixture = (name: string): unknown =>
  JSON.parse(readFileSync(new URL(`../../tests/doc/${name}`, import.meta.url), 'utf8'));

test('the factory song and its patch match Rust', () => {
  expect(defaultSong()).toEqual(fixture('factory-song.json'));
  expect(compile(defaultSong())).toEqual(fixture('factory-patch.json'));
});

test('a song with locks, conditions and an arrangement compiles like Rust', () => {
  const song = migrate(fixture('rich-song.json'));
  expect(song).not.toBeNull();
  expect(compile(song!)).toEqual(fixture('rich-patch.json'));
});

test('scenes morph like Rust, along each param curve', () => {
  const song = migrate(fixture('rich-song.json'))!;
  for (const [x, ops] of fixture('rich-morph.json') as [number, [number, number, number][]][]) {
    const got = morph(song, 0, 1, x);
    expect(got.map((o) => [o.slot, o.index])).toEqual(ops.map(([s, i]) => [s, i]));
    // Rust works in f32: compare to its precision.
    got.forEach((o, k) => expect(o.value).toBeCloseTo(ops[k]![2], 2));
  }
});

test('a v1 song migrates like Rust', () => {
  expect(migrate(fixture('v1-song.json'))).toEqual(fixture('v1-migrated.json'));
});
