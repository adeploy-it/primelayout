// What the designer does to a template, without a screen: every function
// changes the model it is given, and the store decides what that means for
// undo. Lengths are millimetres.

import { t } from './i18n.ts';
import type {
  Align, Band, BandKind, DataSet, FaceStyle, Field, Font, Group, Image, Item, ItemKind, Model, Param, Ref, Report, Style, Symbology,
} from './types';

export const GRID = 0.5;
const SMALLEST = 1;

export const round = (n: number) => Math.round(n * 100) / 100;
const toGrid = (n: number) => Math.round(n / GRID) * GRID;
const clamp = (n: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, n));

// ------------------------------------------------------------------ sections

/** Printing order, which is the order the design surface shows. */
export const KINDS: BandKind[] = [
  'report-header', 'page-header', 'group-header', 'detail', 'group-footer', 'report-footer', 'page-footer',
];

export const KIND_NAMES = (): Record<BandKind, string> => ({
  'report-header': t('Testata report'),
  'page-header': t('Testata pagina'),
  'group-header': t('Testata'),
  detail: t('Dettaglio'),
  'group-footer': t('Piè'),
  'report-footer': t('Piè report'),
  'page-footer': t('Piè pagina'),
});

export interface Strip {
  band: number;
  top: number;
  h: number;
}

/** The sections one under the other, as the surface shows them. */
export function sheet(m: Model): Strip[] {
  const order = m.bands.map((_, i) => i);
  const ranks = order.map((i) => rank(m, i));
  order.sort((a, b) => ranks[a].map((r, k) => r - ranks[b][k]).find((d) => d !== 0) ?? a - b);
  let top = 0;
  return order.map((band) => {
    const h = heightOf(m, m.bands[band]);
    const strip = { band, top: round(top), h };
    top += h;
    return strip;
  });
}

/**
 * What a section sorts by. The sections of a data set stay together, where
 * the first of them is, its groups around the detail from the outermost in.
 */
function rank(m: Model, band: number): number[] {
  const b = m.bands[band];
  const kind = KINDS.indexOf(b.kind);
  const set = setOf(m, b);
  if (b.kind !== 'detail' && !isGroup(b)) return [kind < KINDS.indexOf('detail') ? 0 : 2, kind, 0, 0];
  const first = set ? m.bands.findIndex((x) => setOf(m, x) === set) : band;
  const level = set?.groups.findIndex((g) => g.name === b.group) ?? 0;
  return [1, first, kind, b.kind === 'group-footer' ? -level : level];
}

/** A flowing section has no height of its own: this one is only for show. */
export function heightOf(m: Model, b: Band): number {
  if (b.h !== null) return b.h;
  return Math.max(10, b.items.reduce((h, it) => h + flowHeight(m, it), 0));
}

export function flowHeight(m: Model, it: Item): number {
  if (it.kind === 'space') return it.h ?? 0;
  if (it.kind === 'rule') return 2;
  const styles = [it, ...(it.cells ?? [])].map((o) => styleOf(m, o.style ?? it.style)?.size ?? 10);
  return Math.max(6, Math.max(...styles) * 0.45);
}

/** Sections that follow each other, and can swap places. */
function alike(m: Model, band: number): number[] {
  const { kind, group } = m.bands[band];
  return m.bands.map((b, i) => (b.kind === kind && b.group === group ? i : -1)).filter((i) => i >= 0);
}

/** What to call the header or the footer of a group. */
export const groupBandName = (kind: BandKind, group: string) =>
  kind === 'group-header' ? t('Testata {group}', { group }) : t('Piè {group}', { group });

/** "Dettaglio", or "Dettaglio 2" when there are several. */
export function bandName(m: Model, band: number): string {
  const { kind, group } = m.bands[band];
  const same = alike(m, band);
  const name = group === null ? KIND_NAMES()[kind] : groupBandName(kind, group);
  return same.length > 1 ? `${name} ${same.indexOf(band) + 1}` : name;
}

export function canAdd(m: Model, kind: BandKind): boolean {
  const single = kind === 'page-header' || kind === 'page-footer';
  if (single && m.inside !== undefined) return false;
  return !single || !m.bands.some((b) => b.kind === kind);
}

export function addBand(m: Model, kind: BandKind, group: string | null = null): number {
  m.bands.push({ kind, group, source: null, over: null, h: 10, fill: null, when: null, comments: [], items: [] });
  return m.bands.length - 1;
}

export function removeBand(m: Model, band: number) {
  const [gone] = m.bands.splice(band, 1);
  forget(m, gone.items);
}

/** Swap a section with the next one of its kind, up or down. */
export function shiftBand(m: Model, band: number, by: -1 | 1): number {
  const same = alike(m, band);
  const other = same[same.indexOf(band) + by];
  if (other === undefined) return band;
  [m.bands[band], m.bands[other]] = [m.bands[other], m.bands[band]];
  return other;
}

/** The least height a section can have without losing an object. */
export function leastHeight(b: Band): number {
  return round(Math.max(1, ...b.items.map((o) => bounds(o).y + bounds(o).h)));
}

function fit(b: Band) {
  if (b.h !== null) b.h = Math.max(b.h, leastHeight(b));
}

export const contentWidth = (m: Model) => round(m.page.w - m.page.left - m.page.right);

// ---------------------------------------------------------------- subreports

/**
 * A template as seen from inside one of its subreports: that one's sections,
 * data and parameters, on a sheet as wide as the box it prints in. It shares
 * everything with the template, and `leave` keeps what was replaced.
 */
