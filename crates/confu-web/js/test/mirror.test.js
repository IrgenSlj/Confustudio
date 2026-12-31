// The mirror of the controls for screen readers and the keyboard, and what
// a finger does on it (`cargo xtask web test`), over the shipped module.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { GATHER_MS, Speech } from '../mirror.js';
import { IN } from '../wire.js';
import { Document } from './fake-dom.js';
import { open } from './interface.js';

/** The interface over a canvas in a page, its controls mirrored. */
function page(t) {
  const was = globalThis.ResizeObserver;
  globalThis.ResizeObserver = class { observe() {} };
  t.after(() => (globalThis.ResizeObserver = was));
  const doc = new Document();
  const canvas = doc.createElement('canvas');
  canvas.getBoundingClientRect = () => ({ left: 0, top: 0 });
  const root = doc.createElement('div');
  doc.body.appendChild(canvas);
  doc.body.appendChild(root);
  const said = [];
  const ui = open(canvas);
  ui.mirrorTo(root, { say: (text) => said.push(text) });
  ui.listen();
  return { ui, doc, canvas, root, said };
}

/** The mirror's element named `name`. */
const named = (root, name) => root.all().find((el) => (el.getAttribute('aria-label') ?? el.textContent) === name);

test('pattern.D6: the page mirrors the controls in the order Tab walks them, and a still frame changes none', (t) => {
  const { ui, doc, root } = page(t);
  // The first frame lays out; the second places what the layout found.
  ui.frame(0);
  ui.frame(16);
  const walked = root.all().filter((el) => el.tabIndex === 0).map((el) => el.getAttribute('aria-label'));
  assert.deepEqual(walked.slice(0, 6), ['CONFU', 'studio', 'Dot display', 'Play', 'Stop', 'Record']);
  const tune = named(root, 'Kick Tune');
  assert.equal(tune.tagName, 'INPUT');
  assert.equal(tune.type, 'range');
  assert.ok(tune.getAttribute('aria-valuetext'), 'it reads as it shows');
  assert.equal(named(root, 'Transport position: 1.1').tabIndex, -1, 'a readout is read, not walked');
  const tabs = named(root, 'Slider banks');
  assert.equal(tabs.getAttribute('role'), 'tablist');
  assert.deepEqual(tabs.children.map((el) => el.getAttribute('aria-selected')), ['false', 'true', 'false']);
  const changes = doc.changes;
  ui.frame(32);
  ui.frame(300);
  assert.equal(doc.changes, changes, 'a still frame moves nothing');
  // Where it shows, in the page's pixels: the canvas is 800 by 600.
  const zoom = named(root, 'Zoom in').style.cssText.match(/[\d.]+/g).map(Number);
  assert.ok(zoom[0] + zoom[2] <= 800 && zoom[1] + zoom[3] <= 600, `${zoom}`);
});

test('pattern.D6: a screen reader\'s press and value act on the control they name', (t) => {
  const { ui, root } = page(t);
  const kept = [];
  ui.ontheme = (name) => kept.push(name);
  ui.frame(0);
  named(root, 'studio').click();
  ui.frame(16);
  assert.deepEqual(kept, ['stage']);
  const tune = named(root, 'Kick Tune');
  const was = tune.getAttribute('aria-valuetext');
  tune.value = tune.max;
  tune.dispatch('input');
  ui.frame(32);
  // A value that moves while another control has the focus is sent at
  // the next quarter second.
  ui.frame(300);
  assert.equal(tune.value, tune.max);
  assert.notEqual(tune.getAttribute('aria-valuetext'), was);
});

test('an event stamped ahead of the page\'s clock does not stop the interface\'s', (t) => {
  const { ui, canvas, root } = page(t);
  ui.frame(0);
  ui.frame(16);
  // A browser under automation may stamp a press by another clock.
  const key = { code: 'KeyJ', key: 'j', ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, repeat: false };
  canvas.dispatch('keydown', { ...key, timeStamp: 1e12 });
  const tune = named(root, 'Kick Tune');
  // The jump lets one value through; the next must still come due.
  let now = ui.time;
  for (const to of [tune.max, tune.min]) {
    const was = tune.getAttribute('aria-valuetext');
    tune.value = to;
    tune.dispatch('input');
    ui.frame((now += 16));
    ui.frame((now += 300));
    assert.notEqual(tune.getAttribute('aria-valuetext'), was, `the value set to ${to} comes due`);
  }
});

