import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import { PrimeLayoutClient, PrimeLayoutError } from '../dist/index.js';

const api = process.env.PRIMELAYOUT_TEST_API;
const stub = process.env.PRIMELAYOUT_TEST_STUB;
const template = readFileSync(new URL('../../../examples/first.plyt', import.meta.url), 'utf8');
const data = { number: '7/2026', lines: [{ desc: 'Perché no', qty: 2, amount: 80 }] };

const at = (name, options = {}) => new PrimeLayoutClient({ url: `${stub}/${name}`, ...options });
const echo = async (...more) => JSON.parse(await at('echo').renderHtml('T', ...more));

/** The PrimeLayoutError a call ends with. */
async function failure(call) {
  const e = await call.then(() => assert.fail('it went well'), (e) => e);
  assert.ok(e instanceof PrimeLayoutError, String(e));
  return e;
}

test('a PDF from the real API', async () => {
  const pdf = await new PrimeLayoutClient({ url: api }).renderPdf(template, data);
  assert.ok(pdf instanceof Uint8Array);
  assert.equal(new TextDecoder().decode(pdf.subarray(0, 5)), '%PDF-');
});

test('HTML from the real API, accents and all', async () => {
  const html = await new PrimeLayoutClient({ url: `${api}/` }).renderHtml(template, data);
  assert.match(html, /^<!doctype html>/i);
  assert.match(html, /Perché no/);
});

test('a mistake in the template comes with its line', async () => {
  const broken = template.replace('size: 18pt', 'size: huge');
  const e = await failure(new PrimeLayoutClient({ url: api }).renderPdf(broken, data));
  assert.equal(e.status, 422);
  assert.equal(e.stage, 'template');
  assert.equal(e.line, 13);
  assert.match(e.message, /^line 13: ./);
});

test('strict lists what a reader would see broken', async () => {
  const call = new PrimeLayoutClient({ url: api }).renderPdf(template, { ...data, number: '漢' }, { strict: true });
  const e = await failure(call);
  assert.equal(e.stage, 'check');
  assert.equal(e.issues[0].page, null);
  assert.match(e.issues[0].message, /no glyph/);
});

test('everything asked for is sent', async () => {
  const { body } = await echo({ a: 1 }, { params: { year: 2026 }, strict: true });
  assert.deepEqual(body, { template: 'T', data: { a: 1 }, params: { year: 2026 }, format: 'html', strict: true });
  const pdf = await at('echo').renderPdf('T', { a: 1 });
  assert.deepEqual(JSON.parse(new TextDecoder().decode(pdf)).body, { template: 'T', data: { a: 1 }, format: 'pdf' });
});

test('on a server it says who it is', async () => {
  const { version } = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8'));
  assert.equal((await echo()).headers['user-agent'], `primelayout-client-js/${version}`);
});

test('errors carry what the service says', async () => {
  const busy = await failure(at('busy').renderPdf('T'));
  assert.deepEqual([busy.status, busy.stage, busy.message, busy.retryAfter], [429, 'limits', 'slow down', 7]);
});

test('an answer that is not from the service is an error too', async () => {
  const gateway = await failure(at('gateway').renderPdf('T'));
  assert.deepEqual([gateway.status, gateway.stage], [502, 'connection']);
  const website = await failure(at('website').renderPdf('T'));
  assert.deepEqual([website.status, website.stage], [200, 'connection']);
});

test('no answer: nobody there, or too slow', async () => {
  const nobody = await failure(new PrimeLayoutClient({ url: 'http://127.0.0.1:1' }).renderPdf('T'));
  assert.deepEqual([nobody.status, nobody.stage], [undefined, 'connection']);
  assert.ok(nobody.cause);
  const slow = await failure(at('slow', { timeout: 0.2 }).renderPdf('T'));
  assert.equal(slow.stage, 'connection');
  assert.match(slow.message, /0\.2 seconds/);
});

test('the caller can give up', async () => {
  const signal = AbortSignal.timeout(50);
  await assert.rejects(at('slow').renderPdf('T', {}, { signal }), { name: 'TimeoutError' });
});
