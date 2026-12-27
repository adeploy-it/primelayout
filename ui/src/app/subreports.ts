// What the designer knows about subreports: how to start one from the data,
// and what ties it to the records it prints under.

import { t } from './i18n.ts';
import * as ops from './ops.ts';
import type { Field, Item, Model, Param, Ref, Report, Style } from './types.ts';

/** A field here and one in the subreport that have to be the same. */
export interface Link {
  param: string;
  here: string;
  there: string;
}

const MOST_FIELDS = 6;
/** The least a field's column is wide. */
const COLUMN = 20;

/**
 * Draw a subreport that already shows something: the list each record
 * carries, or else another list, tied by the field that has the same values.
 */
export function add(m: Model, band: number, r: ops.Rect, data: unknown): Ref {
  const list = ops.listOf(m, m.bands[band]);
  const groups = ops.fields(data);
  const lists = groups.filter((g) => g.list !== null && g.fields.length);
  const own = list === null ? undefined : ops.fields(merged(ops.recordsOf(data, list))).find((g) => g.list !== null && g.fields.length);
  const link = list === null || own ? null : tie(data, list, lists);
  const shown = own ?? link?.group ?? lists.find((g) => g.list !== list) ?? lists[0];

  const name = ops.freeName(shown ? ops.lastKey(shown.list!) : t('sottoreport'), m.reports.map((x) => x.name));
  m.reports.push({ name, params: [], data: [], bands: [], comments: [] });
  const o = ops.create('subreport', r, { report: name, data: own ? 'row' : null, params: [] });
  const ref = ops.add(m, band, o);
  within(m, name, (inner) => fill(inner, shown, link?.there));
  if (link) tieUp(m, o, link.here, link.there);
  return ref;
}

/** Work on a subreport from inside, and keep what comes of it. */
function within(m: Model, name: string, f: (inner: Model) => void) {
  const inner = ops.enter(m, name);
  f(inner);
  ops.leave(m, inner);
}

/** One record with everything any of them has. */
const merged = (rows: unknown[]) => {
  const out: Record<string, unknown> = {};
  for (const row of rows) {
    if (row === null || typeof row !== 'object') continue;
    for (const [k, v] of Object.entries(row)) if (out[k] === undefined || (Array.isArray(v) && v.length && !(out[k] as unknown[]).length)) out[k] = v;
  }
  return out;
};

/** The field of another list whose values are all keys of this one. */
function tie(data: unknown, list: string, lists: ops.FieldGroup[]) {
  const rows = ops.recordsOf(data, list);
  const mine = lists.find((g) => g.list === list)?.fields ?? [];
  const useful = (f: Field) => ['text', 'number', 'date'].includes(f.type) && !f.decimals;
  const found: { group: ops.FieldGroup; here: Field; there: Field }[] = [];
  for (const here of mine.filter(useful)) {
    const values = rows.map((r) => ops.valueAt(r, here));
    const known = new Set(values.filter((v) => v !== undefined && v !== null && v !== ''));
    // What says which record it is has another value on each.
    if (known.size < values.length || !known.size) continue;
    for (const group of lists.filter((g) => g.list !== list)) {
      const others = ops.recordsOf(data, group.list!);
      for (const there of group.fields.filter(useful)) {
        if (others.every((r) => known.has(ops.valueAt(r, there)))) found.push({ group, here, there });
      }
    }
  }
  return found.find((x) => x.here.label === x.there.label) ?? found[0] ?? null;
}

/** The style of plain text: not a title, nor bold, and nearest to a table's size. */
function plain(m: Model): string | null {
  const far = (s: Style) => Math.abs(s.size - 9) + (m.fonts.find((f) => f.id === s.font)?.style === 'regular' ? 0 : 5);
  return m.styles.filter((s) => s.role === 'p').sort((a, b) => far(a) - far(b))[0]?.name ?? null;
}

