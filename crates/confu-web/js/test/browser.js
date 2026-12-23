// The journeys (audio-host.browser-journeys): the built site in a real
// browser. No fakes: the page, the worklet, both modules and the
// browser's audio thread are the ones a visitor gets.
//
// CONFU_ENGINE picks the browser. chromium: CONFU_BROWSER's executable,
// headless, over its debugging protocol with Node's own WebSocket;
// CONFU_BROWSER_FLAGS adds what a machine needs (a CI runner without a
// sandbox or a GPU). webkit: the engine every browser on the phone uses,
// in the desktop browser macOS ships, through its WebDriver,
// CONFU_DRIVER (audio-host.browser-journeys-phone-engine). Waits
// are on conditions, never fixed sleeps; only the load windows run for a
// set time, since they measure.

import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { extname, join, normalize, sep } from 'node:path';

import { budgetsFor, judge } from './press.js';

const site = process.env.CONFU_SITE;
const webkit = process.env.CONFU_ENGINE === 'webkit';
const executable = process.env.CONFU_BROWSER;
const driver = process.env.CONFU_DRIVER;
if (!site || !(webkit ? driver : executable)) {
  console.error('run through `cargo xtask web browser [phone]`, with CONFU_BROWSER naming a browser that speaks the debugging protocol, or CONFU_DRIVER the WebDriver of macOS\'s browser');
  process.exit(2);
}
/** The journeys' names say which engine ran them. */
const ROW = webkit ? 'audio-host.browser-journeys-phone-engine' : 'audio-host.browser-journeys';

/** A peak the ear calls sound, and one it calls silence (-60 dB). */
const SOUND = 0.01;
const SILENCE = 0.001;
/** Seconds of play each load reading covers. */
const WINDOW = 2;
/** The slowdown, and the rise in load that shows it reached the audio
 * thread: half the slowdown, and two points at least. */
const SLOWDOWN = 4;
/** Presses measured, their median judged. */
const PRESSES = 41;

// Taps whatever the page connects to the speakers, counts what the page
// asks of the engine and keeps what it throws, before the page's own
// scripts run: the server puts it first in the page.
const INSTRUMENT = `globalThis.__thrown = [];
addEventListener('error', (e) => __thrown.push(e.message));
addEventListener('unhandledrejection', (e) => __thrown.push(String(e.reason)));
if (globalThis.AudioNode) {
  const connect = AudioNode.prototype.connect;
  AudioNode.prototype.connect = function (to, ...rest) {
    const made = connect.call(this, to, ...rest);
    if (to instanceof AudioDestinationNode) {
      globalThis.__ear = new AnalyserNode(this.context, { fftSize: 2048 });
      connect.call(this, globalThis.__ear);
      const split = new ChannelSplitterNode(this.context, { numberOfOutputs: 2 });
      connect.call(this, split);
      globalThis.__ears = [0, 1].map((side) => {
        const ear = new AnalyserNode(this.context, { fftSize: 2048 });
        connect.call(split, ear, side);
        return ear;
      });
    }
    return made;
  };
  const post = MessagePort.prototype.postMessage;
  globalThis.__asked = { load: 0, edit: 0 };
  MessagePort.prototype.postMessage = function (message, ...rest) {
    if (message?.type in globalThis.__asked) globalThis.__asked[message.type]++;
    if (message?.type === 'edit' && globalThis.__press) globalThis.__press.queued ??= performance.now();
    return post.call(this, message, ...rest);
  };
}
// The window hears a press before the page's own handler and again after.
addEventListener('pointerdown', (e) => { globalThis.__press = { at: Math.min(e.timeStamp, performance.now()) }; }, true);
addEventListener('pointerdown', () => { globalThis.__press.drawn = performance.now(); });`;

const HEARD = `(() => {
  const ear = globalThis.__ear;
  if (!ear) return 0;
  const block = new Float32Array(ear.fftSize);
  ear.getFloatTimeDomainData(block);
  return block.reduce((peak, x) => Math.max(peak, Math.abs(x)), 0);
})()`;

const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.json': 'application/json' };

