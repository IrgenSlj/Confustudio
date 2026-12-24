// The journeys of the song kept in the browser, for browser.js: reloads, tabs
// that share it, a full disk, and the first version's library beside it.

import { PLAYING, RUNNING, boot, holds, press, steps } from './page.js';

/** The song and its undo outlive a reload; a second tab, here a frame of
 * the same site, takes the song as it stands, and the first says so, plays
 * on, and opens it again at a key, or by itself while stopped once the
 * second is gone. */
export async function outlives(page, url, mod) {
  const reads = async (count, what, frame) => page.until(`${steps(frame)} === '${count}'`, what, 10_000);
  await page.key('Digit1', '1');
  const before = await page.eval(steps());
  // The first arrow only shows where the hand is.
  for (const key of ['ArrowRight', 'ArrowRight', 'Enter']) await page.key(key, key);
  await page.until(`${steps()} !== '${before}'`, 'a step goes on or off');
  const after = await page.eval(steps());
  await boot(page, url);
  await page.key('Digit1', '1');
  await reads(after, 'the reloaded page has the step as it was put');
  await page.key('KeyZ', 'z', mod);
  await reads(before, 'and its undo');

  const elsewhere = async () => {
    await page.eval(`(() => {
      globalThis.__left = true;
      const tab = document.createElement('iframe');
      tab.id = 'tab';
      tab.width = tab.height = 900;
      tab.src = ${JSON.stringify(url)};
      document.body.append(tab);
    })()`);
    await holds(page, 'Go on here', true, 'the first tab says the song is open in another');
    await reads(before, 'the second tab opens the song', `document.getElementById('tab').contentWindow`);
  };
  const back = `!globalThis.__left && ${RUNNING}`;
  await elsewhere();
  await page.until(PLAYING, 'the first tab plays on');
  await press(page, 'Go on here');
  await page.until(back, 'its key opens the song in it again', 10_000);
  await reads(before, 'as it was');
  await elsewhere();
  await page.eval(`document.getElementById('tab').remove()`);
  await page.until(back, 'a stopped tab opens the song by itself when the other is gone', 10_000);
  await reads(before, 'as it was');
  await boot(page, url);
  return `${before}, ${after} and back`;
}

/** A full disk says so and loses nothing: once there is room the song goes in
 * by itself, over the same open database, and the page says that too. A
 * newer version of the page gets the database when it asks. */
export async function fullStorage(page, url) {
  const told = (words, what) => page.until(`document.getElementById('told').textContent.includes(${JSON.stringify(words)})`, what, 15_000);
  const edit = async (keys) => {
    const before = await page.eval(steps());
    for (const key of keys) await page.key(key, key);
    await page.until(`${steps()} !== '${before}'`, 'a step goes on or off');
    return page.eval(steps());
  };
  await page.eval(`(() => {
    const { add, put } = IDBObjectStore.prototype;
    const { open } = IDBFactory.prototype;
    globalThis.__opens = 0;
    IDBFactory.prototype.open = function (...asked) { globalThis.__opens++; return open.apply(this, asked); };
    for (const [name, write] of Object.entries({ add, put })) IDBObjectStore.prototype[name] = function (...asked) {
      if (globalThis.__full) throw new DOMException('test', 'QuotaExceededError');
      return write.apply(this, asked);
    };
    globalThis.__full = true;
  })()`);
  await page.key('Digit1', '1');
  const before = await page.eval(steps());
  // The first arrow only shows where the hand is.
  await edit(['ArrowRight', 'ArrowRight', 'Enter']);
  await told('not being kept: a reload loses it. The browser has no room left.', 'a full disk is told');
  const after = await edit(['ArrowRight', 'Enter']);
  await page.eval('globalThis.__full = false');
  await told('is kept in this browser', 'with room again the song goes in, and the page says so');
  const opens = await page.eval('globalThis.__opens');
  if (opens) throw new Error(`the database was opened ${opens} times more`);
  await boot(page, url);
  await page.key('Digit1', '1');
  await page.until(`${steps()} === '${after}'`, 'the reloaded page has both edits');

  const next = await page.eval(`new Promise((done, failed) => {
    const asked = indexedDB.open('confu.studio', 1000);
    asked.onblocked = () => failed(new Error('the page holds on to its database'));
    asked.onerror = () => failed(asked.error);
    asked.onsuccess = () => (asked.result.close(), done(asked.result.version));
  })`);
  if (next !== 1000) throw new Error(`the database is at version ${next}`);
  await edit(['ArrowRight', 'Enter']);
  await told('not being kept', 'the older page says that it stores nothing now');
  // The journeys after this one need a database of this version.
  await page.eval(`new Promise((done, failed) => {
    const gone = indexedDB.deleteDatabase('confu.studio');
    gone.onsuccess = () => done(true);
    gone.onerror = gone.onblocked = () => failed(new Error('the database stays'));
  })`);
  await boot(page, url);
  return `${before}, ${after} and back`;
}

/** A tab whose last edits are not stored when another takes the song keeps
 * them in a copy of its own, offered there and after a reload until it is
 * saved; the song the other tab has stays as it was. */
