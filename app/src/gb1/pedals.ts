/** The pedals' printed faces: which print each effect wears and its kind for
 * the picker. Prints keep their own inks on every track (the track colour is
 * on the knobs, the screen light and the LED), so they load as images: the
 * browser fetches each 5–120 KB face once, when a pedal first shows. */

/** Effect module → print name (`design/pedals/<print>.svg`). */
export const PRINTS: Record<string, string> = {
  'confu.compressor': 'partizan',
  'confu.ducker': 'ronaldduck',
  'confu.eq': 'fabulous-eq',
  'confu.overdrive': 'baddog',
  'confu.distortion': 'batcat',
  'confu.echo': 'marsecho',
  'confu.limiter': 'firefighter',
  'confu.delay': 'delay',
  'confu.reverb': 'reverb',
  'confu.punch': 'punch',
};

/** The picker's order: tone shaping first, then space, colour, the
 * performance and dynamics tools; effects not listed follow by name. */
export const ORDER = ['confu.eq', 'confu.compressor', 'confu.delay', 'confu.reverb', 'confu.echo', 'confu.punch', 'confu.overdrive', 'confu.distortion', 'confu.ducker', 'confu.limiter'];

/** Sort rank of an effect module in the picker. */
export function rankOf(module: string): number {
  const i = ORDER.indexOf(module);
  return i < 0 ? ORDER.length : i;
}

/** What each pedal does, under its name in the picker. */
export const KINDS: Record<string, string> = {
  'confu.compressor': 'Compressor',
  'confu.ducker': 'Ducker',
  'confu.eq': 'Eight-band EQ',
  'confu.overdrive': 'Overdrive',
  'confu.distortion': 'Distortion',
  'confu.echo': 'Tape echo',
  'confu.limiter': 'Limiter',
  'confu.delay': 'House delay',
  'confu.reverb': 'House reverb',
  'confu.punch': 'Performance FX',
};

/** Where each pedal's knobs sit. `knobs` run in a row under the print, or
 * stacked down its right side; `foot` is the knob beside the footswitch
 * (the blend knob when it is the mix); `hero` is one big knob placed on the
 * print itself, at a point in print units (240 × 360). Ids are params. */
export interface PedalLayout {
  knobs: string[];
  stack?: boolean;
  foot?: string;
  hero?: { id: string; at: [number, number] };
}

const LAYOUTS: Record<string, PedalLayout> = {
  'confu.compressor': { knobs: ['suppress', 'output', 'regime'], foot: 'mix' },
  'confu.ducker': { knobs: ['depth', 'rate', 'shape'], foot: 'mix' },
  // The band knobs follow the selected band (see `eqKnobs`).
  'confu.eq': { knobs: [], stack: true, foot: 'output' },
  'confu.overdrive': { knobs: ['drive', 'tone', 'level'] },
  'confu.distortion': { knobs: ['dist', 'tone', 'level'] },
  // Intensity is the knob a dub engineer rides: it sits on the cockpit.
  'confu.echo': { knobs: ['time', 'wear'], foot: 'echo', hero: { id: 'intensity', at: [120, 150] } },
  'confu.delay': { knobs: ['time', 'feedback', 'tone'], foot: 'mix' },
  'confu.reverb': { knobs: ['size', 'decay', 'damping'], foot: 'mix' },
  'confu.punch': { knobs: [], foot: 'tape_time', hero: { id: 'repeat_div', at: [120, 120] } },
};

/** A pedal's layout; an effect without one shows its first four controls. */
export function layoutOf(module: string, controls: readonly string[]): PedalLayout {
  return LAYOUTS[module] ?? { knobs: controls.slice(0, 4) };
}

/** The params that wear the blend knob (dry/wet). */
export const BLENDS = new Set(['mix', 'echo']);
/** Pedals with a tail, whose bypass can let it ring out (mirrors confu-doc's `has_trails`). */
export const TRAILS = new Set(['confu.delay', 'confu.reverb', 'confu.echo']);

/** Where each print's subject is, across (0 left, 1 right): when the face is
 * taller than the print, the sides crop around it. */
const FOCUS: Record<string, number> = { ronaldduck: 0.85, 'fabulous-eq': 0.6, batcat: 0.3 };
export function focusOf(module: string): number {
  return FOCUS[PRINTS[module] ?? ''] ?? 0.5;
}

/** Prints whose top is dark: their title prints light. */
export const DARK_PRINTS = new Set(['batcat', 'fabulous-eq', 'marsecho']);

/** Keeps the print's box (the `cover`ed print in the art frame `node`) in
 * CSS variables on the face, so a knob can sit on a point of the print:
 * `--cf-art-s` px per print unit and `--cf-art-x` its left edge. */
export function printBox(focus: number) {
  return (node: HTMLElement) => {
    const face = node.parentElement!;
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const { width, height } = entry.contentRect;
      const scale = Math.max(width / 240, height / 360);
      face.style.setProperty('--cf-art-s', `${scale}px`);
      face.style.setProperty('--cf-art-x', `${(width - 240 * scale) * focus}px`);
    });
    observer.observe(node);
    return () => {
      observer.disconnect();
      face.style.removeProperty('--cf-art-s');
      face.style.removeProperty('--cf-art-x');
    };
  };
}

const faces = import.meta.glob<string>(['./design/pedals/*.svg', '!./design/pedals/*-mini.svg'], { eager: true, query: '?url', import: 'default' });
const minis = import.meta.glob<string>('./design/pedals/*-mini.svg', { eager: true, query: '?url', import: 'default' });

/** The face print's URL, or undefined for a pedal without one. */
export function faceOf(module: string): string | undefined {
  const print = PRINTS[module];
  return print ? faces[`./design/pedals/${print}.svg`] : undefined;
}

/** The picker card's art (a URL), or undefined for a pedal without a print. */
export function miniOf(module: string): string | undefined {
  const print = PRINTS[module];
  return print ? minis[`./design/pedals/${print}-mini.svg`] : undefined;
}

/** A patch cord down the board's right side, from the upper jack (`from`
 * px above the gap) to the lower one (`to` px below it), looping out into
 * the margin. `edge` is the pedals' right edge across the board. */
export function cordPath(edge: number, from: number, gap: number, to: number): string {
  // The plugs stick out about 14 px past the pedal edge.
  const x = edge + 14;
  const end = from + gap + to;
  const out = Math.min(26, 10 + end / 10);
  return `M${x} 0C${x + out} ${end * 0.12} ${x + out} ${end * 0.88} ${x} ${end}`;
}