test('pattern.D6: the focus is one between the page and the interface, and Tab is the browser\'s', (t) => {
  const { ui, doc, canvas, root } = page(t);
  const kept = [];
  ui.ontheme = (name) => kept.push(name);
  ui.frame(0);
  const studio = named(root, 'studio');
  studio.focus();
  ui.frame(16);
  // Its keys are the interface's, and only once.
  const key = (el, code, name) => {
    const kept = el.dispatch('keydown', { code, key: name, repeat: false });
    el.dispatch('keyup', { code, key: name, repeat: false });
    return kept;
  };
  assert.equal(key(studio, 'Space', ' '), true);
  assert.deepEqual(kept, ['stage'], 'the interface pressed the control it focused');
  assert.equal(key(studio, 'Tab', 'Tab'), false, 'Tab walks the page');
  // The interface letting its focus go hands the keys to the canvas.
  key(studio, 'Escape', 'Escape');
  ui.frame(32);
  assert.equal(doc.activeElement, canvas);
  assert.equal(canvas.tabIndex, -1, 'Tab leaves the page after the last control');
});

test('pattern.D6: a hidden button switches a screen reader\'s touch through the controls; a pad is a pressed-state button', (t) => {
  const { ui, doc, root } = page(t);
  const kept = [];
  ui.onsettings = (text) => kept.push(text);
  ui.frame(0);
  ui.frame(16);
  const button = doc.body.children.find((el) => el.textContent === 'Screen reader');
  assert.equal(button.tabIndex, -1, 'Tab never meets it');
  assert.equal(button.getAttribute('aria-pressed'), 'false');
  const tune = named(root, 'Kick Tune');
  assert.match(tune.style.cssText, /pointer-events:none/, 'off, the canvas keeps every touch');
  const pad = named(root, 'Step 1');
  assert.equal(pad.tagName, 'BUTTON');
  assert.ok(['true', 'false'].includes(pad.getAttribute('aria-pressed')), 'a pad says whether it is on');
  button.click();
  ui.frame(32);
  assert.equal(button.getAttribute('aria-pressed'), 'true');
  assert.match(tune.style.cssText, /pointer-events:auto/, 'on, a touch on a control reaches its element');
  assert.equal(JSON.parse(kept.at(-1)).reader, true, 'kept in the settings');
  button.click();
  ui.frame(48);
  assert.match(tune.style.cssText, /pointer-events:none/);
});

test('pattern.D6: with the screen reader on, a control that acts as a finger lifts acts once', (t) => {
  const { ui, doc, canvas, root } = page(t);
  let time = 0;
  const frame = () => ui.frame((time += 16));
  frame();
  doc.body.children.find((el) => el.textContent === 'Screen reader').click();
  frame();
  const gear = named(root, 'Settings');
  const [x, y, w, h] = gear.style.cssText.match(/[\d.]+/g).map(Number);
  const at = { pointerId: 7, pointerType: 'touch', button: 0, clientX: x + w / 2, clientY: y + h / 2, pressure: 0.5 };
  gear.dispatch('pointerdown', { ...at, timeStamp: time });
  // The canvas takes the pointer, so the browser says it left the mirror.
  canvas.hasPointerCapture = (id) => id === at.pointerId;
  gear.dispatch('pointerleave', { ...at, timeStamp: time });
  frame();
  canvas.dispatch('pointerup', { ...at, timeStamp: time });
  frame();
  frame();
  assert.ok(named(root, 'Audio/MIDI'), 'the settings are open');
});