function serve(root) {
  const server = createServer((request, response) => {
    const path = new URL(request.url, 'http://site').pathname;
    const file = normalize(join(root, path === '/' ? 'index.html' : path));
    if (!file.startsWith(root + sep)) return response.writeHead(403).end();
    try {
      let body = readFileSync(file);
      if (file.endsWith('index.html')) body = String(body).replace('<head>', `<head><script>${INSTRUMENT}</script>`);
      response.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' }).end(body);
    } catch {
      response.writeHead(404).end();
    }
  });
  return new Promise((done) => server.listen(0, '127.0.0.1', () => done(server)));
}

/** Starts Chromium and resolves its debugging endpoint. */
function launch(profile) {
  const flags = (process.env.CONFU_BROWSER_FLAGS ?? '').split(/\s+/).filter(Boolean);
  const child = spawn(executable, [
    '--headless',
    '--remote-debugging-port=0',
    `--user-data-dir=${profile}`,
    '--no-first-run',
    '--no-default-browser-check',
    '--window-size=1000,1400',
    ...flags,
    'about:blank',
  ], { stdio: ['ignore', 'ignore', 'pipe'], detached: true });
  return new Promise((done, fail) => {
    let said = '';
    child.on('error', fail);
    child.on('exit', (code) => fail(new Error(`the browser quit (${code}) before it listened: ${said.slice(-400)}`)));
    child.stderr.on('data', (chunk) => {
      said += chunk;
      const port = /listening on ws:\/\/127\.0\.0\.1:(\d+)\//.exec(said)?.[1];
      if (port) done({ child, port });
    });
  });
}

/** One page, whichever engine drives it: `eval`, `go`, `key`, `slow` and
 * `close` are the engine's, the rest shared. */
class Page {
  errors = [];

  /** Opens `url`, keeping what the page before it threw. */
  async go(url) {
    await this.kept();
    await this.navigate(url);
  }

  /** What the page threw, kept in `errors`. */
  async kept() {
    try {
      this.errors.push(...(await this.eval('globalThis.__thrown ?? []')));
    } catch {
      // A blank page before the first has nothing to keep.
    }
  }

  /** The page's status line and what it last told. */
  say() {
    return this.eval(`['state', 'told'].map((id) => document.getElementById(id).textContent).join(' ')`);
  }

  /** Waits until `expression` is true, or fails saying what the page says.
   * A throw counts as not yet: a page still parsing has no elements. */
  async until(expression, what, ms = 5000) {
    const end = Date.now() + ms;
    for (;;) {
      let threw;
      try {
        if (await this.eval(expression)) return;
      } catch (error) {
        threw = error;
      }
      if (Date.now() > end) {
        const why = threw ? threw.message : `the page says "${await this.say()}"`;
        throw new Error(`${what}, not within ${ms} ms: ${why}`);
      }
      await new Promise((done) => setTimeout(done, 25));
    }
  }

  /** The loudest sample the speakers got over about `ms`. */
  async heard(ms = 200) {
    let peak = 0;
    for (const end = Date.now() + ms; Date.now() < end;) {
      peak = Math.max(peak, await this.eval(HEARD));
      await new Promise((done) => setTimeout(done, 20));
    }
    return peak;
  }

  /** The status line's figures. */
  async figures() {
    const said = await this.say();
    const figure = (name) => Number(new RegExp(`${name} (\\d+)`).exec(said)?.[1] ?? NaN);
    return { load: figure('Load'), dropouts: figure('Dropouts'), late: figure('Late events') };
  }
}

/** Chromium over its debugging protocol. */
class Debugged extends Page {
  static async open(port) {
    const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
    const target = targets.find((t) => t.type === 'page');
    const socket = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((done, fail) => {
      socket.onopen = done;
      socket.onerror = () => fail(new Error('the debugging socket did not open'));
    });
    const page = new Debugged(socket);
    await page.send('Page.enable');
    return page;
  }

  constructor(socket) {
    super();
    this.socket = socket;
    this.next = 0;
    this.calls = new Map();
    socket.onmessage = ({ data }) => {
      const message = JSON.parse(data);
      const call = this.calls.get(message.id);
      if (!call) return;
      this.calls.delete(message.id);
      if (message.error) call.fail(new Error(`${call.method}: ${message.error.message}`));
      else call.done(message.result);
    };
  }

  send(method, params = {}) {
    const id = ++this.next;
    this.socket.send(JSON.stringify({ id, method, params }));
    return new Promise((done, fail) => this.calls.set(id, { done, fail, method }));
  }

