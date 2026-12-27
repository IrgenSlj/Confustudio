// The caps for the knobs (Settings, Swap knobs), fetched with their drawings
// when one is worn or the sheet opens. The browser draws each once, with its
// mark at twelve o'clock, and the app turns the picture; the die shows a
// face and the sweet a slice for each value, so theirs are several.

import { WORDS, fill } from './words.js';

/** The side of a frame, and of the drawings' own square. */
const SIDE = 256;
const ART = 200;
/** How far a knob turns to each side, in degrees: `pedal.rs`, SWEEP. */
const SWEEP = 135;

/** Each cap by its folder in `caps/`: its name, how far round its drawing
 * shows it, in degrees, its body's radius and the height of its centre in
 * the drawing, and `frames(svg)` for one that does not turn. */
export const CAPS = [
  { id: 'chicken-head', name: 'Chicken-head', angle: -54, radius: 46 },
  { id: 'dice', name: 'Dice', radius: 54, frames: faces },
  { id: 'flywheel', name: 'Flywheel', radius: 66 },
  { id: 'glazed-donut', name: 'Glazed Donut', angle: -18.9, radius: 58 },
  { id: 'hifi-white', name: 'Hi-Fi White', angle: -18.9, radius: 50 },
  { id: 'jawbreaker', name: 'Jawbreaker', radius: 54, frames: slices },
  { id: 'jukebox', name: 'Jukebox', angle: 32.4, radius: 57 },
  { id: 'liquid-glass', name: 'Liquid Glass', angle: 32.4, radius: 56 },
  { id: 'lollipop', name: 'Lollipop', angle: 13.5, radius: 54 },
  { id: 'macaron', name: 'Macaron', radius: 52, middle: 96 },
  { id: 'maglev', name: 'Maglev', radius: 48, middle: 88 },
  { id: 'marble', name: 'Marble', radius: 46, middle: 94 },
  { id: 'mercury', name: 'Mercury', radius: 53 },
  { id: 'see-through', name: 'See-through', angle: 13.5, radius: 54 },
  { id: 'studio-phenolic', name: 'Studio Phenolic', angle: 32.4, radius: 55 },
];

/** The die's six faces: its drawing with the pips of each. */
export function faces(svg) {
  const [low, mid, high] = [77, 100, 123];
  const pips = [
    [[mid, mid]],
    [[low, low], [high, high]],
    [[low, low], [mid, mid], [high, high]],
    [[low, low], [high, low], [low, high], [high, high]],
    [[low, low], [high, low], [mid, mid], [low, high], [high, high]],
    [[low, low], [high, low], [low, mid], [high, mid], [low, high], [high, high]],
  ];
  const drawn = /<circle cx="77" cy="77"[^>]*>\s*<circle cx="77" cy="77"[^>]*>/;
  const pip = drawn.exec(svg)[0];
  const at = ([x, y]) => pip.replaceAll('cx="77" cy="77"', `cx="${x}" cy="${y}"`);
  const all = /(<circle cx="(\d+)" cy="\2" r="8\.2"[^>]*>\s*)+/;
  return pips.map((face) => svg.replace(all, face.map(at).join('')));
}

/** The sweet cut open from where a knob starts to each of sixteen values:
 * its drawing with the slice's far edge moved. */
export function slices(svg) {
  return Array.from({ length: 16 }, (_, k) => {
    // Never quite shut nor quite round, where an arc has no way to go.
    const cut = Math.min(Math.max((k / 15) * 2 * SWEEP, 1), 2 * SWEEP);
    const angle = ((cut - SWEEP) * Math.PI) / 180;
    const edge = (r) => `${(100 + r * Math.sin(angle)).toFixed(1)} ${(100 - r * Math.cos(angle)).toFixed(1)}`;
    const wide = cut > 180;
    return svg
      .replaceAll('A53.5 53.5 0 0 1 124.3 52.3', `A53.5 53.5 0 ${wide ? 1 : 0} 1 ${edge(53.5)}`)
      .replaceAll('L124.3 52.3', `L${edge(53.5)}`)
      .replaceAll('L124.5 51.9 A54 54 0 1 1', `L${edge(54)} A54 54 0 ${wide ? 0 : 1} 1`);
  });
}

async function picture(src) {
  const image = new Image();
  image.src = src;
  await image.decode();
  return image;
}

/** One of ours, from its drawing. */
async function draw(cap) {
  const answer = await fetch(`caps/${cap.id}.svg`);
  if (!answer.ok) throw new Error(`${cap.name}: ${answer.status}`);
  const svg = await answer.text();
  const all = cap.frames?.(svg) ?? [svg];
  return raster(cap, all.map((one) => `data:image/svg+xml,${encodeURIComponent(one)}`));
}

/** `cap` with its pictures, `all` by their addresses, as `Interface.cap`
 * takes it. */
export async function raster(cap, all) {
  const { id, name, own, angle = 0, radius, middle = 100 } = cap;
  const cols = Math.ceil(Math.sqrt(all.length));
  const canvas = document.createElement('canvas');
  canvas.width = cols * SIDE;
  canvas.height = Math.ceil(all.length / cols) * SIDE;
  const g = canvas.getContext('2d', { willReadFrequently: true });
  for (const [k, image] of (await Promise.all(all.map(picture))).entries()) {
    const scale = SIDE / ART;
    g.setTransform(scale, 0, 0, scale, (k % cols) * SIDE, Math.floor(k / cols) * SIDE);
    g.translate(100, middle);
    g.rotate((-angle * Math.PI) / 180);
    g.drawImage(image, -100, -middle, ART, ART);
  }
  const { data } = g.getImageData(0, 0, canvas.width, canvas.height);
  return {
    id, name, own, cols, frames: all.length, turns: !cap.frames, side: SIDE,
    radius: radius / ART, centre: [0.5, middle / ART], pixels: data,
  };
}

/** The caps handed over, by their ids. */
export const told = new Set();
/** Hands `tell` the caps named in `ids`, or all of them, each once; the
 * person's own (own-caps.js) after ours. One that fails is drawn once more:
 * a phone's engine at times refuses a picture it has just decoded. One that
 * fails again holds up no other, and is named at the end. */
export async function caps(ids, tell) {
  const undrawn = [];
  let why;
  const hand = async (cap, drawn) => {
    if (told.has(cap.id) || !(ids?.includes(cap.id) ?? true)) return;
    told.add(cap.id);
    try {
      tell(await drawn(cap).catch(() => drawn(cap)));
    } catch (error) {
      why = error.message;
      told.delete(cap.id);
      undrawn.push(cap.name);
    }
  };
  for (const cap of CAPS) await hand(cap, draw);
  if (ids?.some((id) => id.startsWith('own-')) ?? true) {
    const { drawn, owned } = await import('./own-caps.js');
    for (const cap of await owned()) await hand(cap, drawn);
  }
  if (undrawn.length > 0) throw new Error(fill(WORDS.UNLOADED, undrawn.join(', '), why));
}