/** Headings and a line for each record, but for the field that is the same on all. */
function fill(m: Model, shown: ops.FieldGroup | undefined, tied?: Field) {
  const bandAt = (kind: 'report-header' | 'detail', h: number) => {
    const at = ops.addBand(m, kind);
    m.bands[at].h = h;
    return at;
  };
  const head = bandAt('report-header', 6);
  const usual = plain(m);
  const text = (x: number, w: number, content: string, more: Partial<Item> = {}) =>
    ops.create('box', { x, y: 0.5, w, h: 5 }, { content, style: usual, ...more });
  if (!shown) {
    m.bands[head].items.push(text(0, Math.min(60, ops.contentWidth(m)), t('Sottoreport')));
    return;
  }
  const detail = bandAt('detail', 6);
  m.bands[detail].source = shown.list;
  const width = ops.contentWidth(m);
  const useful = shown.fields.filter((f) => f.type !== 'image' && f !== tied);
  const fields = useful.slice(0, Math.max(1, Math.min(MOST_FIELDS, Math.floor(width / COLUMN))));
  const w = Math.floor((width / fields.length) * 2) / 2;
  const font = ops.fontOf(m, text(0, 1, ''));
  const bold = font ? ops.face(m, font.families, 'bold') : null;
  fields.forEach((f, i) => {
    const align = f.type === 'number' ? 'right' as const : null;
    // Room between a column and the next.
    const [x, room] = [i * w, Math.max(1, w - 2)];
    const label = f.label.charAt(0).toUpperCase() + f.label.slice(1);
    m.bands[head].items.push(text(x, room, label, { align, font: bold }));
    m.bands[detail].items.push(text(x, room, ops.contentFor(m, detail, f), { align, grow: f.type === 'text' }));
  });
}

// --------------------------------------------------------------------- links

const reportOf = (m: Model, o: Item): Report | undefined => m.reports.find((r) => r.name === o.report);

/** The parts of a condition that must all hold, or it whole. */
function parts(where: string | null): string[] {
  if (!where) return [];
  // Between quotes and brackets an `and` is not one between conditions.
  const masked = where.replace(/'(?:[^'\\]|\\.)*'|"(?:[^"\\]|\\.)*"/g, (s) => '_'.repeat(s.length));
  const flat = [...masked];
  let depth = 0;
  flat.forEach((c, i) => {
    if (c === ')' || c === ']') depth--;
    if (depth > 0) flat[i] = '_';
    if (c === '(' || c === '[') depth++;
  });
  const plain = flat.join('');
  if (/\bor\b/.test(plain)) return [where];
  const out: string[] = [];
  let from = 0;
  for (const cut of plain.matchAll(/\s+and\s+/g)) {
    out.push(where.slice(from, cut.index));
    from = cut.index + cut[0].length;
  }
  return [...out, where.slice(from)];
}