  async eval(expression) {
    const { result, exceptionDetails } = await this.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (exceptionDetails) throw new Error(`${expression}: ${exceptionDetails.exception?.description ?? exceptionDetails.text}`);
    return result.value;
  }

  navigate(url) {
    return this.send('Page.navigate', { url });
  }

  /** Presses and releases a key by its code, with modifiers as the
   * protocol counts them: 1 Alt, 2 Control, 4 Meta, 8 Shift. */
  async key(code, key, modifiers = 0) {
    // A key code lets the browser do its own part, like Tab's walk.
    const windowsVirtualKeyCode = { Tab: 9 }[code];
    for (const type of ['rawKeyDown', 'keyUp']) {
      await this.send('Input.dispatchKeyEvent', { type, code, key, modifiers, windowsVirtualKeyCode });
    }
  }

  /** Slows the page's CPU `rate` times: only this engine can. */
  slow(rate) {
    return this.send('Emulation.setCPUThrottlingRate', { rate });
  }

  close() {
    this.socket.close();
  }
}

/** WebDriver's names for the keys the journeys press. */
const DRIVEN = { Space: ' ', ArrowRight: '\uE014', Escape: '\uE00C', Tab: '\uE004' };
/** Its modifiers, by the bits `key` takes. */
const HELD = [[1, '\uE00A'], [2, '\uE009'], [4, '\uE03D'], [8, '\uE008']];

/** The phone engine, in macOS's own browser through its WebDriver,
 * which shows a real window. */
class Driven extends Page {
  static async open() {
    const port = await new Promise((done) => {
      const probe = createServer().listen(0, '127.0.0.1', () => {
        const { port } = probe.address();
        probe.close(() => done(port));
      });
    });
    const child = spawn(driver, ['-p', String(port)], { stdio: 'ignore', detached: true });
    const base = `http://127.0.0.1:${port}`;
    for (const end = Date.now() + 10_000; ;) {
      try {
        if ((await (await fetch(`${base}/status`)).json()).value?.ready) break;
      } catch {
        // Not listening yet.
      }
      if (Date.now() > end) throw new Error(`${driver} did not listen`);
      await new Promise((done) => setTimeout(done, 100));
    }
    const page = new Driven(child, base);
    const { sessionId } = await page.call('POST', '/session', { capabilities: {} });
    page.base = `${base}/session/${sessionId}`;
    await page.call('POST', '/window/rect', { width: 1000, height: 1400 });
    return page;
  }

  constructor(child, base) {
    super();
    this.child = child;
    this.base = base;
  }

  async call(method, path, body) {
    const response = await fetch(this.base + path, {
      method,
      headers: { 'content-type': 'application/json' },
      body: body && JSON.stringify(body),
    });
    const { value } = await response.json();
    if (!response.ok) throw new Error(`${method} ${path}: ${value?.message ?? response.status}`);
    return value;
  }

  /** WebDriver waits for a promise the script returns. */
  eval(expression) {
    return this.call('POST', '/execute/sync', { script: `return (${expression});`, args: [] })
      .catch((error) => { throw new Error(`${expression}: ${error.message}`); });
  }

  navigate(url) {
    return this.call('POST', '/url', { url });
  }

  async key(code, key, modifiers = 0) {
    const held = HELD.filter(([bit]) => modifiers & bit).map(([, value]) => value);
    const value = DRIVEN[code] ?? key;
    const actions = [
      ...held.map((v) => ({ type: 'keyDown', value: v })),
      { type: 'keyDown', value },
      { type: 'keyUp', value },
      ...held.reverse().map((v) => ({ type: 'keyUp', value: v })),
    ];
    await this.call('POST', '/actions', { actions: [{ type: 'key', id: 'keys', actions }] });
  }

  /** Ends the session, which closes its window, then the driver. */
  async close() {
    await this.call('DELETE', '').catch((error) => console.log(`# ${error.message}`));
    try { process.kill(-this.child.pid); } catch { this.child.kill(); }
  }
}

const results = [];
async function journey(name, run) {
  const began = Date.now();
  try {
    const note = await run();
    results.push(true);
    console.log(`ok - ${ROW}: ${name} (${Date.now() - began} ms)${note ? `: ${note}` : ''}`);
    return true;
  } catch (error) {
    results.push(false);
    console.log(`not ok - ${ROW}: ${name}: ${error.message}`);
    return false;
  }
}

