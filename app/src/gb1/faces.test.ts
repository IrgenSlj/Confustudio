import { describe, expect, it } from 'vitest';
import { descriptor } from '../params';
import { FACES, phoneRows, type FaceCell, type FaceControl } from './faces';

function controls(rows: FaceCell[][]): FaceControl[] {
  return rows.flat().flatMap((cell) => Array.isArray(cell) ? cell : cell && 'id' in cell ? [cell] : []);
}

describe('synth face layouts', () => {
  for (const [module, face] of Object.entries(FACES)) {
    it(`${module} exposes every descriptor control on desktop and phone`, () => {
      const design = descriptor(module);
      const pages = design.block.pages;
      expect(face.sections.map((section) => section.name)).toEqual(pages.map((page) => page.name));
      expect(face.spreads.flatMap((spread) => spread.sections)).toEqual(pages.map((page) => page.name));
      for (const [index, section] of face.sections.entries()) {
        for (const rows of [section.rows, phoneRows(section)]) {
          const widgets = controls(rows);
          expect(widgets.map((widget) => widget.id).sort()).toEqual([...pages[index]!.params].sort());
          for (const widget of widgets) {
            const param = design.params.find((param) => param.id === widget.id)!;
            if (widget.legend) expect(param.name.toUpperCase()).toContain(widget.legend);
            if (widget.kind === 'selector' || widget.kind === 'switch') expect(param.labels.length).toBeGreaterThan(1);
            if (widget.kind === 'lamp') expect(param.labels).toEqual(['Off', 'On']);
          }
        }
      }
    });
  }
});
