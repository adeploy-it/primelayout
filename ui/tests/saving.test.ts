import assert from 'node:assert/strict';
import { test } from 'node:test';

import { place } from '../src/app/saving.ts';

const PDF = { name: 'fattura.pdf', mime: 'application/pdf' };
const refusal = (name: string) => async () => {
  throw new DOMException('', name);
};

function chosen(size: number) {
  const done: unknown[] = [];
  const handle = {
    name: 'altro.pdf',
    getFile: async () => new Blob(['x'.repeat(size)]),
    remove: async () => void done.push('removed'),
    createWritable: async () => ({ write: async (b: Blob) => void done.push(await b.text()), close: async () => void done.push('closed') }),
  };
  return { done, handle };
}

test('the file goes where the person said, under the name they gave', async () => {
  const { done, handle } = chosen(0);
  let asked: any;
  const to = await place(PDF, async (options) => ((asked = options), handle));
  assert.equal(asked.suggestedName, 'fattura.pdf');
  assert.deepEqual(asked.types[0].accept, { 'application/pdf': ['.pdf'] });
  assert.equal(await to!.write(new Blob(['pages'])), 'altro.pdf');
  assert.deepEqual(done, ['pages', 'closed']);
});

test('closing the window saves nothing', async () => {
  assert.equal(await place(PDF, refusal('AbortError')), null);
});

test('a browser with no such window, or that refuses it, downloads', async () => {
  for (const ask of [undefined, refusal('SecurityError')]) {
    const got: string[] = [];
    const to = await place(PDF, ask, (_, name) => got.push(name));
    assert.equal(await to!.write(new Blob([])), 'fattura.pdf');
    assert.deepEqual(got, ['fattura.pdf']);
  }
});

test('when there is nothing to write, only the empty file just made goes', async () => {
  for (const [size, left] of [[0, ['removed']], [3, []]] as const) {
    const { done, handle } = chosen(size);
    await (await place(PDF, async () => handle))!.leave();
    assert.deepEqual(done, left);
  }
});