const RUNNING = `document.getElementById('engine').textContent !== ''`;
const PLAYING = `document.getElementById('state').textContent.startsWith('Playing')`;
const STOPPED = `document.getElementById('state').textContent.startsWith('Stopped')`;
const UNHURT = `document.getElementById('told').textContent === ''`;

/** The canvas's box, which frames the device. */
const FRAME = `(() => { const r = document.getElementById('ui').getBoundingClientRect(); return r.width + 'x' + r.height; })()`;

/** Opens the page, starts the audio with a press, and plays: the sound
 * reaches the speakers, and the device's frame holds still. */
async function boot(page, url) {
  // The page before this one never passes for it.
  await page.eval('globalThis.__left = true');
  await page.go(url);
  await page.until(`!globalThis.__left && ${RUNNING}`, 'the engine starts behind the interface, with no window to press', 10_000);
  const frame = await page.eval(FRAME);
  // The first key both starts the audio and plays.
  await page.key('Space', ' ');
  await page.until(PLAYING, 'Space plays');
  await page.until(`${HEARD} > ${SOUND}`, 'the song reaches the speakers');
  // The longer line under the device never moves it.
  await page.until(`/Load \\d/.test(document.getElementById('state').textContent)`, 'the status reads the load');
  await page.until(`!!document.querySelector('#mirror [aria-label="All the status"]')`, 'the status opens from the screen');
  const playing = await page.eval(FRAME);
  if (playing !== frame) throw new Error(`the device's frame moved from ${frame} to ${playing} when the song played`);
}

/** A live edit while the song plays, and its undo: each reaches the
 * engine, the song keeps sounding, and nothing recovers or fails. */
async function editAndUndo(page, mod) {
  const asked = () => page.eval(`globalThis.__asked.load + globalThis.__asked.edit`);
  await page.key('Digit1', '1');
  let before = await asked();
  await page.key('ArrowRight', 'ArrowRight', 1);
  await page.until(`globalThis.__asked.load + globalThis.__asked.edit > ${before}`, 'moving the first track reaches the engine');
  if (!((await page.heard()) > SOUND)) throw new Error('the song went quiet after the edit');
  before = await asked();
  await page.key('KeyZ', 'z', mod);
  await page.until(`globalThis.__asked.load + globalThis.__asked.edit > ${before}`, 'its undo reaches the engine');
  if (!((await page.heard()) > SOUND)) throw new Error('the song went quiet after the undo');
  await page.until(`${PLAYING} && ${UNHURT}`, 'the song plays on');
  const { load, edit } = await page.eval('globalThis.__asked');
  return `the engine has had ${load} loads and ${edit} edits`;
}

/** Tab walks every mirrored control in order, then leaves the page;
 * Shift+Tab comes back to the last (input.tab-leaves-canvas). */
async function tabOut(page) {
  const FOCUSED = `(() => { const el = document.activeElement; return el?.closest('#mirror') ? el.getAttribute('aria-label') ?? el.textContent : null; })()`;
  const controls = await page.eval(`[...document.querySelectorAll('#mirror *')].filter((el) => el.tabIndex === 0).map((el) => el.getAttribute('aria-label') ?? el.textContent)`);
  if (controls.length < 40) throw new Error(`only ${controls.length} controls to walk`);
  await page.eval(`document.activeElement?.blur(), true`);
  const walked = [];
  // Past the last control the browser takes the focus; headless, with no
  // address bar to take it, it wraps to the first.
  for (let i = 0; i < controls.length; i++) {
    await page.key('Tab', 'Tab');
    walked.push(await page.eval(FOCUSED));
  }
  if (walked.join('|') !== controls.join('|')) {
    const at = walked.findIndex((name, i) => name !== controls[i]);
    throw new Error(`Tab walked ${walked.length} of ${controls.length}; at ${at} it found "${walked[at]}", not "${controls[at]}"`);
  }
  await page.key('Tab', 'Tab');
  const past = await page.eval(FOCUSED);
  if (past !== null && past !== controls[0]) throw new Error(`Tab after the last control went to "${past}"`);
  // Shift+Tab leaves before the first control, or from outside comes back
  // to the last.
  await page.key('Tab', 'Tab', 8);
  const back = await page.eval(FOCUSED);
  if (back !== controls.at(-1) && !(past !== null && back === null)) throw new Error(`Shift+Tab went to "${back}"`);
  return `${controls.length} controls, then ${past === null ? 'out of the page' : 'round to the first'}`;
}

