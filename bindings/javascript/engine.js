// What Node and a web page have in common. The bytes are described in
// crates/primelayout-engine/src/lib.rs.

export class ReportError extends Error {
  constructor({ stage, message, line, issues }) {
    super(line ? `line ${line}: ${message}` : message);
    this.name = 'ReportError';
    this.stage = stage;
    this.line = line;
    this.issues = issues ?? [];
  }
}

/** `open` answers with the compiled module. */
export function engine(open) {
  let module;

  async function load(source) {
    module = Promise.resolve(source).then((s) => {
      if (s instanceof WebAssembly.Module) return s;
      if (typeof Response !== 'undefined' && s instanceof Response) return WebAssembly.compileStreaming(s);
      return WebAssembly.compile(s);
    });
    // After a failure the next report tries again.
    module.catch(() => { module = undefined; });
    await module;
  }

  async function render(format, template, data = {}, { params, strict, fonts = [] } = {}) {
    const request = new TextEncoder().encode(JSON.stringify({ template, data, params, strict, format }));
    const parts = [request, ...fonts.map(bytes)];
    if (!module) await load(open());

    // An instance for each report: its memory goes with it, and one that
    // broke is not used again.
    const { exports: wasm } = await WebAssembly.instantiate(await module, {});
    const length = parts.reduce((sum, p) => sum + 4 + p.length, 0);
    const message = wasm.primelayout_alloc(length);
    const view = new DataView(wasm.memory.buffer);
    let at = message;
    for (const part of parts) {
      view.setUint32(at, part.length, true);
      new Uint8Array(wasm.memory.buffer, at + 4, part.length).set(part);
      at += 4 + part.length;
    }
    const size = wasm.primelayout_alloc(4);
    let answer;
    try {
      answer = wasm.primelayout_call(message, length, size) >>> 0;
    } catch (cause) {
      const error = new ReportError({ stage: 'internal', message: `a defect of PrimeLayout: ${cause.message}` });
      error.cause = cause;
      throw error;
    }
    // The memory may have grown, and moved, meanwhile.
    const answered = new DataView(wasm.memory.buffer).getUint32(size >>> 0, true);
    const kind = new Uint8Array(wasm.memory.buffer)[answer];
    const body = new Uint8Array(wasm.memory.buffer, answer + 1, answered - 1).slice();
    if (kind === 0x45) throw new ReportError(JSON.parse(new TextDecoder().decode(body)).error);
    return body;
  }

  return {
    load,
    renderPdf: (template, data, options) => render('pdf', template, data, options),
    renderHtml: async (template, data, options) =>
      new TextDecoder().decode(await render('html', template, data, options)),
  };
}

function bytes(font) {
  if (font instanceof ArrayBuffer) return new Uint8Array(font);
  if (ArrayBuffer.isView(font)) return new Uint8Array(font.buffer, font.byteOffset, font.byteLength);
  throw new TypeError('a font is the bytes of its file');
}
