// The journeys (audio-host.browser-journeys): the built site in a real
// browser, headless, driven over its debugging protocol with Node's own
// WebSocket. No fakes: the page, the worklet, both modules and the
// browser's audio thread are the ones a visitor gets.
//
// CONFU_BROWSER names the browser's executable; CONFU_BROWSER_FLAGS adds
// what a machine needs (a CI runner without a sandbox or a GPU). Waits are
// on conditions, never fixed sleeps; only the load windows run for a set
// time, since they measure.

import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { extname, join, normalize, sep } from 'node:path';

const site = process.env.CONFU_SITE;
const executable = process.env.CONFU_BROWSER;
if (!site || !executable) {
  console.error('run through `cargo xtask web browser`, with CONFU_BROWSER naming a browser that speaks the debugging protocol');
  process.exit(2);
}

/** A peak the ear calls sound, and one it calls silence (-60 dB). */
const SOUND = 0.01;
const SILENCE = 0.001;
/** Seconds of play each load reading covers. */
const WINDOW = 2;
/** The slowdown, and the rise in load that shows it reached the audio
 * thread: half the slowdown, and two points at least. */
const SLOWDOWN = 4;

// Taps whatever the page connects to the speakers, and counts what the
// page asks of the engine, before the page's own scripts run.
const INSTRUMENT = `if (globalThis.AudioNode) {
  const connect = AudioNode.prototype.connect;
  AudioNode.prototype.connect = function (to, ...rest) {
    const made = connect.call(this, to, ...rest);
    if (to instanceof AudioDestinationNode) {
      globalThis.__ear = new AnalyserNode(this.context, { fftSize: 2048 });
      connect.call(this, globalThis.__ear);
    }
    return made;
  };
  const post = MessagePort.prototype.postMessage;
  globalThis.__asked = { load: 0, edit: 0 };
  MessagePort.prototype.postMessage = function (message, ...rest) {
    if (message?.type in globalThis.__asked) globalThis.__asked[message.type]++;
    return post.call(this, message, ...rest);
  };
}`;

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
      const body = readFileSync(file);
      response.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' }).end(body);
    } catch {
      response.writeHead(404).end();
    }
  });
  return new Promise((done) => server.listen(0, '127.0.0.1', () => done(server)));
}

/** Starts the browser and resolves its debugging endpoint. */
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

/** One page over the debugging protocol. */
class Page {
  static async open(port) {
    const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
    const target = targets.find((t) => t.type === 'page');
    const socket = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((done, fail) => {
      socket.onopen = done;
      socket.onerror = () => fail(new Error('the debugging socket did not open'));
    });
    return new Page(socket);
  }

