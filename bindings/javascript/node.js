import { readFile } from 'node:fs/promises';
import { engine } from './engine.js';

export { ReportError } from './engine.js';
export const { load, renderPdf, renderHtml } =
  engine(() => readFile(new URL('./primelayout.wasm', import.meta.url)));