test('with the screen reader on or off, a finger plays the control and the page neither zooms, scrolls nor opens a menu', async (t) => {
  const { ui, doc, canvas, root } = page(t);
  const button = doc.body.children.find((el) => el.textContent === 'Screen reader');
  let time = 0;
  const frame = () => ui.frame((time += 16));
  frame();
  frame();
  const pad = () => named(root, 'Step 2').getAttribute('aria-pressed');
  for (const reader of [false, true]) {
    if (reader) button.click();
    // Apart from the last tap, or two would be a double tap.
    time += 1000;
    frame();
    const [x, y, w, h] = named(root, 'Step 2').style.cssText.match(/[\d.]+/g).map(Number);
    const el = reader ? named(root, 'Step 2') : canvas;
    const at = { pointerId: 7, pointerType: 'touch', button: 0, clientX: x + w / 2, clientY: y + h / 2, pressure: 0.5 };
    const was = pad();
    el.dispatch('pointerdown', { ...at, timeStamp: time });
    frame();
    // The canvas captured the pointer: its end goes there.
    canvas.dispatch('pointerup', { ...at, timeStamp: time });
    // The browser's own click of the same press adds nothing.
    if (reader) el.click();
    frame();
    assert.notEqual(pad(), was, `a tap presses the pad once, reader ${reader}`);
    for (const type of ['touchmove', 'touchend', 'contextmenu']) assert.equal(el.dispatch(type), true, `${type}, reader ${reader}`);
  }
  // The press over, the screen reader's own click counts again.
  await new Promise((done) => setTimeout(done, 5));
  time += 1000;
  frame();
  const was = pad();
  named(root, 'Step 2').click();
  // The click reaches the pad on one frame and shows on the next.
  frame();
  frame();
  assert.notEqual(pad(), was, 'an assistive click after a finger');
  // A finger's press and the click the browser makes of it are one press.
  const looks = [];
  ui.ontheme = (name) => looks.push(name);
  const look = named(root, 'studio');
  const [x, y, w, h] = look.style.cssText.match(/[\d.]+/g).map(Number);
  const at = { pointerId: 8, pointerType: 'mouse', button: 0, clientX: x + w / 2, clientY: y + h / 2, pressure: 0.5 };
  time += 1000;
  look.dispatch('pointerdown', { ...at, timeStamp: time });
  frame();
  canvas.dispatch('pointerup', { ...at, timeStamp: time });
  look.click();
  for (let i = 0; i < 4; i++) frame();
  assert.equal(looks.length, 1, 'one press, one change of look');
});

