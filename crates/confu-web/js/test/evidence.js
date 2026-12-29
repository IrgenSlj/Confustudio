// What the browser journeys (browser.js) leave behind: a line for each, and
// of the first that fails the page as it was when it went wrong.

import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

/** The actions a failure tells of, the newest. */
const TOLD = 100;

export class Journeys {
  results = [];
  /** What was done to the page and waited for: when, what, and its fault. */
  timeline = [];
  /** The page they drive: `shot` is its picture, `audio` how it sounds. */
  page = undefined;
  /** How long a page may take to give either. */
  patience = 5000;
  /** The first failed action of the journey that runs, as the page was. */
  #fault = undefined;
  #folder;
  #kept = false;
  #now;
  #began;

  /** Each result counts for `row` unless its name starts with its own. A
   * failure is kept in a new folder in `folder`; `now` tells the time in
   * milliseconds, and `say` prints a line. */
  constructor(row, folder, now, say = console.log) {
    this.row = row;
    this.say = say;
    this.#now = now;
    this.#began = now();
    // Named by its time, so no later run writes over it.
    this.#folder = join(folder, `${new Date(this.#began).toISOString().replaceAll(/[:.]/g, '-')}-${row}`);
  }

  /** The page did or waited for `what`, in vain if there is an `error`. */
  async did(what, error) {
    this.timeline.push({ ms: this.#now() - this.#began, what, ...(error && { error: error.message }) });
    if (error && !this.#kept) this.#fault ??= await this.#look(what, error);
  }

  /** Runs the journey `name`; whether it passed. */
  async run(name, work) {
    const began = this.#now();
    this.#fault = undefined;
    try {
      const note = await work();
      const ms = this.#now() - began;
      this.#add(name, 'pass', { ms, note });
      this.say(`ok - ${this.row}: ${name} (${ms} ms)${note ? `: ${note}` : ''}`);
      return true;
    } catch (error) {
      await this.fail(name, error, this.#now() - began);
      return false;
    }
  }

  /** The journey `name` failed with `error`. */
  async fail(name, error, ms = 0) {
    this.#add(name, 'fail', { ms, note: error.message });
    this.say(`not ok - ${this.row}: ${name}: ${error.message}`);
    if (this.#kept) return;
    // A fault outside a wait came with the last action.
    const { png, ...fault } = this.#fault ?? (await this.#look(this.timeline.at(-1)?.what, error));
    this.#kept = true;
    this.#write('first-failure.json', JSON.stringify({ journey: name, ...fault, ended: error.message }, null, 2));
    if (png) this.#write('first-failure.png', png);
    this.say(`# what it left: ${this.#folder}`);
  }

  /** The journey `name` cannot run here. */
  skip(name, why) {
    this.#add(name, 'skip', { note: why });
    this.say(`ok - ${this.row}: ${name} # SKIP ${why}`);
  }

  /** Sums up; how many failed. */
  finish() {
    const count = (result) => this.results.filter((r) => r.result === result).length;
    const [pass, fail, skip] = ['pass', 'fail', 'skip'].map(count);
    if (this.#kept) this.#write('results.json', JSON.stringify(this.results, null, 2));
    this.say(`${pass} of ${pass + fail} journeys pass${skip ? `, ${skip} skipped` : ''}`);
    return fail;
  }

  #add(name, result, more) {
    const row = /^([a-z][\w-]*\.[\w.-]+): /i.exec(name)?.[1] ?? this.row;
    this.results.push({ row, name, result, ...more });
  }

  /** The page now, after `action` failed with `error`. A page that gives no
   * picture or no answer says why in its place. */
  async #look(action, error) {
    const timeline = this.timeline.slice(-TOLD);
    const [shot, audio] = await Promise.all(['shot', 'audio'].map((ask) => this.#ask(ask)));
    return {
      action,
      error: error.message,
      audio: audio.got ?? audio.why,
      picture: shot.why ?? 'first-failure.png',
      timeline,
      png: shot.got,
    };
  }

  async #ask(what) {
    let timer;
    const late = new Promise((_, fail) => {
      timer = setTimeout(() => fail(new Error(`not within ${this.patience} ms`)), this.patience);
    });
    try {
      if (!this.page) throw new Error('no page is open');
      return { got: await Promise.race([this.page[what](), late]) };
    } catch (error) {
      return { why: error.message };
    } finally {
      clearTimeout(timer);
    }
  }

  #write(name, bytes) {
    mkdirSync(this.#folder, { recursive: true });
    writeFileSync(join(this.#folder, name), bytes);
  }
}
