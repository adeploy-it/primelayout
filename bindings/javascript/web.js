import { engine } from './engine.js';

export { ReportError } from './engine.js';
// Written this way, bundlers find the file and bring it along.
export const { load, renderPdf, renderHtml } = engine(async () => {
  const answer = await fetch(new URL('./primelayout.wasm', import.meta.url));
  if (!answer.ok) throw new Error(`primelayout.wasm: HTTP ${answer.status}`);
  // Not every server says it is WebAssembly, which compiling as it arrives needs.
  return answer.arrayBuffer();
});
