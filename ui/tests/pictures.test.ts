import assert from 'node:assert/strict';
import { test } from 'node:test';

import { turned } from '../src/app/pictures.ts';

/** The start of a JPEG whose Exif note has one entry: the orientation. */
function jpeg(orientation: number, little: boolean): Uint8Array {
  const n16 = (n: number) => (little ? [n & 255, n >> 8] : [n >> 8, n & 255]);
  const n32 = (n: number) => (little ? [n, 0, 0, 0] : [0, 0, 0, n]);
  const tiff = [
    ...(little ? [0x49, 0x49] : [0x4d, 0x4d]), ...n16(42), ...n32(8),
    ...n16(1), ...n16(0x0112), ...n16(3), ...n32(1), ...n16(orientation), 0, 0, ...n32(0),
  ];
  const app0 = [0xff, 0xe0, 0, 4, 1, 2];
  const exif = [0xff, 0xe1, 0, tiff.length + 8, 0x45, 0x78, 0x69, 0x66, 0, 0, ...tiff];
  return Uint8Array.from([0xff, 0xd8, ...app0, ...exif, 0xff, 0xda, 0, 2]);
}

test('a photo taken sideways says so', () => {
  for (const little of [true, false]) {
    assert.equal(turned(jpeg(6, little)), true);
    assert.equal(turned(jpeg(1, little)), false);
  }
});

test('a damaged photo is no reason to stop', () => {
  const whole = jpeg(6, true);
  for (let n = 0; n < whole.length; n++) assert.doesNotThrow(() => turned(whole.slice(0, n)));
  assert.equal(turned(Uint8Array.from([0xff, 0xd8, 0xff, 0xda, 0, 2])), false);
});