export function enter(m: Model, name: string | null): Model {
  const r = m.reports.find((x) => x.name === name);
  if (!r) return m;
  const box = m.bands.flatMap((b) => b.items).find((o) => o.report === name);
  const page = { ...m.page, w: box?.w ?? contentWidth(m), keyword: null, top: 0, right: 0, bottom: 0, left: 0, comments: [] };
  return { ...m, page, params: r.params, data: r.data, bands: r.bands, inside: r.name, outer: m.bands };
}

export function leave(m: Model, v: Model) {
  if (v === m) return;
  const { params, data, bands, meta, fonts, styles, images, reports } = v;
  Object.assign(m, { meta, fonts, styles, images, reports });
  const r = reports.find((x) => x.name === v.inside);
  if (r) Object.assign(r, { params, data, bands });
}

/** The sections of a template and of its subreports, wherever one is. */
function everywhere(m: Model): Band[] {
  return [...m.bands, ...(m.outer ?? []), ...m.reports.filter((r) => r.name !== m.inside).flatMap((r) => r.bands)];
}

// ------------------------------------------------------------------- objects

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export function bounds(o: Item): Rect {
  const { x = 0, y = 0 } = o;
  if (o.kind !== 'line') return { x, y, w: o.w ?? 0, h: o.h ?? 0 };
  const { x2 = 0, y2 = 0 } = o;
  return { x: Math.min(x, x2), y: Math.min(y, y2), w: Math.abs(x2 - x), h: Math.abs(y2 - y) };
}

const PLACED: ItemKind[] = ['box', 'line', 'rect', 'image', 'barcode', 'chart', 'crosstab', 'subreport'];

export function isPlaced(o: Item): boolean {
  return PLACED.includes(o.kind);
}

function shift(o: Item, dx: number, dy: number) {
  o.x = round((o.x ?? 0) + dx);
  o.y = round((o.y ?? 0) + dy);
  if (o.kind === 'line') {
    o.x2 = round((o.x2 ?? 0) + dx);
    o.y2 = round((o.y2 ?? 0) + dy);
  }
}

export const at = (m: Model, r: Ref): Item => m.bands[r.b].items[r.i];
export const same = (a: Ref, b: Ref) => a.b === b.b && a.i === b.i;

/** Move without settling: what a drag shows while it lasts. */
export function nudge(m: Model, refs: Ref[], dx: number, dy: number) {
  for (const r of refs) if (isPlaced(at(m, r))) shift(at(m, r), dx, dy);
}

/**
 * Move objects and let go of them: each lands in the section under its
 * middle, objects from one section stay together, and a section that is too
 * short gets taller. Answers where they are now.
 */
export function move(m: Model, refs: Ref[], dx: number, dy: number): Ref[] {
  nudge(m, refs, dx, dy);
  const strips = sheet(m);
  const home = new Map<Item, number>();
  const moved = refs.map((r) => at(m, r)).filter(isPlaced);

  for (const from of new Set(refs.map((r) => r.b))) {
    const group = refs.filter((r) => r.b === from && isPlaced(at(m, r))).map((r) => at(m, r));
    if (!group.length) continue;
    const top = Math.min(...group.map((o) => bounds(o).y));
    const first = group.find((o) => bounds(o).y === top)!;
    const start = strips.find((s) => s.band === from)!.top;
    const middle = start + top + Math.min(bounds(first).h, 5) / 2;
    const under = strips.findLast((s) => s.top <= middle) ?? strips[0];
    const refused = m.bands[under.band].h === null;
    const to = refused ? from : under.band;
    const y = start + top - strips.find((s) => s.band === to)!.top;
    // Let go over a flowing section: as low as the old one goes.
    const low = m.bands[to].h! - (refused ? bounds(first).h : SMALLEST);
    const landing = to === from && !refused ? Math.max(0, y) : clamp(y, 0, Math.max(0, low));
    for (const o of group) {
      shift(o, 0, landing - top);
      home.set(o, to);
    }
  }
  for (const [o, to] of home) {
    const from = m.bands.findIndex((b) => b.items.includes(o));
    if (from !== to) {
      m.bands[from].items.splice(m.bands[from].items.indexOf(o), 1);
      m.bands[to].items.push(o);
    }
    fit(m.bands[to]);
  }
  return find(m, moved);
}

export function find(m: Model, items: Item[]): Ref[] {
  const refs: Ref[] = [];
  for (const o of items) {
    const b = m.bands.findIndex((x) => x.items.includes(o));
    if (b >= 0) refs.push({ b, i: m.bands[b].items.indexOf(o) });
  }
  return refs;
}

/** A compass direction of a box, or an end of a line. */
export type Grip = 'n' | 's' | 'e' | 'w' | 'ne' | 'nw' | 'se' | 'sw' | 'start' | 'end';

export function resize(o: Item, grip: Grip, dx: number, dy: number) {
  const { x = 0, y = 0, w = 0, h = 0 } = o;
  if (grip === 'start') {
    o.x = round(x + dx);
    o.y = round(Math.max(0, y + dy));
  } else if (grip === 'end') {
    o.x2 = round((o.x2 ?? 0) + dx);
    o.y2 = round(Math.max(0, (o.y2 ?? 0) + dy));
  } else {
    if (grip.includes('e')) o.w = round(Math.max(SMALLEST, w + dx));
    if (grip.includes('s')) o.h = round(Math.max(SMALLEST, h + dy));
    if (grip.includes('w')) {
      o.x = round(Math.min(x + w - SMALLEST, x + dx));
      o.w = round(x + w - o.x);
    }
    if (grip.includes('n')) {
      o.y = round(clamp(y + dy, 0, y + h - SMALLEST));
      o.h = round(y + h - o.y);
    }
  }
}