const LINK = /^(row[.[].*?)\s*==?\s*param\.([\p{L}\p{N}_-]+)$/u;

/** The data set whose filter ties a subreport to a parameter, and how. */
function tied(r: Report, param: string) {
  for (const d of r.data) {
    for (const part of parts(d.where)) {
      const [, there, name] = LINK.exec(part.trim()) ?? [];
      if (name === param) return { d, there, part };
    }
  }
  return null;
}

/** What ties a subreport to where it prints, as pairs of fields. */
export function links(m: Model, o: Item): Link[] {
  const r = reportOf(m, o);
  return (r?.params ?? []).flatMap((p) => {
    const there = tied(r!, p.name)?.there;
    const here = o.params!.find((x) => x.name === p.name)?.of;
    return there && here ? [{ param: p.name, here, there }] : [];
  });
}

/** What a parameter is given here; `null` leaves it to its default. */
export function give(o: Item, param: string, of: string | null) {
  const known = o.params!.find((p) => p.name === param);
  if (of === null) o.params = o.params!.filter((p) => p !== known);
  else if (known) known.of = of;
  else o.params!.push({ name: param, of, comments: [] });
}

export function setThere(m: Model, o: Item, param: string, there: string) {
  const r = reportOf(m, o);
  const knot = r && tied(r, param);
  if (knot) knot.d.where = parts(knot.d.where).map((p) => (p === knot.part ? `${there} = param.${param}` : p)).join(' and ');
}

/** The list a subreport goes through, as its own document has it. */
export function listIn(m: Model, o: Item): string | null {
  const r = reportOf(m, o);
  if (!r) return null;
  const inner = ops.enter(m, r.name);
  const detail = inner.bands.find((b) => b.kind === 'detail' && b.source !== null);
  return detail ? ops.listOf(inner, detail) : (inner.data[0] ? ops.rootOf(inner, inner.data[0]) : null);
}

/** One more pair of fields, the likeliest that is not one yet. */
export function addLink(m: Model, o: Item, here: Field[], there: Field[]) {
  const taken = links(m, o);
  const free = (all: Field[], key: 'here' | 'there') => {
    const useful = all.filter((f) => f.type !== 'image' && !f.decimals);
    return useful.filter((f) => !taken.some((l) => l[key] === f.path));
  };
  const [mine, theirs] = [free(here, 'here'), free(there, 'there')];
  const same = mine.flatMap((a) => theirs.filter((b) => b.label === a.label && b.type === a.type).map((b) => [a, b]))[0];
  const [a, b] = same ?? [mine[0] ?? here[0], theirs[0] ?? there[0]];
  if (a && b) tieUp(m, o, a, b);
}

function tieUp(m: Model, o: Item, here: Field, there: Field) {
  within(m, o.report!, (inner) => {
    const list = there.list ?? listIn(m, o);
    if (list === null) return;
    const name = ops.freeName(ops.lastKey(there.path), inner.params.map((p) => p.name));
    const types: Record<Field['type'], Param['type']> = { text: 'text', number: 'number', date: 'date', bool: 'yesno', image: 'text' };
    inner.params.push({ name, type: types[there.type], label: null, default: null, comments: [] });
    const known = inner.data.findIndex((d) => ops.rootOf(inner, d) === list);
    const d = inner.data[known >= 0 ? known : ops.dataSet(inner, list)];
    d.where = ops.both(d.where, `${there.path} = param.${name}`);
    give(o, name, here.path);
  });
}

export function removeLink(m: Model, o: Item, param: string) {
  const r = reportOf(m, o);
  const knot = r && tied(r, param);
  if (!knot) return;
  knot.d.where = parts(knot.d.where).filter((p) => p !== knot.part).join(' and ') || null;
  within(m, r.name, (inner) => ops.removeParam(inner, inner.params.findIndex((p) => p.name === param)));
}

// --------------------------------------------------------------------- names

const shows = (m: Model, name: string) => (m.outer ?? m.bands).flatMap((b) => b.items).filter((o) => o.report === name);

/** How many objects show a subreport. */
export const uses = (m: Model, name: string) => shows(m, name).length;

/** Rename a subreport wherever it is shown. Answers the name, or `null` for one that is no good. */
export function rename(m: Model, from: string, to: string): string | null {
  const name = ops.asName(to);
  if (!name || m.reports.some((r) => r.name === name)) return null;
  for (const o of shows(m, from)) o.report = name;
  for (const r of m.reports) if (r.name === from) r.name = name;
  return name;
}

/** Have an object show another subreport, with what fits of what it gave. */
export function show(m: Model, o: Item, name: string) {
  o.report = name;
  const known = reportOf(m, o)?.params ?? [];
  o.params = o.params!.filter((p) => known.some((x) => x.name === p.name));
}

/** Give an object a copy of its own, for the two to differ. */
export function part(m: Model, o: Item) {
  const r = reportOf(m, o);
  if (!r) return;
  const name = ops.freeName(r.name, m.reports.map((x) => x.name));
  m.reports.push({ ...structuredClone(r), name });
  o.report = name;
}
