// The studio's page as a window an agent works on (live.rs), which puts this
// at the end of it. The page stays as every visitor has it: its song is read
// where the page itself keeps it, a change goes in as a file the person
// picks does, and the keys pressed are the ones a screen reader finds.

import { Shelf, framed } from './songs.js';

const shelf = new Shelf();
const pause = (ms) => new Promise((done) => setTimeout(done, ms));
/** How long a change waits for the hands to rest, how long they must have,
 * and how long the page has to do what it is asked, in milliseconds. */
const PATIENCE = 2_000;
const REST = 150;
const TAKES = 3_000;

const down = new Set();
let moved = -REST;
/** Whether a hand was on this page: before that a browser starts no sound.
 * `navigator.userActivation` does not tell: Safari's says so at once in a
 * page that a program holds, and it still starts none. */
let touched = false;
for (const type of ['pointerdown', 'pointermove', 'pointerup', 'pointercancel', 'keydown', 'keyup', 'wheel']) {
  addEventListener(type, (e) => {
    touched ||= e.isTrusted && (type === 'pointerup' || type === 'keydown');
    const held = e.pointerId === undefined ? e.code : e.pointerId;
    if (type === 'pointerdown' || type === 'keydown') down.add(held);
    else if (type !== 'pointermove') down.delete(held);
    else if (!down.has(held)) return;
    moved = performance.now();
  }, { capture: true, passive: true });
}
addEventListener('blur', () => down.clear());

/** Lets the page run a frame, which stores what changed. A hidden page runs
 * none by itself, but one when it is told that it is out of sight. */
async function frame() {
  if (document.hidden) document.dispatchEvent(new Event('visibilitychange'));
  else await Promise.race([new Promise(requestAnimationFrame), pause(100)]);
}

/** The song as the page keeps it, and how far it had come: the journal only
 * grows. */
async function kept() {
  await frame();
  const { newest, segments } = await shelf.read();
  return { at: `${newest}.${segments.at(-1)?.length ?? 0}`, body: framed(segments) };
}

/** Tries `done` until it gives something, for as long as the page has. */
async function within(done) {
  for (const end = performance.now() + TAKES; performance.now() < end; await pause(25)) {
    const got = await done();
    if (got) return got;
  }
  return undefined;
}

const playing = () => document.getElementById('state').textContent.startsWith('Playing');

const does = {
  song: kept,
  async take({ at, song }) {
    const end = performance.now() + PATIENCE;
    while (down.size || performance.now() - moved < REST) {
      if (performance.now() > end) return { no: 'hands' };
      await pause(25);
    }
    if ((await kept()).at !== at) return { no: 'changed' };
    const input = document.getElementById('song');
    const files = new DataTransfer();
    files.items.add(new File([song], 'The agent’s change', { type: 'application/x-confu-agent' }));
    input.files = files.files;
    input.dispatchEvent(new Event('change'));
    const took = await within(async () => {
      const now = await kept();
      return now.at !== at && now;
    });
    return took ?? { no: 'refused', why: document.getElementById('told').textContent };
  },
  async play({ on }) {
    if (playing() === on) return { was: '1' };
    if (on && !touched) return { no: 'silent' };
    // While the song runs down after a stop the key has another name.
    const key = await within(async () => {
      await frame();
      return document.querySelector(`#mirror [aria-label="${on ? 'Play' : 'Stop'}"]`);
    });
    if (!key) return { no: 'elsewhere' };
    key.click();
    const follows = await within(async () => {
      await frame();
      return playing() === on;
    });
    return follows ? {} : { no: 'unheard' };
  },
  /** The page puts why it does not into the event. */
  async say({ text, console }) {
    const line = new CustomEvent('confu-say', { detail: { text, console, why: '' } });
    document.dispatchEvent(line);
    await frame();
    return line.detail.why ? { no: 'unsaid', why: line.detail.why } : {};
  },
};

if (!new URLSearchParams(location.search).has('demo')) {
  const events = new EventSource('/live/events');
  events.onmessage = async ({ data }) => {
    const { n, ask, ...rest } = JSON.parse(data);
    const { body, ...said } = await does[ask](rest).catch((error) => ({ no: 'failed', why: error.message }));
    await fetch(`/live/answer?${new URLSearchParams({ n, ...said })}`, { method: 'POST', body });
  };
  // Another tab takes the song: that one is the window from here on.
  new BroadcastChannel('confu.studio').addEventListener('message', () => events.close());
}