/** After a resize or a typed number: back inside the section. */
export function settle(m: Model, refs: Ref[]) {
  for (const r of refs) {
    const o = at(m, r);
    if (!isPlaced(o)) continue;
    const { y } = bounds(o);
    if (y < 0) shift(o, 0, -y);
    fit(m.bands[r.b]);
  }
}

/**
 * How far to push so that one of the moving edges meets a target within
 * `reach`; with none close enough, the first edge goes to the grid.
 */
export function snap(edges: number[], targets: number[], reach: number): { by: number; at: number | null } {
  let best = { by: 0, at: null as number | null, far: reach };
  for (const e of edges) {
    for (const t of targets) {
      const far = Math.abs(t - e);
      if (far < best.far) best = { by: t - e, at: t, far };
    }
  }
  if (best.at === null) best.by = toGrid(edges[0]) - edges[0];
  return { by: round(best.by), at: best.at };
}

export type How =
  | 'left' | 'center' | 'right' | 'top' | 'middle' | 'bottom'
  | 'width' | 'height' | 'gaps-x' | 'gaps-y';

/** Line objects up with the first one selected. */
export function align(m: Model, refs: Ref[], how: How) {
  const all = refs.map((r) => at(m, r)).filter(isPlaced);
  if (all.length < 2) return;
  if (how === 'gaps-x' || how === 'gaps-y') return distribute(m, refs, how === 'gaps-x');
  const a = bounds(all[0]);
  for (const o of all.slice(1)) {
    const b = bounds(o);
    if (how === 'left') shift(o, a.x - b.x, 0);
    if (how === 'center') shift(o, a.x + a.w / 2 - b.x - b.w / 2, 0);
    if (how === 'right') shift(o, a.x + a.w - b.x - b.w, 0);
    if (how === 'top') shift(o, 0, a.y - b.y);
    if (how === 'middle') shift(o, 0, a.y + a.h / 2 - b.y - b.h / 2);
    if (how === 'bottom') shift(o, 0, a.y + a.h - b.y - b.h);
    if (o.kind !== 'line' && all[0].kind !== 'line') {
      if (how === 'width') o.w = a.w;
      if (how === 'height') o.h = a.h;
    }
  }
  settle(m, refs);
}

function distribute(m: Model, refs: Ref[], across: boolean) {
  const start = (o: Item) => (across ? bounds(o).x : bounds(o).y);
  const long = (o: Item) => (across ? bounds(o).w : bounds(o).h);
  const all = refs.map((r) => at(m, r)).filter(isPlaced).sort((a, b) => start(a) - start(b));
  const last = all[all.length - 1];
  const room = start(last) + long(last) - start(all[0]) - all.reduce((s, o) => s + long(o), 0);
  let next = start(all[0]);
  for (const o of all) {
    const by = next - start(o);
    shift(o, across ? by : 0, across ? 0 : by);
    next += long(o) + room / (all.length - 1);
  }
  settle(m, refs);
}

export function remove(m: Model, refs: Ref[]) {
  const gone = new Set(refs.map((r) => at(m, r)));
  for (const b of m.bands) b.items = b.items.filter((o) => !gone.has(o));
  forget(m, [...gone]);
}

/** Later is on top. */
export function restack(m: Model, refs: Ref[], front: boolean): Ref[] {
  const some = refs.map((r) => at(m, r));
  for (const b of m.bands) {
    const mine = b.items.filter((o) => some.includes(o));
    const rest = b.items.filter((o) => !some.includes(o));
    b.items = front ? [...rest, ...mine] : [...mine, ...rest];
  }
  return find(m, some);
}

export interface Clip {
  band: number;
  item: Item;
  /** The template's picture it shows, which may be gone when it is pasted. */
  image?: Image;
  /** And the subreport. */
  report?: Report;
}

export function copy(m: Model, refs: Ref[]): Clip[] {
  return refs.map((r) => {
    const item = structuredClone(at(m, r));
    const report = m.reports.find((x) => x.name === item.report);
    return { band: r.b, item, image: m.images.find((i) => i.name === item.src), report: report && structuredClone(report) };
  });
}

/** Copies go to `band` if given, or back to the section they came from. */
export function paste(m: Model, clips: Clip[], band: number | null): Ref[] {
  const added: Item[] = [];
  for (const c of clips) {
    const o = structuredClone(c.item);
    const to = m.bands[band ?? c.band];
    if (!to || isPlaced(o) !== (to.h !== null)) continue;
    // One inside another is not something the engine prints.
    if (o.kind === 'subreport' && m.inside !== undefined) continue;
    if (isPlaced(o)) {
      shift(o, 2, 2);
      if (band !== null && bounds(o).y > to.h!) shift(o, 0, -bounds(o).y);
    }
    if (c.report && !m.reports.some((r) => r.name === c.report!.name)) m.reports.push(structuredClone(c.report));
    if (c.image) o.src = addImage(m, c.image.name, c.image.data);
    to.items.push(o);
    fit(to);
    added.push(o);
  }
  return find(m, added);
}

