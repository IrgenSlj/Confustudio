// The journeys (audio-host.browser-journeys): the built site in a real
// browser. The page, the worklet, both modules and the browser's audio
// thread are the ones a visitor gets; only the count of dropouts is fake.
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

import { HEARD, PLAYING, SILENCE, SOUND, STOPPED, UNHURT, boot, holds, press, steps } from './page.js';
import { Journeys } from './evidence.js';
import { blend, faceControls, fingerLoads, landscapeDrawer, set } from './faces.js';
import { heard } from './heard.js';
import { live } from './live.js';
import { budgetsFor, judge } from './press.js';
import { asks, catchSong, choose, library, longTake, sampler, sessions, told } from './sampler.js';
import { fullStorage, lastEdits, legacyLibrary, outlives } from './storage.js';
import { ownCap } from './swap.js';
import { through } from './through.js';
import { WORDS } from '../words.js';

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

const journeys = new Journeys(ROW, process.env.CONFU_EVIDENCE ?? join(tmpdir(), 'confu-evidence'), Date.now);
const journey = (name, run) => journeys.run(name, run);

/** Seconds of play each load reading covers. */
const WINDOW = 2;
/** The slowdown, and the rise in load that shows it reached the audio
 * thread: half the slowdown, and two points at least. */
const SLOWDOWN = 4;
/** Presses measured, their median judged. */
const PRESSES = 41;

// Taps whatever the page connects to the speakers, counts what the page
// asks of the engine and keeps what it throws, before the page's own
// scripts run: the server puts it first in the page. The one fake is the
// count of dropouts: a shared machine without a sound card drops out on
// its own, and three in two seconds stop the music (B10), so the page
// hears only the ones a journey plays (__drops).
const INSTRUMENT = `globalThis.__thrown = [];
globalThis.__drops = 0;
const own = globalThis.AudioContext && Object.getOwnPropertyDescriptor(AudioContext.prototype, 'playbackStats');
if (own) {
  Object.defineProperty(AudioContext.prototype, 'playbackStats', { configurable: true, get() {
    globalThis.__machine = own.get.call(this)?.underrunEvents;
    return { underrunEvents: globalThis.__drops };
  } });
}
addEventListener('error', (e) => __thrown.push(e.message));
addEventListener('unhandledrejection', (e) => __thrown.push(String(e.reason)));
if (globalThis.AudioNode) {
  const connect = AudioNode.prototype.connect;
  AudioNode.prototype.connect = function (to, ...rest) {
    const made = connect.call(this, to, ...rest);
    if (to instanceof AudioDestinationNode) {
      globalThis.__speaks = this;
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
  // Which records an edit holds (protocol.rs, code): 3 plays, 4 stops.
  const kinds = (bytes) => {
    if (!bytes) return undefined;
    const [v, all] = [new DataView(bytes.buffer ?? bytes, bytes.byteOffset ?? 0, bytes.byteLength), []];
    for (let at = 0; at + 4 <= v.byteLength; at += 4 + v.getUint16(at + 2, true)) all.push(v.getUint16(at, true));
    return all.join(' ');
  };
  // The computer's media keys play and pause the page too: they are told
  // among what the engine was sent.
  const media = globalThis.navigator?.mediaSession;
  const handle = media?.setActionHandler;
  if (handle) {
    media.setActionHandler = (action, run) => handle.call(media, action, run && ((...all) => {
      globalThis.__sent.push([Math.round(performance.now()), 'media key', action]);
      return run(...all);
    }));
  }
  globalThis.__asked = { load: 0, edit: 0 };
  // The last of them with their times, for a failure to tell.
  globalThis.__sent = [];
  MessagePort.prototype.postMessage = function (message, ...rest) {
    if (message?.type in globalThis.__asked) {
      globalThis.__asked[message.type]++;
      globalThis.__sent = [...globalThis.__sent.slice(-11), [Math.round(performance.now()), message.type, message.ticket ?? message.id, kinds(message.bytes)]];
    }
    if (message?.type === 'edit' && globalThis.__press) globalThis.__press.queued ??= performance.now();
    return post.call(this, message, ...rest);
  };
}
// The window hears a press before the page's own handler and again after.
addEventListener('pointerdown', (e) => { globalThis.__press = { at: Math.min(e.timeStamp, performance.now()) }; }, true);
addEventListener('pointerdown', () => { globalThis.__press.drawn = performance.now(); });`;