/** The names of the controls the mirror holds, in Tab order. */
const NAMES = `[...document.querySelectorAll('#mirror *')].filter((el) => el.tabIndex === 0).map((el) => el.getAttribute('aria-label') ?? el.textContent)`;

/** Presses the mirrored control named `name`, as a screen reader does. */
const press = (page, name) => page.eval(`(() => {
  const named = [...document.querySelectorAll('#mirror *')].find((el) => (el.getAttribute('aria-label') ?? el.textContent) === ${JSON.stringify(name)});
  named?.click();
  return !!named;
})()`);

/** Waits until the mirror holds `name`, or no longer holds it. */
const holds = (page, name, held, what) => page.until(`${NAMES}.includes(${JSON.stringify(name)}) === ${held}`, what);

/** How many steps of the first track are on, as the mirror of `frame` says
 * it. */
const steps = (frame = 'globalThis') => `[...${frame}.document.querySelectorAll('#mirror *')].map((el) => el.getAttribute('aria-label') ?? el.textContent).find((name) => /^\\d+\\/\\d+ steps$/.test(name))`;

/** The song and its undo outlive a reload; a second tab, here a frame of
 * the same site, takes the song as it stands, and the first says so, plays
 * on, and opens it again at a key, or by itself while stopped once the
 * second is gone. */
