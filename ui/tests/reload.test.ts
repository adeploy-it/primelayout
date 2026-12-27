import assert from 'node:assert/strict';
import { test } from 'node:test';

import { newer } from '../src/app/reload.ts';

test('a newer page is one that stays the same twice', async () => {
  // The same page, a build half way, the server away, a build under way, then done.
  const seen = ['a', 'a', '', 'b', '', 'c', 'd', 'd', 'e'];
  await newer('a', async () => seen.shift()!, 0);
  assert.deepEqual(seen, ['e']);
});
