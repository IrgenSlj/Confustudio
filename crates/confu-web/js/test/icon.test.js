// What a phone reads when the page is added to its Home Screen: the manifest
// and the icons, as the built site serves them.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { served } from './site.js';

/** The width and height a PNG says it has. */
const size = (png) => {
  assert.equal(png.toString('latin1', 1, 4), 'PNG');
  return [png.readUInt32BE(16), png.readUInt32BE(20)];
};
/** Where the page's link of this kind leads. */
const link = (page, rel) => page.match(new RegExp(`<link rel="${rel}"[^>]* href="([^"]+)"`))?.[1];

test('studio.home-screen: the page opens from its own icon with no browser bars', () => {
  const page = served('index.html').toString('utf8');
  const manifest = JSON.parse(served(link(page, 'manifest')));
  assert.equal(manifest.display, 'standalone');
  assert.equal(manifest.short_name, 'CONFUstudio');
  // Beside the page, so that it holds wherever the site serves it.
  assert.deepEqual([manifest.start_url, manifest.scope], ['./', './']);
  for (const { src, sizes } of manifest.icons) assert.equal(size(served(src)).join('x'), sizes, src);
  const least = (purpose) => manifest.icons.filter((i) => i.purpose === purpose).map((i) => parseInt(i.sizes));
  assert.deepEqual(least(undefined), [192, 512]);
  assert.deepEqual(least('maskable'), [512], 'one a phone may cut round');
  assert.deepEqual(size(served(link(page, 'apple-touch-icon'))), [180, 180]);
  assert.deepEqual(size(served(link(page, 'icon'))), [32, 32]);
});