async function outlives(page, url, mod) {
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

/** The set's bar: the PL-1 and MX-1 faces, fetched once the page is idle, show
 * and take their controls from GB-1's; a deck comes and goes; GB-1
 * comes back. */
async function set(page) {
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
async function faceControls(page) {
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

/** The song goes out as a file; after an edit the file brings it back in
 * one undo step, also through a reload, and another file changes nothing. */
async function songFile(page, url, mod) {
  const reads = (count, what) => page.until(`${steps()} === '${count}'`, what, 10_000);
  const choose = (file) => page.eval(`(() => {
    const input = document.getElementById('song');
    const chosen = new DataTransfer();
    chosen.items.add(${file});
    input.files = chosen.files;
    input.dispatchEvent(new Event('change'));
  })()`);
  const told = (words, what) => page.until(`document.getElementById('told').textContent.includes(${JSON.stringify(words)})`, what, 10_000);
  await page.key('Digit1', '1');
  const before = await page.eval(steps());
  await page.eval(`(() => {
    const click = HTMLAnchorElement.prototype.click;
    HTMLAnchorElement.prototype.click = function () {
      HTMLAnchorElement.prototype.click = click;
      fetch(this.href).then((r) => r.blob()).then((b) => (globalThis.__song = new File([b], this.download)));
    };
    document.getElementById('song').addEventListener('click', (event) => {
      event.preventDefault();
      globalThis.__chooseSong = true;
    }, { once: true });
  })()`);
  await press(page, 'Project');
  await holds(page, 'Export', true, 'the Project screen can export the song');
  await press(page, 'Export');
  await page.until(`globalThis.__song?.name.endsWith('.confu')`, 'Export saves a .confu file', 10_000);
  await press(page, 'Import');
  await page.until('globalThis.__chooseSong', 'Import opens the file chooser');
  await press(page, 'Sequencer');
  await reads(before, 'the steps show again');
  await page.key('Digit1', '1');
  for (const key of ['ArrowRight', 'ArrowRight', 'Enter']) await page.key(key, key);
  await page.until(`(${steps()} ?? '${before}') !== '${before}'`, 'a step goes on or off');
  const after = await page.eval(steps());
  await choose(`new File(['RIFF'], 'other.wav')`);
  await told('other.wav was not loaded', 'another file is refused with a reason');
  await reads(after, 'and changes nothing');
  await choose('globalThis.__song');
  await told('Undo brings back', 'the file opens');
  await reads(before, 'the song is as it went out');
  await page.key('KeyZ', 'z', mod);
  await reads(after, 'one undo brings the other back');
  await choose('globalThis.__song');
  await reads(before, 'the file opens again');
  const bytes = await page.eval('globalThis.__song.size');
  await boot(page, url);
  await page.key('Digit1', '1');
  await reads(before, 'the imported song is kept');
  return `${bytes} bytes`;
}

/** Loads a distinct prepared tone while GB-1 plays, then listens to each
 * actual browser output independently. */
async function blend(page) {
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
  await page.eval(`document.getElementById('take').addEventListener('click', (event) => {
    event.preventDefault();
    globalThis.__chooseTake = true;
  }, { once: true })`);
  await press(page, 'Load take');
  await page.until('globalThis.__chooseTake', 'Load take opens the prepared take chooser');
  if (await page.eval(`performance.getEntriesByName(location.origin + '/confu_take.wasm').length`)) {
    throw new Error('the take importer loaded before a take was chosen');
  }
  await holds(page, 'Channel 2 fader', true, 'Decks shows the incoming strip');
  await holds(page, 'Kick Tune', true, 'Decks still shows the outgoing song');
  await page.eval(`(() => {
    const input = document.getElementById('take');
    const rate = 48000;
    const frames = 8 * rate;
    const bytes = new Uint8Array(44 + 2 * frames);
    const v = new DataView(bytes.buffer);
    for (const [at, text] of [[0, 'RIFF'], [8, 'WAVEfmt '], [36, 'data']]) {
      bytes.set(new TextEncoder().encode(text), at);
    }
    v.setUint32(4, bytes.length - 8, true);
    v.setUint32(16, 16, true);
    v.setUint16(20, 1, true);
    v.setUint16(22, 1, true);
    v.setUint32(24, rate, true);
    v.setUint32(28, 2 * rate, true);
    v.setUint16(32, 2, true);
    v.setUint16(34, 16, true);
    v.setUint32(40, 2 * frames, true);
    for (let i = 0; i < frames; i++) {
      v.setInt16(44 + 2 * i, 16000 * Math.sin(i * 2 * Math.PI * ${tone} / rate), true);
    }
    const files = new DataTransfer();
    files.items.add(new File([bytes], 'incoming.wav', { type: 'audio/wav' }));
    input.files = files.files;
    input.dispatchEvent(new Event('change'));
  })()`);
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
  })()`, 'Mono Split overrides the mix balance');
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

async function stop(page) {
  await page.key('Space', ' ');
  await page.until(STOPPED, 'Space stops');
  await page.until(`${HEARD} < ${SILENCE}`, 'the speakers fall silent', 10_000);
}

/** The load the status line reads after `WINDOW` seconds of play. */
async function loadOver(page) {
  await new Promise((done) => setTimeout(done, WINDOW * 1000));
  return (await page.figures()).load;
}

/** Presses FILL while the full example song plays, slowed to a phone's
 * pace, and holds each press to its two budgets. */
async function pressBudgets(page, url) {
  await boot(page, `${url}?demo=full`);
  const budgets = budgetsFor(await page.eval(`(() => {
    const gl = document.createElement('canvas').getContext('webgl2');
    const told = gl?.getExtension('WEBGL_debug_renderer_info');
    return told ? gl.getParameter(told.UNMASKED_RENDERER_WEBGL) : '';
  })()`));
  await page.slow(SLOWDOWN);
  try {
    const at = await page.eval(`(() => {
      const r = document.querySelector('#mirror [aria-label="Fill"]').getBoundingClientRect();
      return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
    })()`);
    const presses = [];
    for (let i = 0; i < PRESSES; i++) {
      const mouse = (type) => page.send('Input.dispatchMouseEvent', { type, ...at, button: 'left', clickCount: 1 });
      await mouse('mousePressed');
      const { at: from, drawn, queued } = await page.eval('globalThis.__press');
      presses.push({ drawn: drawn - from, queued: queued - from });
      await mouse('mouseReleased');
      await new Promise((done) => setTimeout(done, 60));
    }
    const { took, over } = judge(presses, budgets);
    const said = Object.entries(took).map(([name, ms]) => `${name} in ${ms.toFixed(1)} of ${budgets[name]} ms`).join(', ');
    if (over.length) throw new Error(said);
    return said;
  } finally {
    await page.slow(1);
  }
}

const profile = webkit ? null : mkdtempSync(join(tmpdir(), 'confu-journeys-'));
const server = await serve(normalize(site));
const url = `http://127.0.0.1:${server.address().port}/`;
/** A tablet-sized primary touch pointer can scroll and close the instrument dialog. */
async function landscapeDrawer(page, url) {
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

let browser;
let page;
try {
  if (webkit) {
    page = await Driven.open();
  } else {
    browser = await launch(profile);
    page = await Debugged.open(browser.port);
  }
  const mod = (await page.eval('/Mac|iP(hone|ad|od)/.test(navigator.platform)')) ? 4 : 2;

  // The rest start from a playing song, so a failed boot ends the run.
  if (await journey('boot, start the audio, play and hear', () => boot(page, url))) {
    await journey('a live edit and its undo while the song plays', () => editAndUndo(page, mod));
    if (page.slow) {
      let slowed = false;
      await journey(`a ${SLOWDOWN}x CPU slowdown reaches the audio thread, or is shown not to`, async () => {
        const plain = await loadOver(page);
        await page.slow(SLOWDOWN);
        const slow = await loadOver(page);
        slowed = slow >= plain * (SLOWDOWN / 2) && slow - plain >= 2;
        if (!Number.isFinite(plain) || !Number.isFinite(slow)) throw new Error(`the status reads no load: "${await page.say()}"`);
        return `load ${plain}% plain, ${slow}% slowed: ${slowed ? 'it reaches the audio thread' : 'it does not reach the audio thread, so no slowed run'}`;
      });
      if (slowed) await journey(`the edit and its undo at a ${SLOWDOWN}x slowdown`, () => editAndUndo(page, mod));
      await page.slow(1);
    } else {
      console.log('# this engine has no CPU slowdown, so no slowed journeys');
    }
    // Escape lets the interface's focus go, so Space is the transport's.
    await journey('Tab walks every control and leaves the page', () =>
      tabOut(page).finally(async () => {
        // Coming back, the interface's focus returns to where it was; a
        // frame later, Escape lets it go.
        await page.eval(`document.getElementById('ui').focus(), new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))`);
        await page.key('Escape', 'Escape');
        await page.until(`document.activeElement === document.getElementById('ui')`, 'Escape gives the canvas the keys');
      }));
    await journey('the set\'s bar adds, takes away and scrolls between faces', () => set(page));
    await journey('studio.semantic: mirror keys and ranges operate independent faces', () =>
      faceControls(page).finally(async () => {
        await press(page, 'GROOVER');
        await holds(page, 'Kick Tune', true, 'GB-1 comes back');
        await page.eval(`document.getElementById('ui').focus(), new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))`);
        await page.key('Escape', 'Escape');
        await page.until(`document.activeElement === document.getElementById('ui')`, 'the groovebox canvas has the keys');
      }));
    await journey('stop, and the speakers fall silent', () => stop(page));
    await journey('reload, and the song plays again', async () => {
      const { dropouts, late } = await page.figures();
      await boot(page, url);
      return `before the reload: ${dropouts} dropouts, ${late} late events`;
    });
    await journey('the song and its undo outlive a reload, and one tab at a time has it', () => outlives(page, url, mod));
    await journey('pattern.E1: the song goes out as a file and comes back in one undo step', () => songFile(page, url, mod));
    await journey('studio.blend-controls: prepared take and split monitoring', () => blend(page));
    if (!webkit) {
      await journey('device.press-budgets: a press is drawn and queued in time on the reference load', () => pressBudgets(page, url));
      await journey('instruments.landscape-touch: Release stays touch sized', () => landscapeDrawer(page, url));
    }
  }
  await page.kept();
  if (page.errors.length) {
    results.push(false);
    console.log(`not ok - ${ROW}: the page threw: ${page.errors.join('; ')}`);
  }
} catch (error) {
  results.push(false);
  console.log(`not ok - ${ROW}: ${error.message}`);
} finally {
  await page?.close();
  // The browser leads its own process group: stopping the group stops its
  // helpers too, which can outlive the main process and still write here.
  if (browser && browser.child.exitCode === null && browser.child.signalCode === null) {
    const exited = new Promise((done) => browser.child.once('exit', done));
    try { process.kill(-browser.child.pid); } catch { browser.child.kill(); }
    await exited;
  }
  server.close();
  // A profile a late helper still holds is only left in the temp folder.
  try {
    if (profile) rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  } catch (error) {
    console.log(`# the browser profile stays in ${profile}: ${error.code}`);
  }
}
const failed = results.filter((ok) => !ok).length;
console.log(`${results.length - failed} of ${results.length} journeys pass`);
process.exit(failed || !results.length ? 1 : 0);
