// The page's words come from the strings table (words.js).

import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import test from 'node:test';

import { WORDS, fill } from '../words.js';

const dir = new URL('../', import.meta.url);
const read = (name) => readFileSync(new URL(name, dir), 'utf8');

/** The text of every string in `source`, its comments passed over. */
function literals(source) {
  const token = /\/\*[\s\S]*?\*\/|\/\/[^\n]*|'((?:\\.|[^'\\\n])*)'|"((?:\\.|[^"\\\n])*)"|`((?:\\.|[^`\\])*)`/g;
  return [...source.matchAll(token)].map((m) => m[1] ?? m[2] ?? m[3]).filter((text) => text !== undefined);
}

/** Whether `text` reads as words: two in a row. A shader is no sentence. */
const wordy = (text) => !text.startsWith('#version') && /[a-z]{2,},? [a-z]{2,}/.test(text);

test('audio-host.page-messages-in-strings: the page holds no wording of its own', () => {
  assert.ok(wordy('A sentence of the page.') && !wordy('(pointer: coarse)'));
  assert.deepEqual(literals("a('one two'); // don't\nb(`three ${x} four`);"), ['one two', 'three ${x} four']);
  const scripts = readdirSync(dir).filter((name) => name.endsWith('.js') && name !== 'words.js');
  assert.ok(scripts.length > 8, `${scripts}`);
  const page = read('index.html');
  const [, body, script] = /<body>([\s\S]*?)<script type="module">([\s\S]*?)<\/script>/.exec(page);
  const sources = [...scripts.map((name) => [name, read(name)]), ['index.html', script]];
  const own = sources.flatMap(([name, source]) => literals(source).filter(wordy).map((text) => `${name}: ${text}`));
  own.push(...body.split(/<[^>]*>/).filter(wordy).map((text) => `index.html: ${text}`));
  assert.deepEqual(own, []);
  // Each of the words is said somewhere, and every word asked for is there.
  const used = new Set(sources.flatMap(([, source]) => [...source.matchAll(/WORDS\.(\w+)/g)].map((m) => m[1])));
  assert.deepEqual([...used].sort(), Object.keys(WORDS).sort());
});

test('audio-host.page-messages-in-strings: the status line leaves the bar and beat to the screen, which knows the time signature', () => {
  for (const line of [WORDS.PLAYING, WORDS.STOPPED]) assert.doesNotMatch(line, /\{\}\.\{\}/);
});

test('audio-host.page-messages-in-strings: each value takes its place, whatever it holds', () => {
  assert.equal(fill(WORDS.UNLOADED, '{} $&.json', WORDS.NOT_SETTINGS),
    '{} $&.json was not loaded. It is not a CONFUstudio settings file.');
});
