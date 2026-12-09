import { descriptor } from '../params';
import { FACES, type FaceCell, type FaceControl } from './faces';
import { ORDER, layoutOf } from './pedals';
import { knobKey } from './knob-library';

/** A device whose knobs can wear library caps: the box itself, each synth
 * face and each pedal. `knobs` are its turning controls, keyed as the
 * library stores them. */
export interface KnobDevice { id: string; name: string; knobs: { key: string; label: string }[] }

const TURNING = new Set(['knob', 'hero', 'trim', 'selector']);

function faceKnobs(module: string): KnobDevice['knobs'] {
  const params = descriptor(module).params;
  const cells = FACES[module]!.sections.flatMap((section) => section.rows.flat()).flatMap((cell: FaceCell) =>
    Array.isArray(cell) ? cell : 'id' in cell ? [cell] : []) as FaceControl[];
  return cells.filter((cell) => TURNING.has(cell.kind))
    .map((cell) => ({ key: cell.id, label: cell.legend ?? params.find((p) => p.id === cell.id)?.name ?? cell.id }));
}

function pedalKnobs(module: string): KnobDevice['knobs'] {
  const definition = descriptor(module);
  const layout = layoutOf(module, definition.block.controls);
  const ids = [...(layout.hero ? [layout.hero.id] : []), ...layout.knobs, ...(layout.foot ? [layout.foot] : [])];
  return [...new Set(ids.map(knobKey))].map((key) => {
    const name = definition.params.find((p) => knobKey(p.id) === key)?.name ?? key;
    return { key, label: module === 'confu.eq' ? name.replace(/\s*\d+$/, '') : name };
  });
}

/** The box, then the synths, then the pedals in the picker's order. */
export function knobDevices(studioLabels: string[]): KnobDevice[] {
  return [
    { id: 'studio', name: 'ConfuStudio', knobs: studioLabels.map((label, i) => ({ key: String(i), label })) },
    ...Object.keys(FACES).map((module) => ({ id: module, name: descriptor(module).name, knobs: faceKnobs(module) })),
    ...[...ORDER, 'confu.limiter'].map((module) => ({ id: module, name: descriptor(module).name, knobs: pedalKnobs(module) })),
  ].filter((device) => device.knobs.length);
}