export async function lastEdits(page, url) {
  const reads = (count, what, frame) => page.until(`${steps(frame)} === '${count}'`, what, 10_000);
  const OFFER = `document.getElementById('offer')`;
  await page.key('Digit1', '1');
  const before = await page.eval(steps());
  await page.eval(`(() => {
    const { add, put } = IDBObjectStore.prototype;
    for (const [name, write] of Object.entries({ add, put })) IDBObjectStore.prototype[name] = function (...asked) {
      if (globalThis.__full) throw new DOMException('test', 'QuotaExceededError');
      return write.apply(this, asked);
    };
    globalThis.__full = true;
  })()`);
  for (const key of ['ArrowRight', 'ArrowRight', 'Enter']) await page.key(key, key);
  await page.until(`${steps()} !== '${before}'`, 'a step goes on or off');
  const after = await page.eval(steps());
  await page.until(`document.getElementById('told').textContent.includes('not being kept')`, 'the edit is not stored');
  await page.eval(`(() => {
    globalThis.__full = false;
    const tab = document.createElement('iframe');
    tab.id = 'tab';
    tab.width = tab.height = 900;
    tab.src = ${JSON.stringify(url)};
    document.body.append(tab);
  })()`);
  await holds(page, 'Go on here', true, 'the other tab takes the song');
  await page.until(`!${OFFER}.hidden && document.getElementById('told').textContent.includes('a copy')`, 'the edits are offered in a copy');
  await reads(before, 'the other tab has the song as it was stored', `document.getElementById('tab').contentWindow`);

  await boot(page, url);
  await page.key('Digit1', '1');
  await reads(before, 'nothing was merged into the song');
  await page.until(`!${OFFER}.hidden`, 'the copy is still offered');
  await page.eval(`(() => {
    const click = HTMLAnchorElement.prototype.click;
    HTMLAnchorElement.prototype.click = function () {
      HTMLAnchorElement.prototype.click = click;
      fetch(this.href).then((r) => r.blob()).then((b) => (globalThis.__song = new File([b], this.download)));
    };
    ${OFFER}.click();
  })()`);
  await page.until(`globalThis.__song?.name.endsWith('.confu') && ${OFFER}.hidden`, 'the copy is saved as a .confu file');
  await page.eval(`(() => {
    const chosen = new DataTransfer();
    chosen.items.add(globalThis.__song);
    const input = document.getElementById('song');
    input.files = chosen.files;
    input.dispatchEvent(new Event('change'));
  })()`);
  await reads(after, 'which holds the edits');
  await boot(page, url);
  if (!(await page.eval(`${OFFER}.hidden`))) throw new Error('a copy already saved is offered again');
  return `${before} in the song, ${after} in the copy`;
}

/** The first version's library, on the same site, is byte for byte as it was
 * after this version starts, stores and reloads. */
export async function legacyLibrary(page, url) {
  const library = `new Promise((done, failed) => {
    const asked = indexedDB.open('confustudio');
    asked.onerror = () => failed(asked.error);
    asked.onsuccess = async () => {
      const db = asked.result;
      const all = {};
      for (const name of db.objectStoreNames) all[name] = await new Promise((got) => {
        db.transaction(name).objectStore(name).getAll().onsuccess = ({ target }) => got(target.result.map((v) => ({ ...v, bytes: v.bytes && [...v.bytes] })));
      });
      const kept = Object.entries(localStorage).filter(([key]) => /^confu\\.(song|lastSong)/.test(key)).sort();
      done(JSON.stringify([db.version, all, kept]));
      db.close();
    };
  })`;
  await page.eval(`new Promise((done, failed) => {
    const asked = indexedDB.open('confustudio', 3);
    asked.onerror = () => failed(asked.error);
    asked.onupgradeneeded = () => { for (const name of ['songs', 'presets', 'assets']) asked.result.createObjectStore(name, { keyPath: 'id' }); };
    asked.onsuccess = () => {
      const db = asked.result;
      const tx = db.transaction(['songs', 'presets', 'assets'], 'readwrite');
      tx.objectStore('songs').put({ id: 'one', name: 'Old song', updated: 1, song: '{"tempo":120}' });
      tx.objectStore('presets').put({ id: 'two', name: 'Old sound', module: 'confu.acid', version: 1, params: { cutoff: 0.5 } });
      tx.objectStore('assets').put({ id: 'three', bytes: new Uint8Array([0, 1, 254, 255]) });
      tx.oncomplete = () => (db.close(), localStorage.setItem('confu.lastSong', 'one'), localStorage.setItem('confu.song.v2', '{"tempo":99}'), done(true));
    };
  })`);
  const before = await page.eval(library);
  if (!before.includes('Old song') || !before.includes('254') || !before.includes('confu.song.v2')) throw new Error(`the old library is not there: ${before}`);
  await boot(page, url);
  await page.key('Digit1', '1');
  const was = await page.eval(steps());
  for (const key of ['ArrowRight', 'ArrowRight', 'Enter']) await page.key(key, key);
  await page.until(`${steps()} !== '${was}'`, 'a step goes on or off');
  const now = await page.eval(steps());
  await boot(page, url);
  await page.key('Digit1', '1');
  await page.until(`${steps()} === '${now}'`, 'this version keeps its own song');
  const after = await page.eval(library);
  if (after !== before) throw new Error(`the old library changed from ${before} to ${after}`);
  return `${before.length} characters, all the same`;
}