  constructor(socket) {
    this.socket = socket;
    this.next = 0;
    this.calls = new Map();
    this.errors = [];
    socket.onmessage = ({ data }) => {
      const message = JSON.parse(data);
      const call = this.calls.get(message.id);
      if (call) {
        this.calls.delete(message.id);
        if (message.error) call.fail(new Error(`${call.method}: ${message.error.message}`));
        else call.done(message.result);
      } else if (message.method === 'Runtime.exceptionThrown') {
        this.errors.push(message.params.exceptionDetails.exception?.description ?? message.params.exceptionDetails.text);
      }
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

  say() {
    return this.eval(`document.getElementById('state').textContent`);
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

  /** Presses and releases a key by its code, with modifiers as the
   * protocol counts them: 1 Alt, 2 Control, 4 Meta, 8 Shift. */
  async key(code, key, modifiers = 0) {
    // A key code lets the browser do its own part, like Tab's walk.
    const windowsVirtualKeyCode = { Tab: 9 }[code];
    for (const type of ['rawKeyDown', 'keyUp']) {
      await this.send('Input.dispatchKeyEvent', { type, code, key, modifiers, windowsVirtualKeyCode });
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

  /** The footer's figures. */
  async figures() {
    const said = await this.say();
    const figure = (name) => Number(new RegExp(`${name} (\\d+)`).exec(said)?.[1] ?? NaN);
    return { load: figure('Load'), dropouts: figure('Dropouts'), late: figure('Late events') };
  }
}

const results = [];
async function journey(name, run) {
  const began = Date.now();
  try {
    const note = await run();
    results.push(true);
    console.log(`ok - audio-host.browser-journeys: ${name} (${Date.now() - began} ms)${note ? `: ${note}` : ''}`);
    return true;
  } catch (error) {
    results.push(false);
    console.log(`not ok - audio-host.browser-journeys: ${name}: ${error.message}`);
    return false;
  }
}

const RUNNING = `document.getElementById('engine').textContent !== ''`;
const PLAYING = `document.getElementById('state').textContent.startsWith('Playing')`;
const STOPPED = `document.getElementById('state').textContent.startsWith('Stopped')`;
const UNHURT = `!/Recovered|refused|stopped|did not start/.test(document.getElementById('state').textContent)`;

/** Opens the page, starts the audio with a press, and plays: the sound
 * reaches the speakers. */
async function boot(page, url) {
  // The page before this one never passes for it.
  await page.eval('globalThis.__left = true');
  await page.send('Page.navigate', { url });
  await page.until(`!globalThis.__left && ${RUNNING}`, 'the engine starts behind the interface, with no window to press', 10_000);
  // The first key both starts the audio and plays.
  await page.key('Space', ' ');
  await page.until(PLAYING, 'Space plays');
  await page.until(`${HEARD} > ${SOUND}`, 'the song reaches the speakers');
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

async function stop(page) {
  await page.key('Space', ' ');
  await page.until(STOPPED, 'Space stops');
  await page.until(`${HEARD} < ${SILENCE}`, 'the speakers fall silent', 10_000);
}

/** The load the footer reads after `WINDOW` seconds of play. */
async function loadOver(page) {
  await new Promise((done) => setTimeout(done, WINDOW * 1000));
  return (await page.figures()).load;
}

const profile = mkdtempSync(join(tmpdir(), 'confu-journeys-'));
const server = await serve(normalize(site));
const url = `http://127.0.0.1:${server.address().port}/`;
let browser;
try {
  browser = await launch(profile);
  const page = await Page.open(browser.port);
  await page.send('Runtime.enable');
  await page.send('Page.enable');
  await page.send('Page.addScriptToEvaluateOnNewDocument', { source: INSTRUMENT });
  const mod = (await page.eval('/Mac|iP(hone|ad|od)/.test(navigator.platform)')) ? 4 : 2;

  // The rest start from a playing song, so a failed boot ends the run.
  if (await journey('boot, start the audio, play and hear', () => boot(page, url))) {
    await journey('a live edit and its undo while the song plays', () => editAndUndo(page, mod));
    let slowed = false;
    await journey(`a ${SLOWDOWN}x CPU slowdown reaches the audio thread, or is shown not to`, async () => {
      const plain = await loadOver(page);
      await page.send('Emulation.setCPUThrottlingRate', { rate: SLOWDOWN });
      const slow = await loadOver(page);
      slowed = slow >= plain * (SLOWDOWN / 2) && slow - plain >= 2;
      if (!Number.isFinite(plain) || !Number.isFinite(slow)) throw new Error(`the footer reads no load: "${await page.say()}"`);
      return `load ${plain}% plain, ${slow}% slowed: ${slowed ? 'it reaches the audio thread' : 'it does not reach the audio thread, so no slowed run'}`;
    });
    if (slowed) await journey(`the edit and its undo at a ${SLOWDOWN}x slowdown`, () => editAndUndo(page, mod));
    await page.send('Emulation.setCPUThrottlingRate', { rate: 1 });
    // Escape lets the interface's focus go, so Space is the transport's.
    await journey('Tab walks every control and leaves the page', () =>
      tabOut(page).finally(async () => {
        // Coming back, the interface's focus returns to where it was; a
        // frame later, Escape lets it go.
        await page.eval(`document.getElementById('ui').focus(), new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))`);
        await page.key('Escape', 'Escape');
        await page.until(`document.activeElement === document.getElementById('ui')`, 'Escape gives the canvas the keys');
      }));
    await journey('stop, and the speakers fall silent', () => stop(page));
    await journey('reload, and the song plays again', async () => {
      const { dropouts, late } = await page.figures();
      await boot(page, url);
      return `before the reload: ${dropouts} dropouts, ${late} late events`;
    });
  }
  if (page.errors.length) {
    results.push(false);
    console.log(`not ok - audio-host.browser-journeys: the page threw: ${page.errors.join('; ')}`);
  }
} catch (error) {
  results.push(false);
  console.log(`not ok - audio-host.browser-journeys: ${error.message}`);
} finally {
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
    rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  } catch (error) {
    console.log(`# the browser profile stays in ${profile}: ${error.code}`);
  }
}
const failed = results.filter((ok) => !ok).length;
console.log(`${results.length - failed} of ${results.length} journeys pass`);
process.exit(failed || !results.length ? 1 : 0);
