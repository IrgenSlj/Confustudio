import { drawMember, hitEnergy, memberOf } from './band';
import type { Track } from './controls';

/** The screen's oscilloscope: a min/max trace per column, drawn on a canvas
 * whose size and colour are measured once per device pixel ratio. */

type Surface = { context: CanvasRenderingContext2D; width: number; height: number; dpr: number; colour: string };
/** The track whose Band member rides the wave, and when its hit light ends
 * (performance time, 115 ms after the hit). */
export type Surfer = { track: Track; hitUntil: number | undefined };

const surfaces = new WeakMap<HTMLCanvasElement, Surface>();

export function measureScope(canvas: HTMLCanvasElement) {
  const context = canvas.getContext('2d');
  if (!context) return;
  const width = canvas.clientWidth, height = canvas.clientHeight, dpr = devicePixelRatio;
  if (canvas.width !== Math.round(width * dpr) || canvas.height !== Math.round(height * dpr)) {
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
  }
  const surface = { context, width, height, dpr, colour: getComputedStyle(canvas).color };
  surfaces.set(canvas, surface);
  return surface;
}

/** The scope trace; with a `surfer`, that track's Band member rides the
 * wave at 70% across, tilting with its slope and hopping on its hits. */
export function drawScope(canvas: HTMLCanvasElement, wave: Float32Array, surfer?: Surfer, now = 0) {
  const cached = surfaces.get(canvas);
  const surface = cached?.dpr === devicePixelRatio ? cached : measureScope(canvas);
  if (!surface) return;
  const { context, width, height, dpr, colour } = surface;
  context.setTransform(dpr, 0, 0, dpr, 0, 0);
  context.clearRect(0, 0, width, height);
  context.strokeStyle = colour;
  context.lineWidth = Math.max(1, width / (wave.length / 2) * 0.45);
  context.lineCap = 'round';
  const y = (value: number) => height * (0.5 - Math.max(-1, Math.min(1, value)) * 0.45);
  context.beginPath();
  for (let column = 0; column < wave.length / 2; column++) {
    const x = (column + 0.5) * width / (wave.length / 2);
    const top = y(wave[column * 2 + 1]!);
    const bottom = y(wave[column * 2]!);
    context.moveTo(x, top);
    context.lineTo(x, Math.max(bottom, top + 0.5));
  }
  context.stroke();
  const columns = wave.length / 2;
  if (!surfer || columns < 4 || height < 40) return;
  const at = Math.floor(columns * 0.7);
  const crest = (column: number) => y(wave[column * 2 + 1]!);
  const x = (at + 0.5) * width / columns;
  const slope = (crest(at + 1) - crest(at - 1)) / (2 * width / columns);
  const until = surfer.hitUntil;
  const k = until === undefined ? 0 : hitEnergy((now - (until - 115)) / 1000);
  drawMember(context, memberOf(surfer.track), x, crest(at) - 2, Math.max(1.6, Math.min(2.6, height / 40)), colour,
    { k, lift: k * 6, tilt: Math.max(-0.6, Math.min(0.6, Math.atan(slope))), mouth: k > 0.4, look: 1 });
}
