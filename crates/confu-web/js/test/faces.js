// The journeys over the set's faces, GB-1, PL-1 and MX-1, for browser.js.

import { NAMES, PLAYING, SILENCE, SOUND, STOPPED, holds, press } from './page.js';
import { asks, choose, told, tone as toneFile } from './sampler.js';

/** The set's bar: the PL-1 and MX-1 faces, fetched once the page is idle, show
 * and take their controls from GB-1's; a deck comes and goes; GB-1
 * comes back. */
export async function set(page) {
  const FACES = `new Set(performance.getEntriesByType('resource').filter((r) => r.name.includes('/boards/') && (r.responseStatus ?? 200) === 200).map((r) => r.name)).size`;
  await page.until(`${FACES} === 6`, 'the six face files arrive', 10_000);
  for (const [keys, shows, gone] of [
    [['PLAYER'], 'PLAYER', 'Kick Tune'],
    [['MIXER'], 'MIXER', null],
    [['Add a deck', '+ PLAYER'], 'PLAYER 2', 'Kick Tune'],
  ]) {
    for (const [i, key] of keys.entries()) {
      if (i > 0) await holds(page, key, true, `"${keys[i - 1]}" offers "${key}"`);
      if (!(await press(page, key))) throw new Error(`no "${key}" on the bar: ${await page.eval(NAMES)}`);
    }
    const key = keys.at(-1);
    await holds(page, shows, true, `"${key}" keeps "${shows}"`);
    if (gone) await holds(page, gone, false, `"${key}" takes away "${gone}"`);
    await page.eval(`document.getElementById('ui').focus(), new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))`);
    await page.key('Escape', 'Escape');
    await page.until(`document.activeElement === document.getElementById('ui')`, 'the preview has the keys');
    await page.key('Space', ' ');
    await page.until(STOPPED, `Space stops the studio with "${shows}" in hand`);
    await page.key('Space', ' ');
    await page.until(PLAYING, `Space plays it again with "${shows}" in hand`);
  }
  await press(page, 'Remove PLAYER 2');
  await holds(page, 'Confirm delete: PLAYER 2', true, 'the cross asks first');
  await press(page, 'Confirm delete: PLAYER 2');
  await holds(page, 'Confirm delete: PLAYER 2', false, 'the cross takes the deck away');
  await press(page, 'GROOVER');
  await holds(page, 'Kick Tune', true, 'GB-1 comes back');
  await press(page, 'Decks');
  await holds(page, 'Console', true, 'the view key leads back to Console');
  await holds(page, 'Jog weight', true, 'the deck is available in Decks');
  await holds(page, 'Channel 1 fader', true, 'the mixer is available in Decks');
  await press(page, 'MIXER');
  await press(page, 'Zoom in');
  await holds(page, 'Fit', true, 'the whole Decks view fits again on request');
  await press(page, 'PLAYER');
  await holds(page, 'Jog weight', true, 'the tab scrolls to the deck');
  await press(page, 'Fit');
  await holds(page, 'Kick Tune', true, 'Fit brings the groovebox back into view');
  await press(page, 'Console');
  await holds(page, 'Channel 1 fader', false, 'Console shows the selected deck');
  await press(page, 'GROOVER');
  await holds(page, 'Kick Tune', true, 'the groovebox returns in Console');
  return 'PL-1, MX-1 with three channels and two, GB-1, and the Decks view\'s zoom and scroll';
}

/** Operates the actual face through the native controls in the page mirror. */
export async function faceControls(page) {
  const control = (name) => `document.querySelector('#mirror [aria-label="${name}"]')`;
  const play = control('Play or pause deck');
  const weight = control('Jog weight');
  const fader = control('Channel 1 fader');
  const pressed = (on) => page.until(`${play}?.getAttribute('aria-pressed') === '${on}'`, `deck play is ${on}`);
  const value = (el, text) => page.until(`${el}?.getAttribute('aria-valuetext') === '${text}'`, `range says "${text}"`);
  const adjust = (el, to) => page.eval(`(() => {
    const range = ${el};
    if (range?.type !== 'range') throw new Error('expected a native range');
    range.value = ${to};
    range.dispatchEvent(new Event('input', { bubbles: true }));
  })()`);

  await press(page, 'PLAYER');
  await pressed(false);
  const start = await page.eval(`${weight}.getAttribute('aria-valuetext')`);
  await press(page, 'Play or pause deck');
  await pressed(true);
  await page.eval(`${play}.focus(), new Promise((done) => requestAnimationFrame(() => done(true)))`);
  await page.key('Space', ' ');
  await pressed(false);
  await adjust(weight, 0.25);
  await value(weight, '25%');

  await press(page, 'MIXER');
  await holds(page, 'Channel 1 fader', true, 'the channel has a fader');
  await adjust(fader, 0.75);
  await value(fader, '75%');
  await press(page, 'Add a deck');
  await holds(page, '+ PLAYER', true, 'the bar offers a second PL-1');
  await press(page, '+ PLAYER');
  await value(weight, start);
  await pressed(false);
  await adjust(weight, 0.875);
  await value(weight, '88%');
  await press(page, 'Switch to PLAYER 1');
  await value(weight, '25%');
  await press(page, 'Switch to PLAYER 2');
  await holds(page, 'Remove PLAYER 2', true, 'the tape names the second again');
  await press(page, 'Remove PLAYER 2');
  await holds(page, 'Confirm delete: PLAYER 2', true, 'the cross asks first');
  await press(page, 'Confirm delete: PLAYER 2');
  await holds(page, 'Confirm delete: PLAYER 2', false, 'the second PL-1 has gone');
  await press(page, 'MIXER');
  await value(fader, '75%');
  await page.eval(`new Promise((done, fail) => {
    const observer = new MutationObserver(() => {
      observer.disconnect();
      fail(new Error('an idle fader changed its mirror node'));
    });
    observer.observe(${fader}, { attributes: true });
    setTimeout(() => { observer.disconnect(); done(true); }, 300);
  })`);
}

