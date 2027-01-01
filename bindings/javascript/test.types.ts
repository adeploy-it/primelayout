// Only compiled: what the types promise.
import { load, renderHtml, renderPdf, ReportError } from 'primelayout';
import { readFile, writeFile } from 'node:fs/promises';

const font = await readFile('font.otf');
const pdf: Uint8Array = await renderPdf('', { lines: [] }, { params: { year: 2026 }, strict: true, fonts: [font] });
await writeFile('report.pdf', pdf);
new Blob([await renderPdf('')]);
const html: string = await renderHtml('');
await load(fetch('primelayout.wasm'));
try {
  await renderPdf(html);
} catch (e) {
  if (e instanceof ReportError) console.log(e.stage, e.line?.toFixed(), e.issues[0]?.page?.toFixed());
}
// @ts-expect-error a template is a text
renderPdf(1);
