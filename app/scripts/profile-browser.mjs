import { chromium, devices } from '@playwright/test';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
// Run against a Vite production preview. Traces stay in the ignored target dir.
const [baseURL = 'http://localhost:5291/', label = 'profile', rate = '4'] = process.argv.slice(2);
if (!/^[a-zA-Z0-9_-]+$/.test(label) || !Number.isFinite(Number(rate)) || Number(rate) < 1) {
  throw new Error('Provide a short alphanumeric run label and a CPU throttle of at least 1.');
}
const output = new URL('../../target/browser-profile/', import.meta.url);
await mkdir(output, { recursive: true });
const browser = await chromium.launch({ channel: 'chrome' });
const stress = new URL('../../examples/gb1-stress.confu-song.json', import.meta.url);

const round = value => Math.round(value * 100) / 100;
const p95 = values => {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted.length ? round(sorted[Math.ceil(sorted.length * 0.95) - 1]) : null;
};

async function run(song) {
  const context = await browser.newContext(devices['Pixel 7']);
  const page = await context.newPage();
  const cdp = await context.newCDPSession(page);
  await cdp.send('Emulation.setCPUThrottlingRate', { rate: Number(rate) });
  await page.addInitScript(() => {
    window.profileEvents = [];
    new PerformanceObserver(list => {
      for (const e of list.getEntries()) if (e.interactionId) window.profileEvents.push({
        id: e.interactionId, name: e.name, start: e.startTime, duration: e.duration, handler: e.processingEnd - e.processingStart,
      });
    }).observe({ type: 'event', durationThreshold: 16 });
  });
  const button = name => page.getByRole('button', { name, exact: true });
  const tab = name => page.getByRole('navigation', { name: 'Gear' }).getByRole('button', { name, exact: true });
  const pad = page.getByRole('button', { name: /^Step 3,/ });
  const effects = page.getByRole('region', { name: 'Effects rack' });
  const samples = {};
  async function phase(name, work) {
    await page.evaluate(name => performance.mark('profile:' + name + ':start'), name);
    const start = await page.evaluate(() => performance.now());
    await work();
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    await page.evaluate(name => performance.mark('profile:' + name + ':end'), name);
    const end = await page.evaluate(() => performance.now());
    samples[name] = { start, end };
  }
  try {
    const events = [];
    cdp.on('Tracing.dataCollected', packet => { events.push(...packet.value); });
    await cdp.send('Tracing.start', { categories: 'devtools.timeline,blink.user_timing,disabled-by-default-devtools.timeline', transferMode: 'ReportEvents' });
    await page.goto(baseURL);
    await pad.waitFor();
    await page.waitForFunction(() => performance.getEntriesByName('first-contentful-paint').length > 0);
    const cold = await page.evaluate(() => ({
      readyMs: performance.now(),
      fcpMs: performance.getEntriesByName('first-contentful-paint')[0]?.startTime,
    }));
    if (song === 'stress') {
      await tab('Project').tap();
      await page.getByLabel('Song file', { exact: true }).setInputFiles({
        name: 'Stress.confu-song.json', mimeType: 'application/json', buffer: await readFile(stress),
      });
      await page.getByRole('combobox', { name: 'Song', exact: true }).locator('option:checked').filter({ hasText: 'Stress' }).waitFor({ state: 'attached' });
      await button('Song mode').tap();
      await tab('Seq').tap();
    }
    await phase('play', async () => {
      await button('Play').tap();
      await button('Pause').waitFor();
    });
    await phase('idle-playback', () => page.waitForTimeout(1400));
    await phase('pad-edits', async () => {
      for (let i = 0; i < 12; i++) await pad.tap();
    });
    await phase('tempo-sweep', async () => {
      const knob = page.getByRole('slider', { name: 'Tempo', exact: true });
      const initial = await knob.getAttribute('aria-valuetext');
      const tempo = await knob.boundingBox();
      const x = Math.round(tempo.x + tempo.width / 2);
      const y = Math.round(tempo.y + tempo.height / 2);
      const touch = (type, ty) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [{ x, y: ty }] });
      await touch('touchStart', y);
      for (let i = 0; i < 30; i++) await touch('touchMove', y - 2 * i);
      await touch('touchEnd', y);
      if (await knob.getAttribute('aria-valuetext') === initial) throw new Error('Tempo gesture did not edit the song');
    });
    await phase('drawer-switch', async () => {
      for (let i = 0; i < 3; i++) {
        await tab('FX').tap();
        await effects.getByRole('button', { name: 'Master', exact: true }).tap();
        await effects.getByRole('button', { name: 'Close effects' }).tap();
      }
    });
    await phase('mixer-playback', async () => {
      await tab('Mixer').tap();
      await page.waitForTimeout(1400);
    });
    const timings = await page.evaluate(() => window.profileEvents);
    const done = new Promise(resolve => cdp.once('Tracing.tracingComplete', resolve));
    await cdp.send('Tracing.end');
    await done;
    await writeFile(new URL(label + '-' + song + '.trace.json', output), JSON.stringify({ traceEvents: events }));
    const ranges = Object.fromEntries(events.filter(e => e.name?.startsWith('profile:')).map(e => [e.name, e]));
    const out = {};
    for (const [phase, { start, end }] of Object.entries(samples)) {
      const begin = ranges['profile:' + phase + ':start'];
      const finish = ranges['profile:' + phase + ':end'];
      if (!begin || !finish) throw new Error('Missing trace bounds for ' + phase);
      const renderer = events.filter(e => e.ph === 'X' && e.pid === begin.pid && e.tid === begin.tid && e.ts >= begin.ts && e.ts < finish.ts);
      const costs = names => renderer.filter(e => names.includes(e.name)).map(e => e.dur / 1000);
      const render = costs(['Layout', 'UpdateLayoutTree', 'PrePaint', 'Paint']);
      const tasks = costs(['RunTask']);
      const frames = costs(['FireAnimationFrame']);
      const interactions = new Map();
      for (const e of timings) if (e.start >= start && e.start < end) interactions.set(e.id, Math.max(e.duration, interactions.get(e.id) ?? 0));
      out[phase] = {
        ms: round(end - start), renderMs: round(render.reduce((a, b) => a + b, 0)),
        taskP95: p95(tasks), taskMax: round(Math.max(0, ...tasks)), rAFp95: p95(frames),
        renderP95: p95(render), interactionN: interactions.size, interactionP95: p95(interactions.values()),
      };
    }
    console.log(JSON.stringify({ label, song, browser: browser.version(), rate, cold, phases: out }, null, 2));
  } finally { await context.close(); }
}

try {
  for (const song of ['demo', 'stress']) await run(song);
} finally { await browser.close(); }
