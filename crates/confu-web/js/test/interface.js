// The interface module over a stand-in painter, which logs what WebGL2
// would draw.

import { Interface, Module } from '../ui.js';
import { IN } from '../wire.js';
import { input, served } from './site.js';

const song = input('song.json').toString('utf8');
const interfaceModule = new WebAssembly.Module(served('confu_app.wasm'));
// Frames run when a test asks, not on a display's.
globalThis.requestAnimationFrame = () => 1;
globalThis.cancelAnimationFrame = () => {};

export class Painter {
  constructor() {
    this.log = [];
  }

  setTexture(v, at) {
    this.log.push(['set', v.getUint32(at, true), v.getUint32(at + 20, true) === 1]);
  }

  freeTexture(id) {
    this.log.push(['free', id]);
  }

  geometry(kind, v, at, len) {
    this.log.push([kind, len]);
  }

  paint(ppp) {
    this.log.push(['paint', ppp]);
  }
}

/** The interface with `project` open, 800 by 600 at two pixels a point. */
export function open(canvas = { style: {} }, project = song, songMode = false) {
  const module = new Module(new WebAssembly.Instance(interfaceModule, {}).exports, project, songMode);
  const ui = new Interface(canvas, module, new Painter());
  ui.records.push(IN.RESIZE, 12, (v, at) => {
    v.setFloat32(at, 800, true);
    v.setFloat32(at + 4, 600, true);
    v.setFloat32(at + 8, 2, true);
  });
  return ui;
}