export function create(kind: ItemKind, r: Rect, more: Partial<Item> = {}): Item {
  const base = { kind, when: null, comments: [], grow: false, x: round(r.x), y: round(r.y) };
  if (kind === 'line') {
    return { ...base, x2: round(r.x + r.w), y2: round(r.y + r.h), stroke: 0.5, color: '#1b1d1c', ...more };
  }
  const size = { w: round(r.w), h: round(r.h) };
  if (kind === 'rect') return { ...base, ...size, stroke: 0.5, color: '#5c625f', fill: null, ...more };
  if (kind === 'image') {
    return { ...base, ...size, src: null, content: '', stretch: false, align: 'left', valign: 'top', alt: null, ...more };
  }
  if (kind === 'barcode') {
    const look = { color: '#000000', fill: null, caption: true, style: null };
    return { ...base, ...size, type: 'code128', content: VALUES.code128, ...look, ...more };
  }
  if (kind === 'chart') {
    const none = { source: null, series: null, order: null, first: null, others: null, legend: null, fill: null, style: null };
    return {
      ...base, ...size, type: 'column', by: '', values: [], content: '', stacked: false, percent: false, labels: true, colors: [], ...none, ...more,
    };
  }
  if (kind === 'subreport') return { ...base, ...size, report: '', data: null, params: [], ...more };
  if (kind === 'crosstab') {
    const look = { style: null, head: null, totals: null, grid: 'rows' as const, color: '#bbbbbb', fill: null, headFill: '#e8efeb', totalFill: '#f4f7f5' };
    return { ...base, ...size, source: null, rows: [], columns: [], values: [], cell: null, stretch: false, ...look, ...more };
  }
  return {
    ...base, ...size, content: t('Testo'), style: null, font: null, size: null, color: null, align: null,
    valign: 'top', fill: null, ...more,
  };
}

export function add(m: Model, band: number, o: Item): Ref {
  m.bands[band].items.push(o);
  const r = { b: band, i: m.bands[band].items.length - 1 };
  settle(m, [r]);
  return r;
}

/** What to call an object in the tree and to a screen reader. */
export function itemName(o: Item): string {
  switch (o.kind) {
    case 'line': return t('Linea');
    case 'rule': return t('Linea');
    case 'rect': return t('Riquadro');
    case 'space': return t('Spazio');
    case 'image': return bare(o.content ?? '') || o.src || t('Immagine');
    case 'barcode': return t('Codice a barre: {content}', { content: bare(o.content ?? '') || t('vuoto') });
    case 'chart': return t('Grafico: {title}', { title: bare(o.content ?? '') || bare(`{{ ${o.by} }}`) });
    case 'crosstab': return t('Tabella incrociata: {keys}', { keys: [...o.rows!, ...o.columns!].map((a) => bare(`{{ ${a.by} }}`)).join(', ') });
    case 'subreport': return t('Sottoreport: {report}', { report: o.report });
    case 'row': return t('Riga: {cells}', { cells: (o.cells ?? []).map((c) => bare(c.content)).join(', ') });
    default: return bare(o.content ?? '') || t('Testo vuoto');
  }
}

const bare = (s: string) => s.replace(/\{\{\s*(?:doc\.|row\.)?(.*?)\s*\}\}/g, '$1');

// ----------------------------------------------------------- pictures and codes

/** A model to change, sharing the pictures' data: they weigh, and stay as they are. */
export function clone(m: Model): Model {
  const images = m.images.map((i) => ({ ...i, comments: [...i.comments] }));
  return { ...structuredClone({ ...m, images: [] }), images };
}

/** Keep a picture in the template, once. Answers its name. */
export function addImage(m: Model, file: string, data: string): string {
  const known = m.images.find((i) => i.data === data);
  if (known) return known.name;
  const base = asName(file.replace(/\.\w{3,4}$/, '')) || t('immagine');
  const name = freeName(base, m.images.map((i) => i.name));
  m.images.push({ name, data, comments: [] });
  return name;
}

/** Drop the pictures and subreports that these objects were the last to show. */
function forget(m: Model, gone: Item[]) {
  const names = gone.map((o) => o.src).filter(Boolean);
  const reports = gone.map((o) => o.report).filter(Boolean);
  const shown = new Set(everywhere(m).flatMap((b) => b.items.map((o) => o.report)));
  m.reports = m.reports.filter((r) => !reports.includes(r.name) || shown.has(r.name));
  const used = new Set(everywhere(m).flatMap((b) => b.items.map((o) => o.src)));
  m.images = m.images.filter((i) => !names.includes(i.name) || used.has(i.name));
}

export function setPicture(m: Model, refs: Ref[], file: string, data: string) {
  show(m, refs, { src: addImage(m, file, data), content: '' });
}

/** Take the picture from the data. */
export function pictureFrom(m: Model, refs: Ref[], content: string) {
  show(m, refs, { src: null, content });
}

function show(m: Model, refs: Ref[], what: { src: string | null; content: string }) {
  const some = refs.map((r) => at(m, r)).filter((o) => o.kind === 'image');
  const before = some.map((o) => ({ ...o }));
  for (const o of some) Object.assign(o, what);
  forget(m, before);
}

const TALLEST = 60;

/** Give a box the proportions of its picture, as wide as it is if it can. */
export function shape(o: Item, w: number, h: number) {
  o.h = round((o.w! * h) / w);
  if (o.h <= TALLEST) return;
  o.w = round(Math.max(SMALLEST, (TALLEST * w) / h));
  o.h = TALLEST;
}

/** Base64 or a `data:` URL as the browser wants it, if it is a picture. */
export function pictureUrl(text: string): string | null {
  const data = text.replace(/^data:[^,]{0,100},/, '');
  if (data.startsWith('iVBORw0KGgo')) return `data:image/png;base64,${data}`;
  if (data.startsWith('/9j/')) return `data:image/jpeg;base64,${data}`;
  return null;
}

/** A value each type of code can hold, and how to tell. */
const VALUES: Record<Symbology, string> = {
  code128: '123456', code39: '123456', ean13: '123456789012', ean8: '1234567', qr: '123456',
};
const HOLDS: Record<Symbology, RegExp> = {
  code128: /^[ -~]{1,80}$/, code39: /^[A-Za-z0-9\-. $/+%]{1,80}$/, ean13: /^\d{12,13}$/, ean8: /^\d{7,8}$/, qr: /./,
};

