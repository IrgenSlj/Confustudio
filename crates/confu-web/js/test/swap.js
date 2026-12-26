// The journey of a cap of one's own (settings.knob-caps), for browser.js.

import { crc32, deflateSync } from 'node:zlib';
import { boot, holds, press } from './page.js';
import { asks, catchSong, choose, told } from './sampler.js';

/** Says how far the picture gets on its own: the page has one sentence for
 * every fault of a file. */
const STEPS = `(async () => {
  const file = globalThis.__cap;
  const seen = [file.size + ' bytes'];
  const step = async (name, work) => {
    const late = new Promise((done) => setTimeout(done, 3000, 'no answer'));
    seen.push(name + ': ' + (await Promise.race([work().then(() => 'ok', (error) => String(error)), late])));
  };
  const { all, read } = await import('./own-caps.js');
  await step('read', () => read(file));
  await step('decode', async () => {
    const image = new Image();
    image.src = URL.createObjectURL(file);
    await image.decode();
  });
  await step('stored caps', () => all());
  return seen.join(', ');
})()`;

/** A pink PNG, made here: GitHub's phone engine makes none from a canvas. */
function png(side, tall) {
  const part = (name, data) => {
    const body = Buffer.concat([Buffer.from(name), data]);
    const [size, sum] = [Buffer.alloc(4), Buffer.alloc(4)];
    size.writeUInt32BE(data.length);
    sum.writeUInt32BE(crc32(body));
    return Buffer.concat([size, body, sum]);
  };
  const head = Buffer.from([0, 0, 0, 0, 0, 0, 0, 0, 8, 2, 0, 0, 0]);
  head.writeUInt32BE(side, 0);
  head.writeUInt32BE(tall, 4);
  const row = Buffer.from([0, ...Array(side).fill([0xdb, 0x62, 0xbf]).flat()]);
  const rows = deflateSync(Buffer.concat(Array(tall).fill(row)));
  return Buffer.concat([
    Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'), part('IHDR', head), part('IDAT', rows), part('IEND', Buffer.alloc(0)),
  ]);
}

/** A PNG `side` pixels wide and `tall` high goes on the BPM knob, outlives a
 * reload, goes out as a file, is deleted and comes back out of that file; one
 * that is not square is refused. */
export async function ownCap(page, url) {
  const settings = `localStorage.getItem('confu.settings') ?? ''`;
  const picture = (side, tall) => page.eval(`globalThis.__cap = new File(
    [Uint8Array.from(atob('${png(side, tall).toString('base64')}'), (c) => c.charCodeAt(0))],
    'Acorn.png', { type: 'image/png' })`);
  const open = async () => {
    await press(page, 'Settings');
    await holds(page, 'Swap knobs', true, 'the settings open');
    await press(page, 'Swap knobs');
    await holds(page, 'Import cap', true, 'the caps open');
    await holds(page, 'Dice', true, 'ours come');
  };
  await open();
  await picture(64, 32);
  await asks(page, 'Import cap', 'cap');
  await choose(page, 'cap', 'globalThis.__cap');
  await told(page, 'square PNG', 'one that is not square is refused');
  await picture(128, 128);
  await choose(page, 'cap', 'globalThis.__cap');
  await told(page, 'Acorn is on the knob', 'the cap comes in').catch(async (error) => {
    throw new Error(`${error.message}; ${await page.eval(STEPS)}`);
  });
  await page.until(`(${settings}).includes('"bpm":"own-')`, 'and is worn');

  await boot(page, url);
  await open();
  await holds(page, 'Acorn', true, 'the reloaded page has it');
  await catchSong(page);
  await press(page, 'Share cap');
  await page.until(`globalThis.__song?.name === 'Acorn.confu-cap.json'`, 'it goes out as a file', 10_000);
  await press(page, 'Delete cap');
  await holds(page, 'Confirm delete: Acorn', true, 'the page asks first');
  await press(page, 'Confirm delete: Acorn');
  await holds(page, 'Acorn', false, 'it is gone');
  await page.until(`!(${settings}).includes('own-')`, 'and off the knob');

  await choose(page, 'cap', 'globalThis.__song');
  await holds(page, 'Acorn', true, 'the file brings it back');
  await press(page, 'Delete cap');
  await holds(page, 'Confirm delete: Acorn', true, 'the page asks again');
  await press(page, 'Confirm delete: Acorn');
  await holds(page, 'Acorn', false, 'and it is gone');
  await boot(page, url);
  await open();
  await holds(page, 'Acorn', false, 'also from the reloaded page');
  await boot(page, url);
  return 'in, out and back';
}
