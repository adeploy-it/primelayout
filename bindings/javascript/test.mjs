import assert from 'node:assert/strict';
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { renderHtml, renderPdf, ReportError } from 'primelayout';

const [root, at] = process.argv.slice(2);
const read = (path) => readFileSync(join(root, path), 'utf8');

const examples = 'ui/site/examples';
for (const file of readdirSync(join(root, examples)).filter((f) => f.endsWith('.plyt'))) {
  const name = file.slice(0, -5);
  const template = read(`${examples}/${file}`);
  const data = JSON.parse(read(`${examples}/${name}.json`));
  writeFileSync(join(at, 'reports', `${name}.pdf`), await renderPdf(template, data));
  writeFileSync(join(at, 'reports', `${name}.html`), await renderHtml(template, data));
}

const first = read('examples/first.plyt');
const head = (pdf) => new TextDecoder().decode(pdf.subarray(0, 5));
const data = { number: 'è/€/😀', lines: [] };
assert.equal(head(await renderPdf(first, data)), '%PDF-');
assert.match(await renderHtml(first, data), /è\/€/);

const refused = (promise, stage, more = {}) => assert.rejects(promise, (e) => {
  assert(e instanceof ReportError, e);
  assert.equal(e.stage, stage);
  for (const [k, v] of Object.entries(more)) assert.deepEqual(e[k], v);
  return true;
});
await refused(renderPdf('#primelayout 0.2\n\n@nonsense\n'), 'template', { line: 3 });
await refused(renderPdf(first, data, { params: { nobody: 1 } }), 'params');
await refused(renderPdf(first, data, { fonts: [new Uint8Array(9)] }), 'fonts');
await assert.rejects(renderPdf(first, data, { strict: true }), (e) => e.stage === 'check' && e.issues[0].message.includes('no glyph'));
await assert.rejects(renderPdf(first, data, { fonts: ['Inter.otf'] }), TypeError);

const inter = readFileSync(join(root, 'ui/site/fonts/Inter-Regular.otf'));
assert.deepEqual(await renderPdf(first, data, { fonts: [inter] }), await renderPdf(first, data));

const many = await Promise.all(Array.from({ length: 8 }, () => renderPdf(first, data)));
assert(many.every((pdf) => Buffer.compare(pdf, many[0]) === 0));