test('the page gives no touch to the browser', () => {
  const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
  assert.match(html, /body, body \* \{ touch-action: none;/);
});

test('instruments.synth-sections-and-bend: section roles and Bend reach the browser mirror', (t) => {
  const { ui, canvas, root } = page(t);
  let time = 0;
  const frame = () => ui.frame(time += 16);
  const key = (el, name) => {
    el.dispatch('keydown', { code: name, key: name, timeStamp: time });
    el.dispatch('keyup', { code: name, key: name, timeStamp: time });
    frame();
  };
  ui.records.push(IN.RESIZE, 12, (v, at) => {
    v.setFloat32(at, 1180, true);
    v.setFloat32(at + 4, 820, true);
    v.setFloat32(at + 8, 2, true);
  });
  ui.records.push(IN.COARSE, 4, (v, at) => v.setUint32(at, 1, true));
  frame();
  canvas.focus();
  key(canvas, 'Insert');
  named(root, 'PolyPragmon').click();
  frame();
  const face = () => named(root, 'PolyPragmon');
  const section = (name) => face().children.find((el) => (
    el.getAttribute('role') === 'region' && el.getAttribute('aria-label') === name
  ));
  const scrollTo = (find) => {
    canvas.getBoundingClientRect = () => ({ left: 0, top: 0 });
    canvas.dispatch('pointermove', { clientX: 331, clientY: 730, pointerId: 1, pointerType: 'mouse', button: -1 });
    for (let i = 0; i < 24 && !find(); i++) {
      canvas.dispatch('wheel', { deltaMode: 0, deltaX: 0, deltaY: 360 });
      frame();
    }
    const el = find();
    assert.ok(el, 'the scrolled control appears in its section');
    return el;
  };
  const chorus = scrollTo(() => section('Chorus')?.children.find((el) => el.tagName === 'FIGURE'));
  assert.equal(chorus.getAttribute('aria-label'), 'Chorus delay preview');

  const bend = scrollTo(() => section('Bender')?.children.find((el) => el.type === 'range' && el.getAttribute('aria-label') === 'Bend'));
  assert.notEqual(bend.value, bend.max);
  bend.focus();
  frame();
  key(bend, 'End');
  assert.equal(bend.value, bend.max);
});

test('pattern.D6: what the device says is gathered, and a repeat is said again', () => {
  const region = { textContent: '' };
  let later;
  const speech = new Speech(region, { setTimeout: (f, ms) => ((later = [f, ms]), 1) });
  speech.say('Saved.');
  speech.say('');
  speech.say('Track 2.');
  assert.equal(region.textContent, '', 'not yet');
  assert.equal(later[1], GATHER_MS);
  later[0]();
  assert.equal(region.textContent, 'Saved. Track 2.');
  speech.say('Saved. Track 2.');
  later[0]();
  assert.notEqual(region.textContent, 'Saved. Track 2.');
  assert.equal(region.textContent.trim(), 'Saved. Track 2.');
});

test('input.tab-leaves-canvas: Tab walks every control and leaves after the last; playing says nothing', (t) => {
  const { ui, doc, canvas, root, said } = page(t);
  let time = 0;
  ui.frame(time);
  ui.frame((time += 16));
  assert.equal(canvas.tabIndex, -1, 'past the last control, Tab leaves the page');
  const walked = root.all().filter((el) => el.tabIndex === 0);
  assert.ok(walked.length > 40, `${walked.length} controls`);
  for (const el of walked) {
    el.focus();
    ui.frame((time += 16));
    ui.frame((time += 16));
    const name = el.getAttribute('aria-label');
    assert.equal(doc.activeElement, el, `${name} keeps the focus Tab gave it`);
    const kept = el.dispatch('keydown', { code: 'Tab', key: 'Tab', shiftKey: false, repeat: false });
    assert.equal(kept, false, `Tab from ${name} is the browser's`);
  }
  // Two seconds of play move the position, and nothing is said.
  doc.body.focus();
  for (let ms = 0; ms <= 2000; ms += 50) {
    ui.clock(48 * ms, 48000, true);
    ui.frame((time += 50));
  }
  assert.deepEqual(said.filter(Boolean), []);
});

test('pattern.D6: a name is pasted into the field that has the focus', (t) => {
  const { ui, root } = page(t);
  let time = 0;
  const frame = () => ui.frame((time += 16));
  frame();
  for (const name of ['Project', 'File', 'Rename song']) {
    named(root, name).click();
    for (let i = 0; i < 30; i++) frame();
  }
  const field = named(root, 'Song name');
  field.focus();
  // The Command key on a Mac, Ctrl elsewhere.
  const mac = /Mac/.test(globalThis.navigator?.platform ?? '');
  const press = (code, key) => {
    const event = { code, key, metaKey: mac, ctrlKey: !mac, repeat: false };
    const kept = field.dispatch('keydown', event);
    field.dispatch('keyup', event);
    frame();
    return kept;
  };
  assert.equal(press('KeyA', 'a'), true, 'selecting all is the interface\'s');
  assert.equal(press('KeyV', 'v'), false, 'the browser answers this one with a paste');
  const clipboardData = { getData: () => 'Night bus' };
  assert.equal(field.dispatch('paste', { clipboardData }), true, 'the element itself takes no text');
  frame();
  frame();
  assert.equal(field.value, 'Night bus');
});

test('pattern.D6: a panel that shuts with the focus in it leaves the keys to the interface', (t) => {
  const { ui, doc, canvas, root } = page(t);
  let time = 0;
  const frames = () => { for (let i = 0; i < 40; i++) ui.frame((time += 16)); };
  const press = (code, key) => {
    const event = { code, key, repeat: false };
    doc.activeElement.dispatch('keydown', event);
    doc.activeElement.dispatch('keyup', event);
    frames();
  };
  frames();
  canvas.focus();
  press('KeyT', 't');
  named(root, 'Add effect').focus();
  frames();
  press('KeyT', 't');
  assert.equal(named(root, 'Add effect'), undefined, 'the rack is shut');
  assert.equal(doc.activeElement, canvas, 'the canvas has the keys');
  press('KeyT', 't');
  assert.ok(named(root, 'Add effect'), 'the next key opens it again');
});
