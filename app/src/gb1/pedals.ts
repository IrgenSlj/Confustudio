/** The pedals' printed faces: which print each effect wears, its kind for the
 * picker, and the prints themselves (inline SVG, so ink 1 can take a track's
 * colour). Each face is 50–120 KB, so it loads when a pedal first shows. */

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

const faces = import.meta.glob<string>(['./design/pedals/*.svg', '!./design/pedals/*-mini.svg'], { query: '?raw', import: 'default' });
const minis = import.meta.glob<string>('./design/pedals/*-mini.svg', { eager: true, query: '?url', import: 'default' });

/** The picker card's art (a URL), or undefined for a pedal without a print. */
export function miniOf(module: string): string | undefined {
  const print = PRINTS[module];
  return print ? minis[`./design/pedals/${print}-mini.svg`] : undefined;
}

const loaded = new Map<string, Promise<string>>();
/** The face print's SVG markup ('' when the pedal has none). */
export function faceOf(module: string): Promise<string> {
  const print = PRINTS[module];
  const load = print ? faces[`./design/pedals/${print}.svg`] : undefined;
  if (!load) return Promise.resolve('');
  let face = loaded.get(print!);
  if (!face) {
    face = load();
    loaded.set(print!, face);
  }
  return face;
}

/** A patch cord from the upper pedal's out jack (right edge, `from` px above
 * the gap) down to the lower pedal's in jack (left edge, `to` px below it),
 * sagging across the gap. `width` is the board's; `side` the margin the cord
 * loops through. */
export function cordPath(width: number, side: number, from: number, gap: number, to: number): string {
  // The plugs stick out about 16 px past each pedal edge.
  const right = width - side + 16;
  const left = side - 16;
  const mid = from + gap / 2;
  const end = from + gap + to;
  return `M${right} 0C${right + 6} 6 ${right + 6} ${mid - 12} ${width - side - 12} ${mid}`
    + `C${width * 0.7} ${mid + 8} ${width * 0.3} ${mid - 6} ${side + 12} ${mid + 2}`
    + `C${left - 6} ${mid + 8} ${left - 6} ${end - 6} ${left} ${end}`;
}
