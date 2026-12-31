// The faces' pictures (`prints/`), each fetched when a face first shows it
// and let go when the app says so. The browser decodes them off the page's
// own thread; until one is here its face shows its plain colour.

/** How often a picture that did not come is asked for again, and how long
 * after, in milliseconds, longer each time. */
const TRIES = 4;
const WAIT = 1500;

async function picture(name) {
  const answer = await fetch(`prints/${name}.webp`);
  if (!answer.ok) throw new Error(`${name}: ${answer.status}`);
  return createImageBitmap(await answer.blob(), { premultiplyAlpha: 'premultiply', colorSpaceConversion: 'none' });
}

/** Keeps `painter` in the pictures the app asked for by id, and calls
 * `ready` as each arrives. */
export class Prints {
  constructor(painter, ready, load = picture, wait = WAIT) {
    Object.assign(this, { painter, ready, load, wait, names: new Map() });
  }

  async ask(id, name) {
    this.names.set(id, name);
    for (let tried = 1; this.names.has(id); tried++) {
      try {
        const bitmap = await this.load(name);
        if (this.names.has(id)) {
          this.painter.setPicture(id, bitmap);
          this.ready();
        }
        bitmap.close?.();
        return;
      } catch {
        if (tried === TRIES) return;
        await new Promise((then) => setTimeout(then, tried * this.wait));
      }
    }
  }

  free(id) {
    this.names.delete(id);
  }

  /** Asks for all of them again: the GPU lost them. */
  again() {
    for (const [id, name] of this.names) this.ask(id, name);
  }
}