/** Loads a distinct prepared tone while GB-1 plays, then listens to each
 * actual browser output independently. */
export async function blend(page) {
  const tone = 3000;
  const levels = `__ears.map((ear) => {
    const samples = new Float32Array(ear.fftSize);
    ear.getFloatTimeDomainData(samples);
    let sine = 0, cosine = 0, peak = 0;
    for (let i = 0; i < samples.length; i++) {
      const phase = i * 2 * Math.PI * ${tone} / ear.context.sampleRate;
      sine += samples[i] * Math.sin(phase);
      cosine += samples[i] * Math.cos(phase);
      peak = Math.max(peak, Math.abs(samples[i]));
    }
    return { tone: 2 * Math.hypot(sine, cosine) / samples.length, peak };
  })`;
  await press(page, 'Decks');
  await holds(page, 'Load take', true, 'the fitted Decks view can load a take');
  await holds(page, 'Play or pause deck', true, 'Decks shows the incoming deck');
  await asks(page, 'Load take', 'take');
  if (await page.eval(`performance.getEntriesByName(location.origin + '/confu_take.wasm').length`)) {
    throw new Error('the take importer loaded before a take was chosen');
  }
  await holds(page, 'Channel 2 fader', true, 'Decks shows the incoming strip');
  await holds(page, 'Kick Tune', true, 'Decks still shows the outgoing song');
  await choose(page, 'take', toneFile('incoming.wav', tone, 8));
  await page.until(`document.getElementById('told').textContent === 'PL-1 loaded incoming.wav.'`, 'the take is resident');
  const range = `document.querySelector('#mirror [aria-label="Channel 2 fader"]')`;
  await page.until(`${range}.valueAsNumber === 0`, 'the incoming fader starts closed');
  await press(page, 'Play or pause deck');
  await page.until(`(() => {
    const [left, right] = ${levels};
    return left.tone > 0.3 && right.tone < 0.05 && right.peak > ${SOUND} && ${PLAYING};
  })()`, 'the closed deck reaches only the cue ear while GB-1 plays');
  const setRange = (name, value) => page.eval(`(() => {
    const control = document.querySelector('#mirror [aria-label="${name}"]');
    control.value = ${value};
    control.dispatchEvent(new Event('input', { bubbles: true }));
  })()`);
  const listens = (lo, hi) => `(${levels}).every((ear) => ear.tone > ${lo} && ear.tone < ${hi})`;
  await setRange('Headphone mix', 0);
  await setRange('Headphone mode', 1);
  await page.until(listens(0.3, 0.41), 'full cue reaches both ears in Stereo');
  await setRange('Headphone mix', 0.5);
  await page.until(listens(0.13, 0.24), 'the centre gives cue half gain in both ears');
  await page.until(`document.querySelector('[aria-label="Headphone mix"]')?.getAttribute('aria-valuetext') === '50% cue, 50% master'`,
    'the Headphone Mix reports both proportions');
  await setRange('Headphone mix', 1);
  await page.until(`(${levels}).every((ear) => ear.tone < 0.05 && ear.peak > ${SOUND})`, 'full master excludes the closed deck in both ears');
  await setRange('Headphone mode', 0);
  await page.until(`(() => {
    const [left, right] = ${levels};
    return left.tone > 0.3 && right.tone < 0.05;
  })()`, 'split, the cue is in the left ear whatever the mix');
  await setRange('Headphone mode', 2);
  await page.until(`(() => {
    const [left, right] = ${levels};
    return left.tone < 0.05 && right.tone > 0.3;
  })()`, 'the switch at R puts the cue in the right ear');
  await setRange('Headphone mode', 0);
  await setRange('Headphone level', 0);
  await page.until(`(${levels}).every((ear) => ear.peak < ${SILENCE}) && ${PLAYING}`, 'headphone level silences both ears without stopping GB-1');
  await setRange('Headphone level', 0.75);
  await press(page, 'Deck cue');
  await page.until(`(${levels})[0].peak < ${SILENCE}`, 'cue parks the deck');
  await press(page, 'Play or pause deck');
  await setRange('Channel 2 fader', 1);
  await page.until(`(${levels})[1].tone > 0.2 && ${PLAYING}`, 'the fader mixes PL-1 into the outgoing program');
  await press(page, 'Channel 2 cue');
  await page.until(`(() => {
    const [left, right] = ${levels};
    return left.peak < ${SILENCE} && right.tone > 0.2;
  })()`, 'channel cue cuts only the monitor ear');
  return 'Stereo cue, midpoint and master, independent level, split cue, and a live blend';
}