const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.json': 'application/json', '.webmanifest': 'application/manifest+json', '.png': 'image/png' };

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
    // The journeys hear the page's own output; the person at the computer
    // need not.
    '--mute-audio',
    // Nor may their play key, or another program's sound, stop the song.
    '--disable-features=HardwareMediaKeyHandling',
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

  /** Notes what was done to it or waited for, and in vain if there is an
   * `error`. */
  did(what, error) {
    return journeys.did(what, error);
  }

  /** Opens `url`, keeping what the page before it threw. */
  async go(url) {
    await this.kept();
    await this.did('open the page');
    await this.navigate(url);
  }

  /** How it sounds, for a failure to tell. */
  audio() {
    return this.eval(`(() => {
      const context = globalThis.__ear?.context;
      return {
        says: ['engine', 'state', 'told'].map((id) => document.getElementById(id)?.textContent),
        context: context?.state, clock: context?.currentTime, rate: context?.sampleRate,
        peak: ${HEARD}, asked: globalThis.__asked, sent: globalThis.__sent, now: Math.round(performance.now()), dropouts: globalThis.__machine, threw: globalThis.__thrown,
      };
    })()`);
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
        if (await this.eval(expression)) return await this.did(what);
      } catch (error) {
        threw = error;
      }
      if (Date.now() > end) {
        const why = threw ? threw.message : `the page says "${await this.say()}"`;
        const error = new Error(`${what}, not within ${ms} ms: ${why}`);
        await this.did(what, error);
        throw error;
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
    return { load: figure('Load'), late: figure('Late events') };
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
    await this.did(`key ${code}${modifiers ? ` with ${modifiers}` : ''}`);
    // A key code lets the browser do its own part, like Tab's walk.
    const windowsVirtualKeyCode = { Tab: 9 }[code];
    for (const type of ['rawKeyDown', 'keyUp']) {
      await this.send('Input.dispatchKeyEvent', { type, code, key, modifiers, windowsVirtualKeyCode });
    }
  }

  async shot() {
    return Buffer.from((await this.send('Page.captureScreenshot')).data, 'base64');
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
const DRIVEN = {
  Space: ' ', ArrowRight: '\uE014', Enter: '\uE007', Escape: '\uE00C', Insert: '\uE016', Tab: '\uE004',
};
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
    await this.did(`key ${code}${modifiers ? ` with ${modifiers}` : ''}`);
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

  async shot() {
    return Buffer.from(await this.call('GET', '/screenshot'), 'base64');
  }

  /** Ends the session, which closes its window, then the driver. */
  async close() {
    await this.call('DELETE', '').catch((error) => console.log(`# ${error.message}`));
    try { process.kill(-this.child.pid); } catch { this.child.kill(); }
  }
}

/** The device took the audio, as a phone does for a call, and the page says so. */
const TAKEN = `document.getElementById('told').textContent === ${JSON.stringify(WORDS.INTERRUPTED)}`;

/** Does what the page then asks: a key is a gesture as a tap is. */
async function giveBack(page) {
  // Taken, the speakers' last block stays as it was: only the clock tells.
  const clock = 'globalThis.__ear.context.currentTime';
  const at = await page.eval(clock);
  await page.key('Digit1', '1');
  await page.until(`${clock} > ${at} + 0.2 && ${PLAYING} && ${HEARD} > ${SOUND}`, 'a key gives the audio back, and the song goes on');
  await page.until(`!(${TAKEN})`, 'the page no longer says that the audio is gone');
}

/** The device takes the audio in mid-song (audio-host.shows-interrupted-audio-resumes-next-gesture). */
async function interrupted(page) {
  await page.eval('globalThis.__ear.context.suspend().then(() => true)');
  await page.until(TAKEN, 'the page says that the device took the audio');
  await giveBack(page);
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
  await page.until(`${PLAYING} && ${UNHURT} || ${TAKEN}`, 'the song plays on');
  const gave = await page.eval(TAKEN);
  if (gave) await giveBack(page);
  const { load, edit } = await page.eval('globalThis.__asked');
  return `the engine has had ${load} loads and ${edit} edits${gave ? '; the device took the audio, and a key gave it back' : ''}`;
}

/** Tab walks every mirrored control in order, then leaves the page;
 * Shift+Tab comes back to the last (input.tab-leaves-canvas). */
