// The site `cargo xtask web test` built, and what it made for the tests alone.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export const site = process.env.CONFU_SITE;
const inputs = process.env.CONFU_INPUTS;
assert.ok(site && inputs, 'run through `cargo xtask web test`');

/** A file the site serves. */
export const served = (name) => readFileSync(join(site, name));
/** One of the songs, patches and native renders beside it, which no visitor
 * downloads. */
export const input = (name) => readFileSync(join(inputs, name));
/** The worklet, as `addModule` takes it. */
export const worklet = join(site, 'worklet.js');