/** A finger on Open file opens the browser's file window, which it gives only
 * as the finger lifts. After `landscapeDrawer`, whose screen takes touches. */
export async function fingerLoads(page) {
  await press(page, 'PLAYER');
  await holds(page, 'Browse page', true, 'the deck has its pages');
  await press(page, 'Browse page');
  await holds(page, 'Open file', true, 'BROWSE offers a file');
  await page.eval(`document.getElementById('take').addEventListener('click', (event) => {
    event.preventDefault();
    globalThis.__allowed = navigator.userActivation.isActive;
  }, { once: true })`);
  const r = await page.eval(`document.querySelector('#mirror [aria-label="Open file"]').getBoundingClientRect().toJSON()`);
  await page.until('!navigator.userActivation.isActive', 'no earlier touch still counts', 10_000);
  const touch = (type, touchPoints) => page.send('Input.dispatchTouchEvent', { type, touchPoints });
  await touch('touchStart', [{ x: r.x + r.width / 2, y: r.y + r.height / 2 }]);
  await new Promise((done) => setTimeout(done, 100));
  await touch('touchEnd', []);
  await page.until('globalThis.__allowed !== undefined', 'the key asks for the file window');
  if (!(await page.eval('__allowed'))) throw new Error('it asked before the finger lifted, so the browser opened nothing');
  await press(page, 'Deck page');
  return 'a touch on Open file may open the file window';
}

/** A tablet-sized primary touch pointer can scroll and close the instrument dialog. */
export async function landscapeDrawer(page, url) {
  await page.send('Emulation.setDeviceMetricsOverride', {
    width: 1180, height: 820, deviceScaleFactor: 2, mobile: false,
  });
  await page.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
  await page.go(url);
  const control = (label) => `document.querySelector('#mirror [aria-label="${label}"]')`;
  const box = (el) => `${el}?.getBoundingClientRect().toJSON()`;
  const tap = async (el) => {
    const r = await page.eval(box(el));
    if (!r || r.left < 0 || r.right > 1180 || r.top < 0 || r.bottom > 820) {
      throw new Error('touch target does not fit: ' + JSON.stringify(r));
    }
    const touchPoints = [{ x: r.x + r.width / 2, y: r.y + r.height / 2 }];
    await page.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints });
    await page.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  };
  await page.until("matchMedia('(pointer: coarse)').matches && innerWidth === 1180 && innerHeight === 820", 'tablet input and viewport');
  await page.until(`${control('Play')}`, 'GB-1 opens');
  await page.key('Insert', 'Insert');
  const poly = control('PolyPragmon');
  await page.until(`${poly}`, 'PolyPragmon picker tile');
  await press(page, 'PolyPragmon');
  const drawer = `document.querySelector('#mirror [role=dialog][aria-label="Instrument drawer"]')`;
  await page.until(`${drawer}?.contains(${control('Audition track Poly')})`, 'instrument dialog holds the new instrument');
  const touch = (type, x, y) => page.send('Input.dispatchTouchEvent', {
    type, touchPoints: type === 'touchEnd' ? [] : [{ x, y }],
  });
  // Swipe at the edge of the face, clear of the controls.
  for (let swipe = 0; swipe < 4; swipe++) {
    await touch('touchStart', 331, 745);
    for (let y = 665; y >= 105; y -= 80) await touch('touchMove', 331, y);
    await touch('touchEnd', 331, 105);
    await page.eval('new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))');
    const r = await page.eval(box(control('Release')));
    if (r?.width >= 44 && r.height >= 185 && r.top >= 56 && r.bottom <= 820) break;
  }
  const release = box(control('Release'));
  await page.until(`(() => {
    const r = ${release};
    return r?.width >= 44 && r.height >= 185 && r.top >= 56 && r.bottom <= 820;
  })()`, 'Release fits and measures at least 44 by 185 CSS pixels');
  const r = await page.eval(release);
  await tap(control('Close panel'));
  await page.until(`!${drawer}`, 'touch closes the drawer');
  return `${r.width} × ${r.height} CSS pixels at device pixel ratio 2`;
}
