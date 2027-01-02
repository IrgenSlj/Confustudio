// The journey of a song that a person and an agent change together, for
// browser.js: `confu mcp --live` serves the site, the page is the person's
// window, and the agent's calls go in at the program's input.

import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';

import { PLAYING, RUNNING, STOPPED, steps } from './page.js';

/** An agent on `site`, once the program says where the window opens. */
async function agent(confu, site) {
  const child = spawn(confu, ['mcp', '--live', site, '--port', '0', '--grant', 'read,edit'], { stdio: ['pipe', 'pipe', 'pipe'] });
  const waits = new Map();
  let id = 0;
  createInterface({ input: child.stdout }).on('line', (line) => {
    const reply = JSON.parse(line);
    waits.get(reply.id)?.(reply);
    waits.delete(reply.id);
  });
  const address = await new Promise((done, fail) => {
    child.on('error', fail);
    child.on('exit', (code) => fail(new Error(`the program ended (${code})`)));
    createInterface({ input: child.stderr }).on('line', (line) => {
      const at = /http:\S+/.exec(line)?.[0];
      if (at) done(at);
    });
  });
  /** What tool `name` says; a refusal begins with `!`. */
  const call = async (name, args = {}) => {
    const params = { name, arguments: args, _meta: { 'io.modelcontextprotocol/protocolVersion': '2026-07-28' } };
    child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id: ++id, method: 'tools/call', params })}\n`);
    const { result, error } = await new Promise((done) => waits.set(id, done));
    if (error) throw new Error(error.message);
    return `${result.isError ? '!' : ''}${result.content[0].text}`;
  };
  return { address, call, end: () => child.kill() };
}

const says = (said, words, what) => {
  if (!said.includes(words)) throw new Error(`${what}: "${words}" is not in "${said}"`);
};

/** Hand and agent take turns on the playing song: each keeps what the other
 * did, the agent's change is one undo in the window, a change made while a
 * hand is down waits for it, and it all works in a window out of sight. */
export async function live(page, confu, site, mod) {
  const { address, call, end } = await agent(confu, site);
  try {
    says(await call('look'), '!No window has the song open', 'before the page is open');
    await page.go(address);
    await page.until(RUNNING, 'the studio starts at the program\'s address', 10_000);
    const reads = (count, what) => page.until(`${steps()} === '${count}'`, what);
    await page.until(`!!${steps()}`, 'the song is there');
    says(await call('play', { do: 'play' }), '!A browser starts no sound', 'before a first touch');
    // A song nobody has touched is in no journal yet.
    says(await call('look'), 'Kick', 'an untouched song');
    await page.key('Space', ' ');
    await page.until(PLAYING, 'Space plays');

    // The hand puts a step, then the agent sets the tempo.
    await page.key('Digit1', '1');
    const before = await page.eval(steps());
    for (const key of ['ArrowRight', 'ArrowRight', 'Enter']) await page.key(key, key);
    await page.until(`${steps()} !== '${before}'`, 'a step goes on or off');
    const hand = await page.eval(steps());
    const began = Date.now();
    says(await call('sound', { changes: [{ track: 'Song', control: 'Tempo', to: '101' }] }), '101', 'the agent sets the tempo');
    const took = Date.now() - began;
    await reads(hand, 'the hand\'s step stays');
    says(await call('look'), '101', 'the window has the tempo');
    const told = "document.getElementById('told').textContent";
    await page.until(`${told}.startsWith('The agent changed the song.')`, 'the window says who changed it');
    if (!(await page.eval(PLAYING))) throw new Error('the song stopped at the agent\'s change');

    // Its own line runs over the display, and leaves the song alone.
    says(await call('say', { text: 'Your turn now', console: 'GROOVER' }), 'It runs', 'the agent says a line');
    await page.until("document.getElementById('said').textContent.toLowerCase().includes('your turn now')", 'the display reads it out');
    says(await call('say', { text: 'Hi', console: 'PLAYER 9' }), '!The display stays as it is: The consoles are GROOVER', 'a console that is not there');

    // One undo in the window takes the agent's change, the next the hand's.
    await page.key('KeyZ', 'z', mod);
    const undone = await call('look');
    if (undone.includes('101')) throw new Error('one undo left the agent\'s tempo');
    await reads(hand, 'and only that');
    says(await call('undo'), '!', 'the agent does not take back a hand\'s change');
    await page.key('KeyZ', 'z', mod);
    await reads(before, 'the next undo is the hand\'s own');

    // A key held down: the change waits, and says so when it lasts.
    const held = (type, code = 'F13', key = '') => page.eval(`dispatchEvent(new KeyboardEvent('${type}', { code: '${code}', key: '${key}' }))`);
    await held('keydown');
    says(await call('sound', { changes: [{ track: 'Song', control: 'Tempo', to: '102' }] }), '!Nothing changed: the person is playing', 'a held key');
    await held('keyup');
    // Undo as a Mac tells it: never that the Z was let go, only the Cmd.
    for (const [type, code, key] of [['keydown', 'MetaLeft', 'Meta'], ['keydown', 'KeyZ', 'z'], ['keyup', 'MetaLeft', 'Meta']]) await held(type, code, key);

    // Out of sight the browser gives the page no frames.
    await page.eval(`(() => {
      Object.defineProperty(document, 'hidden', { configurable: true, get: () => true });
      globalThis.requestAnimationFrame = () => 1;
    })()`);
    says(await call('sound', { changes: [{ track: 'Song', control: 'Tempo', to: '103' }] }), '103', 'in a hidden window');
    says(await call('look'), '103', 'which took it');
    says(await call('play', { do: 'stop' }), 'It has stopped', 'the agent stops the song');
    await page.until(STOPPED, 'it stops');
    says(await call('play', { do: 'stop' }), 'It was not playing', 'once');
    says(await call('play', { do: 'play' }), 'It plays', 'and starts it');
    await page.until(PLAYING, 'it plays');
    await call('play', { do: 'stop' });
    await page.until(`${told} === ''`, 'what it said of the agent goes away', 10_000);
    return `a change lands in ${took} ms`;
  } finally {
    end();
  }
}
