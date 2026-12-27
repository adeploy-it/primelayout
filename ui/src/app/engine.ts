// The two ways to reach the engine: over HTTP when the studio serves the
// page, as WebAssembly in the page when it is a static site.

import type { Model } from './types';

export interface Failure {
  ok: false;
  stage?: string;
  error: string;
  line?: number;
  band?: number | null;
  item?: number | null;
  /** The data set to blame. */
  set?: number | null;
  /** The subreport all these are in, when they are not the report's. */
  report?: string | null;
}

export type Answer<T> = ({ ok: true } & T) | Failure;

export interface Face {
  id: string;
  family: string;
  style: string;
  key: string;
}

export interface Rendered {
  template: string;
  pages: number;
  first: number;
  svgs: string[];
  fonts: Face[];
  issues: { page: number; message: string }[];
  samples: string[][][];
  /** Where each group starts, in order. */
  marks: Mark[];
  /** What the subreport being worked on is given: its document, unless it is the report's. */
  inside: { data: unknown; params: Record<string, unknown> | null } | null;
}

export interface Mark {
  level: number;
  label: string;
  page: number;
  y: number;
}

export interface Session {
  template: string;
  data: string;
  path: string;
  dataPath: string;
  writable: boolean;
}

export interface Folder {
  dir: string;
  parent: string | null;
  separator: string;
  folders: { name: string; path: string }[];
  files: { name: string; path: string }[];
}

export interface Report {
  model?: Model;
  template?: string;
  data?: string;
  params?: Record<string, string>;
}

export abstract class Engine {
  /** Whether files are the browser's to pick and download. */
  abstract readonly web: boolean;
  abstract call<T>(op: string, body: Report & Record<string, unknown>): Promise<Answer<T>>;
  abstract export(report: Report, format: 'pdf' | 'html'): Promise<Blob | Failure>;
  abstract font(face: Face): Promise<ArrayBuffer>;
  /** What to open first. */
  abstract start(): Promise<Answer<Session>>;
}

const lost = (e: unknown): Failure => ({
  ok: false,
  stage: 'connection',
  error: e instanceof Error ? e.message : String(e),
});

export class StudioEngine extends Engine {
  readonly web = false;

  private async post(path: string, body: unknown): Promise<Response> {
    const r = await fetch(path, { method: 'POST', body: JSON.stringify(body) });
    if (!r.ok) throw new Error(await r.text());
    return r;
  }

  async ask<T>(path: string, body: unknown): Promise<Answer<T>> {
    try {
      return await (await this.post(path, body)).json();
    } catch (e) {
      return lost(e);
    }
  }

  call<T>(op: string, body: Report & Record<string, unknown>) {
    return this.ask<T>(`/api/call/${op}`, body);
  }

  async export(report: Report, format: 'pdf' | 'html') {
    try {
      const r = await this.post('/api/call/export', { ...report, format });
      const json = r.headers.get('content-type')?.startsWith('application/json');
      return json ? ((await r.json()) as Failure) : await r.blob();
    } catch (e) {
      return lost(e);
    }
  }

  async font(face: Face) {
    return (await fetch(`/api/font/${encodeURIComponent(face.id)}?${face.key}`)).arrayBuffer();
  }

  async start(): Promise<Answer<Session>> {
    try {
      return await (await fetch('/api/session')).json();
    } catch (e) {
      return lost(e);
    }
  }
}

/** What `crates/primelayout-wasm` exports. */
interface Exports {
  memory: WebAssembly.Memory;
  alloc(len: number): number;
  put_font(style: number, ptr: number, len: number): void;
  call(opLen: number, ptr: number, len: number): number;
  font(ptr: number, len: number): number;
}

const FACES = ['Regular', 'Bold', 'Italic', 'BoldItalic'];
const MIME = ['application/json', 'application/pdf', 'text/html;charset=utf-8'];

export class WebEngine extends Engine {
  readonly web = true;
  private readonly wasm = this.load();

  private async load(): Promise<Exports> {
    const get = async (url: string) => {
      const r = await fetch(url);
      if (!r.ok) throw new Error(`${url}: ${r.status}`);
      return r.arrayBuffer();
    };
    const [code, ...faces] = await Promise.all([
      get('engine.wasm'),
      ...FACES.map((f) => get(`fonts/Inter-${f}.otf`)),
    ]);
    const { instance } = await WebAssembly.instantiate(code, {});
    const x = instance.exports as unknown as Exports;
    faces.forEach((f, i) => x.put_font(i, this.put(x, new Uint8Array(f)), f.byteLength));
    return x;
  }

  private put(x: Exports, bytes: Uint8Array): number {
    const ptr = x.alloc(bytes.length);
    new Uint8Array(x.memory.buffer, ptr, bytes.length).set(bytes);
    return ptr;
  }

  private take(x: Exports, ptr: number): { kind: number; bytes: Uint8Array<ArrayBuffer> } {
    const head = new DataView(x.memory.buffer, ptr, 5);
    const bytes = new Uint8Array(x.memory.buffer, ptr + 5, head.getUint32(0, true)).slice();
    return { kind: head.getUint8(4), bytes: bytes as Uint8Array<ArrayBuffer> };
  }

  private async ask(op: string, body: unknown) {
    const x = await this.wasm;
    const bytes = new TextEncoder().encode(op + JSON.stringify(body));
    return this.take(x, x.call(op.length, this.put(x, bytes), bytes.length));
  }

  async call<T>(op: string, body: Report & Record<string, unknown>): Promise<Answer<T>> {
    try {
      return JSON.parse(new TextDecoder().decode((await this.ask(op, body)).bytes));
    } catch (e) {
      return lost(e);
    }
  }

  async export(report: Report, format: 'pdf' | 'html') {
    try {
      const { kind, bytes } = await this.ask('export', { ...report, format });
      if (kind === 0) return JSON.parse(new TextDecoder().decode(bytes)) as Failure;
      return new Blob([bytes], { type: MIME[kind] });
    } catch (e) {
      return lost(e);
    }
  }

  async font(face: Face) {
    const x = await this.wasm;
    const id = new TextEncoder().encode(face.id);
    return this.take(x, x.font(this.put(x, id), id.length)).bytes.buffer;
  }

  start() {
    return this.example('invoice');
  }

  /** One of the reports the site ships. */
  async example(name: string): Promise<Answer<Session>> {
    try {
      const get = async (url: string) => {
        const r = await fetch(url);
        if (!r.ok) throw new Error(`${url}: ${r.status}`);
        return r.text();
      };
      const [template, data] = await Promise.all([get(`examples/${name}.plyt`), get(`examples/${name}.json`)]);
      return { ok: true, template, data, path: `${name}.plyt`, dataPath: `${name}.json`, writable: true };
    } catch (e) {
      return lost(e);
    }
  }
}