export function setSymbology(o: Item, type: Symbology) {
  if (type === 'qr' && o.type !== 'qr') o.w = o.h = Math.max(25, o.h ?? 0);
  if (type !== 'qr' && o.type === 'qr') [o.w, o.h] = [50, 15];
  o.type = type;
  const value = o.content ?? '';
  if (!value.includes('{{') && !HOLDS[type].test(value)) o.content = VALUES[type];
}

/** Text as an expression, and back when the expression is only that. */
export const quoted = (s: string) => `'${s.replace(/[\\']/g, '\\$&')}'`;

export function literal(e: string): string | null {
  const s = /^\s*(?:'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)")\s*$/.exec(e);
  return s && (s[1] ?? s[2]).replace(/\\(.)/g, '$1');
}

// -------------------------------------------------------------------- fields

const DATE = /^\d{4}-\d{2}-\d{2}/;
/** Rows looked at to learn a list's fields, and how deep records nest. */
const ROWS = 50;
const DEPTH = 5;

export interface FieldGroup {
  list: string | null;
  fields: Field[];
}

/** The records of a list `fields` found, or none. */
export function recordsOf(data: unknown, list: string): unknown[] {
  const find = (v: unknown, path: string, depth: number): unknown[] | null => {
    if (Array.isArray(v)) return path === list ? v : null;
    if (v === null || typeof v !== 'object' || depth > DEPTH) return null;
    for (const [k, x] of Object.entries(v)) {
      const next = path + key(k);
      const rows = under(list, next) ? find(x, next, depth + 1) : null;
      if (rows) return rows;
    }
    return null;
  };
  return find(data, 'doc', 0) ?? [];
}

/** What a record has in a field of its list. */
export function valueAt(row: unknown, f: Field): unknown {
  let [v, path] = [row, 'row'];
  while (path !== f.path) {
    if (v === null || typeof v !== 'object') return undefined;
    const next = Object.entries(v).find(([k]) => under(f.path, path + key(k)));
    if (!next) return undefined;
    [path, v] = [path + key(next[0]), next[1]];
  }
  return v;
}

/** Whether a path is another, or something inside it. */
const under = (path: string, of: string) => path === of || (path.startsWith(of) && /^[.[]/.test(path.slice(of.length)));

/** The fields the data has: the document's own, then those of each list. */
export function fields(data: unknown, text = ''): FieldGroup[] {
  const precise = decimalKeys(text);
  const own: Field[] = [];
  const lists: FieldGroup[] = [];

  const walk = (v: unknown, path: string, label: string, list: string | null, out: Field[], depth: number, name = '') => {
    if (Array.isArray(v)) {
      // A list inside a row is for a subreport to print.
      if (list !== null) return;
      const group: FieldGroup = { list: path, fields: [] };
      for (const row of v.slice(0, ROWS)) walk(row, 'row', '', path, group.fields, 0);
      lists.push(group);
    } else if (v !== null && typeof v === 'object') {
      if (depth > DEPTH) return;
      for (const [k, x] of Object.entries(v)) {
        walk(x, path + key(k), label ? `${label}.${k}` : k, list, out, depth + 1, k);
      }
    } else {
      const type = typeOf(v);
      const decimals = typeof v === 'number' && (!Number.isInteger(v) || precise.has(name));
      const known = out.find((f) => f.path === path);
      if (!known) out.push({ path, label: label || path, type, decimals, list });
      else known.decimals ||= decimals;
    }
  };
  walk(data, 'doc', '', null, own, 0);
  return [{ list: null, fields: own }, ...lists];
}

/**
 * Keys written with decimals somewhere. `55.0` says that the field is an
 * amount, and reading the JSON loses it.
 */
function decimalKeys(text: string): Set<string> {
  const keys = new Set<string>();
  for (const [, k] of text.matchAll(/("(?:[^"\\]|\\.)*")\s*:\s*-?\d+\.\d/g)) keys.add(JSON.parse(k));
  return keys;
}

function key(k: string): string {
  if (/^[\p{L}\p{N}_][\p{L}\p{N}_-]*$/u.test(k)) return `.${k}`;
  return k.includes("'") ? `["${k}"]` : `['${k}']`;
}

function typeOf(v: unknown): Field['type'] {
  if (typeof v === 'number') return 'number';
  if (typeof v === 'boolean') return 'bool';
  if (typeof v !== 'string') return 'text';
  return DATE.test(v) ? 'date' : pictureUrl(v) ? 'image' : 'text';
}

/**
 * What to write in a section to show a field, setting the section up for
 * it: a detail starts to go through the field's list, a footer totals it.
 */
export function contentFor(m: Model, band: number, f: Field): string {
  const b = m.bands[band];
  // The records that print, when a data set picks them.
  const set = m.data.find((d) => rootOf(m, d) === f.list);
  const rows = set ? `data.${set.name}` : f.list;
  let e = f.path;
  if (f.list !== null) {
    if (b.kind === 'detail' && b.source === null) b.source = rows;
    if (listOf(m, b) !== f.list) {
      const totals = b.kind === 'report-footer' || b.kind === 'page-footer' || b.kind === 'page-header';
      if (totals && f.type === 'number' && (b.over === null || listAt(m, b.over) === f.list)) {
        b.over ??= rows;
        // At the top of a page only what is already printed is known.
        e = `${b.kind === 'page-header' ? 'running' : 'sum'}(${f.path})`;
      } else {
        e = f.list + '[0]' + f.path.slice('row'.length);
      }
    } else if (isGroup(b) && f.type === 'number') {
      const group = setOf(m, b)?.groups.find((g) => g.name === b.group);
      if (group?.by !== f.path) e = `sum(${f.path})`;
    }
  }
  const filter = f.type === 'date' ? ' | date' : f.decimals ? ' | money' : '';
  return `{{ ${e}${filter} }}`;
}

// ------------------------------------------------- data sets, groups, parameters

export const isGroup = (b: Band) => b.kind === 'group-header' || b.kind === 'group-footer';

/** The data set a section prints, by the engine's own rule (`set_of`). */
export function setOf(m: Model, b: Band): DataSet | undefined {
  if (b.group !== null) return m.data.find((d) => d.groups.some((g) => g.name === b.group));
  return b.kind === 'detail' ? setAt(m, b.source) : undefined;
}

function setAt(m: Model, source: string | null): DataSet | undefined {
  return m.data.find((d) => `data.${d.name}` === source);
}

/** The list of the document under a source, however many data sets are between. */
export function listAt(m: Model, source: string | null): string | null {
  // As many steps as there are data sets: each is made from one above it.
  for (let n = 0; n <= m.data.length; n++) {
    const set = setAt(m, source);
    if (!set) return source;
    source = set.source;
  }
  return source;
}

export const rootOf = (m: Model, d: DataSet) => listAt(m, d.source);

/** The list whose records a section is on. */
export function listOf(m: Model, b: Band): string | null {
  return listAt(m, b.group !== null ? (setOf(m, b)?.source ?? null) : b.source);
}

/** A name for something expressions refer to, like `region` or `region-2`. */
export function freeName(base: string, taken: string[], from = 2): string {
  const name = asName(base) || t('dati');
  if (from === 2 && !taken.includes(name)) return name;
  let n = from;
  while (taken.includes(`${name}-${n}`)) n++;
  return `${name}-${n}`;
}

/** What the engine takes as a name: letters, digits, `_` and `-`. */
export function asName(s: string): string {
  const name = s.trim().replace(/[^\p{L}\p{N}_-]+/gu, '-').replace(/^[^\p{L}_]+|-+$/gu, '');
  // A name ending like a path would read as a subtraction.
  return name.replace(/-(doc|row|page)$/, '_$1');
}

/** A list as a person would call it. */
export const listName = (list: string) => list.replace(/^doc\.?/, '') || t('dati');

/** The last key of a path: `doc.sales` is about `sales`. */
export function lastKey(path: string): string {
  return /(?:\.([^.[\]]+)|\[['"](.*)['"]\])$/.exec(path)?.slice(1).find(Boolean) ?? path;
}

/**
 * The data set over a list, made the first time: from then on the sections
 * that went through the list go through the set, and totals count what
 * prints. Answers where it is.
 */
export function dataSet(m: Model, list: string): number {
  const known = m.data.findIndex((d) => d.source === list);
  if (known >= 0) return known;
  const name = freeName(lastKey(list), m.data.map((d) => d.name));
  m.data.push({ name, source: list, where: null, groups: [], sort: [], comments: [] });
  const path = `data.${name}`;
  for (const b of m.bands) {
    if (b.source === list) b.source = path;
    if (b.over === list) b.over = path;
    for (const o of b.items) if (o.source === list) o.source = path;
  }
  const idle = m.bands.find((b) => b.kind === 'detail' && b.source === null);
  if (idle && !m.bands.some((b) => b.source === path)) idle.source = path;
  return m.data.length - 1;
}

export type Period = 'day' | 'month' | 'year';

/** What dates of the same period have in common, and how to print it. */
const PERIODS: Record<Period, [string, string]> = {
  day: ['', ' | date'],
  month: [" | date('yyyy-mm')", " | date('mm/yyyy')"],
  year: [" | date('yyyy')", " | date('yyyy')"],
};

/**
 * Group a data set by a field, inside the groups it has: with a header that
 * says which group it is, and a footer with the total of every amount the
 * detail prints.
 */
export function addGroup(m: Model, set: number, f: Field, period: Period = 'day') {
  const d = m.data[set];
  const name = freeName(lastKey(f.path), m.data.flatMap((x) => x.groups.map((g) => g.name)));
  const [by, show] = f.type === 'date' ? PERIODS[period] : ['', ''];
  d.groups.push({ name, by: f.path + by, order: 'asc', orderBy: null, first: null, together: false, repeat: false, newPage: false });

  const detail = m.bands.findIndex((b) => b.kind === 'detail' && setOf(m, b) === d);
  const style = detail >= 0 ? usualStyle(m, detail) : null;
  const font = fontOf(m, { kind: 'box', style, when: null, comments: [] });
  const bold = font ? { font: face(m, font.families, 'bold') } : {};
  const key = `{{ ${f.path}${show} }}`;
  const text = (r: Rect, content: string, more: Partial<Item> = {}) => create('box', r, { content, style, ...bold, ...more });

  const head = m.bands[addBand(m, 'group-header', name)];
  head.h = 8;
  head.items.push(text({ x: 0, y: 2, w: 120, h: 5 }, key));
  const foot = m.bands[addBand(m, 'group-footer', name)];
  foot.h = 8;
  const totals = (m.bands[detail]?.items ?? []).filter((o) => {
    const expr = isPlaced(o) ? format(o.content ?? '') : null;
    return expr?.filter.startsWith('money') && /^row[.[]/.test(expr.expr);
  });
  const free = Math.min(contentWidth(m), ...totals.map((o) => o.x!));
  foot.items.push(text({ x: 0, y: 1, w: Math.max(10, Math.min(80, free)), h: 5 }, t('Totale {key}', { key })));
  for (const o of totals) {
    const { expr, filter } = format(o.content!)!;
    foot.items.push(text({ x: o.x!, y: 1, w: o.w!, h: 5 }, `{{ sum(${expr}) | ${filter} }}`, { align: o.align }));
  }
}

export function removeGroup(m: Model, set: number, at: number) {
  const [gone] = m.data[set].groups.splice(at, 1);
  m.bands = m.bands.filter((b) => b.group !== gone.name);
  // Totals over the group go through all the section has.
  const uses = new RegExp(`,\\s*group\\.${gone.name}(?![\\p{L}\\p{N}_.[-])`, 'gu');
  eachExpression(m, (s) => s.replace(uses, ''));
}

/** Put groups in order by a total, largest first, or by their key again. */
export function orderGroups(g: Group, by: string) {
  if (!by) g.order = 'asc';
  else if (!g.orderBy) g.order = 'desc';
  g.orderBy = by || null;
}

/** What groups can go by, with names for who does not write formulas. */
export function measures(all: Field[]): [string, string][] {
  const numbers = all.filter((f) => f.type === 'number');
  return [...numbers.map((f) => [`sum(${f.path})`, t('totale di {label}', { label: f.label })] as [string, string]), ['count()', t('numero di righe')]];
}

/** How many groups to keep, as typed; `undefined` when it makes no sense. */
export function howMany(typed: string): string | null | undefined {
  const v = typed.trim();
  if (!v) return null;
  return /^[1-9]\d{0,8}$/.test(v) || /^param\.[\p{L}\p{N}_-]+$/u.test(v) ? v : undefined;
}

// ---------------------------------------------------- totals without formulas

export type Total = 'value' | 'running' | 'sum' | 'avg' | 'min' | 'max';

/** A field of the records, or a total of it over some rows. */
export interface Calc {
  how: Total;
  path: string;
  /** `group.region`, `data.sales`, or empty for the section's own. */
  rows: string;
}

/** What counts the records as they print. */
export const ROW_NUMBER = 'running(1)';

const TOTALLED = /\b(?:running|sum|avg|min|max|count)\(/;

/** Read an expression as one, if it is that simple. */
export function calc(expr: string): Calc | null {
  const e = expr.trim();
  const how = /^(running|sum|avg|min|max)\(/.exec(e)?.[1] as Total | undefined;
  const parts = args(how ? e.slice(how.length + 1, -1) : e);
  if (!parts || (how && !e.endsWith(')')) || parts.length > (how ? 2 : 1)) return null;
  const [path, rows = ''] = parts.map((p) => p.trim());
  const ofRecord = /\brow[.[]/.test(path) && !TOTALLED.test(path);
  return ofRecord ? { how: how ?? 'value', path, rows } : null;
}

/** Split at the commas outside brackets and quotes; `null` if they do not match. */
function args(s: string): string[] | null {
  const out = [''];
  let depth = 0;
  let quote = '';
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (quote) {
      if (c === '\\') out[out.length - 1] += s[i++];
      else if (c === quote) quote = '';
    } else if (c === "'" || c === '"') quote = c;
    else if (c === '(' || c === '[') depth++;
    else if ((c === ')' || c === ']') && --depth < 0) return null;
    if (c === ',' && !depth && !quote) out.push('');
    else out[out.length - 1] += s[i] ?? '';
  }
  return depth || quote ? null : out;
}

export const calcText = (c: Calc) => (c.how === 'value' ? c.path : `${c.how}(${c.path}${c.rows && `, ${c.rows}`})`);

/** The rows a total can go through from a section, starting with its own. */
export function calcRows(m: Model, band: number): [string, string][] {
  const b = m.bands[band];
  const set = setOf(m, b);
  const groups = set?.groups.map((g) => g.name) ?? [];
  const named = (all: string[]) => all.map((n) => [`group.${n}`, t('il gruppo {group}', { group: n })] as [string, string]);
  if (b.group === null) return [['', t('tutto l’elenco')], ...named(b.kind === 'detail' ? groups : [])];
  const around = groups.slice(0, groups.indexOf(b.group));
  return [['', t('il gruppo {group}', { group: b.group })], ...named(around), [`data.${set?.name}`, t('tutto l’elenco')]];
}

export function moveUp<T>(all: T[], at: number) {
  if (at > 0) [all[at - 1], all[at]] = [all[at], all[at - 1]];
}

/** A comparison of a field with what someone typed next to it. */
export function condition(f: Field, op: string, value: string): string {
  const v = value.trim();
  if (/^param\.[\p{L}\p{N}_-]+$/u.test(v)) return `${f.path} ${op} ${v}`;
  const number = v.replace(',', '.');
  if (f.type === 'number' && /^-?\d+(\.\d+)?$/.test(number)) return `${f.path} ${op} ${number}`;
  if (f.type === 'bool') return `${f.path} ${op} ${/^(s[iì]|yes|true)$/i.test(v)}`;
  return `${f.path} ${op} ${quoted(v)}`;
}

/** Two conditions that must both hold. */
export function both(a: string | null, b: string): string {
  if (!a) return b;
  return `${/\bor\b/.test(a) ? `(${a})` : a} and ${b}`;
}

export function addParam(m: Model) {
  const name = freeName(t('parametro'), m.params.map((p) => p.name), 1);
  m.params.push({ name, type: 'text', label: null, default: null, comments: [] });
}

/** Rename a parameter and every use of it. Answers whether the name is good. */
export function renameParam(m: Model, from: string, to: string): boolean {
  const name = asName(to);
  if (!name || m.params.some((p) => p.name === name)) return false;
  for (const p of m.params) if (p.name === from) p.name = name;
  const uses = new RegExp(`\\bparam\\.${from}(?![\\p{L}\\p{N}_-])`, 'gu');
  eachExpression(m, (s) => s.replace(uses, `param.${name}`));
  for (const g of givens(m)) for (const p of g.params!) if (p.name === from) p.name = name;
  return true;
}

export function removeParam(m: Model, at: number) {
  const [gone] = m.params.splice(at, 1);
  for (const g of givens(m)) g.params = g.params!.filter((p) => p.name !== gone.name);
}

/** The objects that give the parameters of the subreport this is. */
const givens = (m: Model) => (m.outer ?? []).flatMap((b) => b.items).filter((o) => o.report === m.inside);

/** Rewrite every string that is an expression or may hold some. */
function eachExpression(m: Model, f: (s: string) => string) {
  const maybe = (s: string | null) => (s === null ? null : f(s));
  for (const pair of m.meta) pair[1] = f(pair[1]);
  for (const d of m.data) {
    d.source = f(d.source);
    d.where = maybe(d.where);
    for (const x of [...d.groups, ...d.sort]) x.by = f(x.by);
    for (const g of d.groups) [g.orderBy, g.first] = [maybe(g.orderBy), maybe(g.first)];
  }
  for (const b of m.bands) {
    [b.source, b.over, b.when] = [maybe(b.source), maybe(b.over), maybe(b.when)];
    for (const o of b.items) {
      o.when = maybe(o.when);
      if (o.alt) o.alt = f(o.alt);
      if (o.content !== undefined) o.content = f(o.content);
      for (const c of o.cells ?? []) c.content = f(c.content);
      for (const v of o.values ?? []) [v.of, v.name] = [f(v.of), f(v.name)];
      for (const a of [...(o.rows ?? []), ...(o.columns ?? [])]) {
        [a.by, a.name] = [f(a.by), f(a.name)];
        [a.orderBy, a.first, a.others, a.total] = [maybe(a.orderBy), maybe(a.first), maybe(a.others), maybe(a.total)];
      }
      if (o.data) o.data = f(o.data);
      for (const p of o.params ?? []) p.of = f(p.of);
      if (o.by) o.by = f(o.by);
      for (const k of ['source', 'series', 'first', 'others'] as const) if (o[k]) o[k] = f(o[k]);
    }
  }
}

/** Parameters as fields, to put in a section like any other. */
export function paramFields(m: Model): Field[] {
  const types: Record<Param['type'], Field['type']> = { text: 'text', number: 'number', date: 'date', yesno: 'bool' };
  return m.params.map((p) => ({
    path: `param.${p.name}`, label: p.label ?? p.name, type: types[p.type], decimals: false, list: null,
  }));
}

// ------------------------------------------------------------------- formats

/** The one expression a text is made of and its last filter, if it is one. */
export function format(content: string): { expr: string; filter: string } | null {
  const only = /^\s*\{\{(.*)\}\}\s*$/.exec(content)?.[1];
  if (only === undefined || only.includes('{{')) return null;
  let quote = '';
  let cut = -1;
  for (let i = 0; i < only.length; i++) {
    const c = only[i];
    if (quote) quote = c === quote ? '' : quote;
    else if (c === "'" || c === '"') quote = c;
    else if (c === '|') cut = i;
  }
  const filter = cut < 0 ? '' : only.slice(cut + 1).trim();
  // `default` decides the value, not how it looks.
  if (cut < 0 || filter.startsWith('default')) return { expr: only.trim(), filter: '' };
  return { expr: only.slice(0, cut).trim(), filter };
}

export function withFormat(content: string, filter: string): string {
  const f = format(content);
  return f ? `{{ ${f.expr}${filter && ` | ${filter}`} }}` : content;
}

// ---------------------------------------------------------- fonts and styles

/** The id of a face, declaring it the first time it is wanted. */
export function face(m: Model, families: string[], style: FaceStyle): string {
  const key = families.join();
  const known = m.fonts.find((f) => f.families.join() === key && f.style === style);
  if (known) return known.id;
  const base = `${families[0]} ${style}`.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'font';
  let id = base;
  for (let n = 2; m.fonts.some((f) => f.id === id); n++) id = `${base}-${n}`;
  m.fonts.push({ id, families, style, file: null, comments: [] });
  return id;
}

/** The style an item gets, by the engine's own rule (`style_or_default`). */
export function styleOf(m: Model, name: string | null | undefined): Style | undefined {
  return m.styles.find((s) => s.name === name) ?? m.styles.find((s) => s.name === 'body') ?? m.styles[0];
}

/** The style most texts of a section have, for a new one to match. */
export function usualStyle(m: Model, band: number): string | null {
  const count = new Map<string, number>();
  for (const o of m.bands[band].items) if (o.style) count.set(o.style, (count.get(o.style) ?? 0) + 1);
  return [...count].sort((a, b) => b[1] - a[1])[0]?.[0] ?? null;
}

export function fontOf(m: Model, o: Item): Font | undefined {
  const id = o.font ?? styleOf(m, o.style)?.font;
  return m.fonts.find((f) => f.id === id);
}

export function alignOf(m: Model, o: Item): Align {
  return o.align ?? styleOf(m, o.style)?.align ?? 'left';
}

export function renameStyle(m: Model, from: string, to: string) {
  eachStyled(m, (o) => {
    for (const k of ['style', 'head', 'totals'] as const) if (o[k] === from) o[k] = to;
  });
  for (const s of m.styles) if (s.name === from) s.name = to;
}

export function styleUsed(m: Model, name: string): boolean {
  let used = false;
  eachStyled(m, (o) => (used ||= [o.style, o.head, o.totals].includes(name)));
  return used;
}

function eachStyled(m: Model, f: (o: Pick<Item, 'style' | 'head' | 'totals'>) => void) {
  for (const b of everywhere(m)) {
    for (const o of b.items) {
      f(o);
      o.cells?.forEach(f);
    }
  }
}