async function tabOut(page) {
  const FOCUSED = `(() => { const el = document.activeElement; return el?.closest('#mirror') ? el.getAttribute('aria-label') ?? el.textContent : null; })()`;
  const there = () => page.eval(`[...document.querySelectorAll('#mirror *')].filter((el) => el.tabIndex === 0).map((el) => el.getAttribute('aria-label') ?? el.textContent)`);
  let controls = await there();
  let walked;
  // The song plays on, and each pattern it comes to may have other controls
  // (the first has none before it): a walk counts where they stayed.
  for (let changed = true, walks = 0; changed && walks < 4; walks++) {
    if (controls.length < 40) throw new Error(`only ${controls.length} controls to walk`);
    await page.eval(`document.activeElement?.blur(), true`);
    walked = [];
    // Past the last control the browser takes the focus; headless, with no
    // address bar to take it, it wraps to the first.
    for (let i = 0; i < controls.length; i++) {
      await page.key('Tab', 'Tab');
      walked.push(await page.eval(FOCUSED));
    }
    const now = await there();
    changed = now.join('|') !== controls.join('|');
    if (changed) controls = now;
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

/** The song goes out as a file; after an edit the file brings it back in
 * one undo step, also through a reload, and another file changes nothing. */
async function songFile(page, url, mod) {
  const reads = (count, what) => page.until(`${steps()} === '${count}'`, what, 10_000);
  await page.key('Digit1', '1');
  const before = await page.eval(steps());
  await catchSong(page);
  await press(page, 'Project');
  await holds(page, 'File', true, 'the Project screen shows');
  await press(page, 'File');
  await holds(page, 'Export', true, 'the Project screen can export the song');
  await press(page, 'Export');
  await page.until(`globalThis.__song?.name.endsWith('.confu')`, 'Export saves a .confu file', 10_000);
  await asks(page, 'Import', 'song');
  await press(page, 'Sequencer');
  await reads(before, 'the steps show again');
  await page.key('Digit1', '1');
  for (const key of ['ArrowRight', 'ArrowRight', 'Enter']) await page.key(key, key);
  await page.until(`(${steps()} ?? '${before}') !== '${before}'`, 'a step goes on or off');
  const after = await page.eval(steps());
  await choose(page, 'song', `new File(['RIFF'], 'other.wav')`);
  await told(page, 'other.wav was not loaded', 'another file is refused with a reason');
  await reads(after, 'and changes nothing');
  await choose(page, 'song', 'globalThis.__song');
  await told(page, 'Undo brings back', 'the file opens');
  await reads(before, 'the song is as it went out');
  await page.key('KeyZ', 'z', mod);
  await reads(after, 'one undo brings the other back');
  await choose(page, 'song', 'globalThis.__song');
  await reads(before, 'the file opens again');
  const bytes = await page.eval('globalThis.__song.size');
  await boot(page, url);
  await page.key('Digit1', '1');
  await reads(before, 'the imported song is kept');
  return `${bytes} bytes`;
}

async function stop(page) {
  await page.key('Space', ' ');
  await page.until(STOPPED, 'Space stops');
  await page.until(`${HEARD} < ${SILENCE}`, 'the speakers fall silent', 10_000);
}

/** Three stumbles close together stop the music and say so; the player goes on in
 * Light, and the choice is put back for the journeys after this one. */
async function takesABreak(page) {
  const GO_ON = 'Go on in Light';
  const kept = await page.eval(`localStorage.getItem('confu.settings')`);
  await page.key('Space', ' ');
  await page.until(`${PLAYING} && ${HEARD} > ${SOUND}`, 'the song plays');
  // The page looks twice a second, and all it finds then are one.
  for (let i = 0; i < 3; i++) {
    await page.eval('globalThis.__drops += 14');
    await new Promise((done) => setTimeout(done, 550));
  }
  await holds(page, GO_ON, true, 'the overload is told');
  await page.until(`${STOPPED} && ${HEARD} < ${SILENCE}`, 'the music stops');
  await press(page, GO_ON);
  await page.until(`${PLAYING} && ${HEARD} > ${SOUND}`, 'the song goes on');
  await holds(page, GO_ON, false, 'the message leaves');
  await page.until(`document.querySelector('#engine').textContent.includes('32000')`, 'at the lower rate of Light');
  // One stumble as the engine moves: a browser tells it late, as dozens.
  await page.eval('globalThis.__drops += 40');
  await page.until(`document.querySelector('#state').textContent.includes('Dropouts 1.')`, 'the stumble is told');
  await new Promise((done) => setTimeout(done, 500));
  if (!(await page.eval(PLAYING))) throw new Error('a stumble on the way to Light stopped the music again');
  await page.until(`localStorage.getItem('confu.settings')?.includes('light')`, 'Light is kept');
  await page.eval(`(${JSON.stringify(kept)} === null ? localStorage.removeItem('confu.settings') : localStorage.setItem('confu.settings', ${JSON.stringify(kept)})), true`);
}

/** The load the status line reads after `WINDOW` seconds of play. */
async function loadOver(page) {
  await new Promise((done) => setTimeout(done, WINDOW * 1000));
  return (await page.figures()).load;
}

/** Presses FILL while the full example song plays, slowed to a phone's
 * pace, and holds each press to its two budgets. */
async function pressBudgets(page, url) {
  await boot(page, `${url}?demo`);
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

let browser;
let page;
try {
  if (webkit) {
    page = await Driven.open();
  } else {
    browser = await launch(profile);
    page = await Debugged.open(browser.port);
  }
  journeys.page = page;
  const mod = (await page.eval('/Mac|iP(hone|ad|od)/.test(navigator.platform)')) ? 4 : 2;

  // The rest start from a playing song, so a failed boot ends the run.
  if (await journey('boot, start the audio, play and hear', () => boot(page, url))) {
    await journey('a live edit and its undo while the song plays', () => editAndUndo(page, mod));
    await journey('the device takes the audio, and a key gives it back', () => interrupted(page));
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
      const slow = `the edit and its undo at a ${SLOWDOWN}x slowdown`;
      if (slowed) await journey(slow, () => editAndUndo(page, mod));
      else journeys.skip(slow, 'the slowdown does not reach the audio thread');
      await page.slow(1);
    } else {
      journeys.skip('a CPU slowdown reaches the audio thread, or is shown not to', 'this engine has no slowdown');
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
    if (await page.eval('globalThis.__machine !== undefined')) {
      await journey('an overload stops the music and says so, and Light goes on', () => takesABreak(page));
    } else {
      journeys.skip('an overload stops the music and says so, and Light goes on', 'this engine tells no dropouts');
    }
    await journey('reload, and the song plays again', async () => {
      const { late } = await page.figures();
      const dropouts = (await page.eval('globalThis.__machine')) ?? 'uncounted';
      await boot(page, url);
      return `before the reload: ${late} late events; the machine's own dropouts: ${dropouts}`;
    });
    await journey('the song and its undo outlive a reload, and one tab at a time has it', () => outlives(page, url, mod));
    await journey('project.retries-full-storage-save-cached-connection: a full disk is told, and the song goes in once there is room', () =>
      fullStorage(page, url).finally(() => page.eval('globalThis.__full = false')));
    await journey('project.recovers-second-two-tab-edits-without: a tab that loses the song before its edits are stored keeps them in a copy', () => lastEdits(page, url));
    await journey('project.next-keeps-legacy-library-intact: the first version\'s library stays byte for byte', () => legacyLibrary(page, url));
    await journey('pattern.E1: the song goes out as a file and comes back in one undo step', () => songFile(page, url, mod));
    await journey('project.sampler-plays-sequences-wav-that-survives: a WAV on a sampler survives a reload and its song\'s file', () => sampler(page, url));
    await journey('settings.knob-caps: a cap of one\'s own is worn, kept, shared and deleted', () => ownCap(page, url));
    await journey('studio.blend-controls: prepared take and split monitoring', () => blend(page));
    if (!webkit) {
      await journey('device.press-budgets: a press is drawn and queued in time on the reference load', () => pressBudgets(page, url));
      await journey('instruments.landscape-touch: Release stays touch sized', () => landscapeDrawer(page, url));
      await journey('pl1.media: a finger on Open file opens the file window', () => fingerLoads(page));
      await journey('studio.wave-sync: the screen takes each report as its sound leaves a late speaker', () => heard(page, url));
    }
    if (process.env.CONFU_CLI) {
      await journey('proto.live-window: a hand and an agent change the playing song in turn', async () => {
        // The program serves this page, not the server above. The phone engine
        // tells no dropouts.
        if (webkit) return live(page, process.env.CONFU_CLI, site, mod);
        // It also takes a program's hold on the page for a person's touch, and
        // still starts no sound: so does this one.
        const touched = "Object.defineProperty(UserActivation.prototype, 'hasBeenActive', { get: () => true });";
        const { identifier } = await page.send('Page.addScriptToEvaluateOnNewDocument', { source: `${INSTRUMENT}\n${touched}` });
        try {
          return await live(page, process.env.CONFU_CLI, site, mod);
        } finally {
          await page.send('Page.removeScriptToEvaluateOnNewDocument', { identifier });
        }
      });
    }
    // These leave a take on the deck.
    await journey('studio.library: a take survives a reload and loads on a deck and a sampler', () => library(page, url));
    await journey('studio.sessions: cues survive a reload, and the mixer', () => sessions(page, url));
    for (const kind of ['mp3', 'm4a']) await journey(`pl1.media: five minutes of ${kind.toUpperCase()} on a deck, each click on its frame`, () => longTake(page, kind));
    // Its hits fall between two beats, by the mouse that only Chromium's
    // protocol has here. By another name the site is a studio nobody has
    // touched: the others leave a take, and the cue alone in the left ear.
    if (!webkit && process.env.CONFU_CLI) {
      await journey('studio.play-through: a song in 7/8 from the take to the sound file, as without a window', () =>
        through(page, url.replace('127.0.0.1', 'localhost'), process.env.CONFU_CLI, mod));
    }
  } else {
    journeys.skip('every other journey', 'the song does not play');
  }
  await page.kept();
  if (page.errors.length) {
    await journeys.fail('the page threw nothing', new Error(page.errors.join('; ')));
  }
} catch (error) {
  await journeys.fail('the run goes to its end', error);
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
process.exit(journeys.finish() || !journeys.results.length ? 1 : 0);
