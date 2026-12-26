// The journey of a cap of one's own (settings.knob-caps), for browser.js.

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

/** A PNG `side` pixels wide and `tall` high goes on the BPM knob, outlives a
 * reload, goes out as a file, is deleted and comes back out of that file; one
 * that is not square is refused. */
export async function ownCap(page, url) {
  const settings = `localStorage.getItem('confu.settings') ?? ''`;
  const picture = (side, tall) => page.eval(`new Promise((done) => {
    const canvas = document.createElement('canvas');
    [canvas.width, canvas.height] = [${side}, ${tall}];
    const g = canvas.getContext('2d');
    g.fillStyle = '#db62bf';
    g.fillRect(${side} / 6, ${tall} / 6, ${side} / 1.5, ${tall} / 1.5);
    canvas.toBlob((blob) => done((globalThis.__cap = new File([blob], 'Acorn.png', { type: 'image/png' })).size), 'image/png');
  })`);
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
