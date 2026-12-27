// What the designer knows about crosstabs: how to start one from the data,
// and what follows when one of its parts changes.

import * as charts from './charts.ts';
import { isAny, t } from './i18n.ts';
import * as ops from './ops.ts';
import type { Axis, Field, Item, Model } from './types.ts';

/** Levels and values the engine takes (`parse.rs`). */
export const MOST = { rows: 4, columns: 3, values: 8 };

export type Side = 'rows' | 'columns';

const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
const nameOf = (options: [string, string][], e: string) => options.find(([v]) => v === e)?.[1];
/** What to call something people read over a column: `Customer`, not `month of date`. */
const heading = (all: Field[], by: string) => {
  const name = nameOf(charts.keys(all), by);
  if (!name) return '';
  if (by.endsWith("| date('mm/yyyy')")) return t('Mese');
  if (by.endsWith("| date('yyyy')")) return t('Anno');
  return by.endsWith('| date') ? t('Giorno') : capital(name);
};

export const axis = (by: string, more: Partial<Axis> = {}): Axis =>
  ({ by, orderBy: null, order: 'asc', first: null, others: null, total: null, name: '', comments: [], ...more });

/** A crosstab that already shows something, or `null` when there is no list. */
export function first(m: Model, band: number, groups: ops.FieldGroup[]): Partial<Item> | null {
  const start = charts.first(m, band, groups);
  if (!start) return null;
  const list = charts.listOf(m, band, start as Item);
  const all = groups.find((g) => g.list === list)?.fields ?? [];
  const group = ops.setOf(m, m.bands[band])?.groups.find((g) => g.name === m.bands[band].group);
  const free = all.filter((f) => f.path !== group?.by && f.path !== start.by);
  const across = free.find((f) => f.type === 'date') ?? free.find((f) => f.type === 'text');
  const total = ops.quoted(t('Totale'));
  const bold = boldStyle(m);
  return {
    source: start.source, head: bold, totals: bold,
    rows: [axis(start.by!, { name: heading(all, start.by!), total })],
    columns: across ? [axis(charts.keys([across])[0][0], { total })] : [],
    values: start.values!.map((v) => ({ ...v, name: capital(v.name), share: null })),
  };
}

/** The smallest bold style for plain text, if the template has one. */
function boldStyle(m: Model): string | null {
  const bold = (id: string) => m.fonts.find((f) => f.id === id)?.style.includes('bold');
  const some = m.styles.filter((s) => s.role === 'p' && bold(s.font) && s.size <= 10);
  return some.sort((a, b) => a.size - b.size)[0]?.name ?? null;
}

/** Go by something else, under its name if the old one was. */
export function setBy(o: Item, side: Side, at: number, by: string, all: Field[]) {
  const a = o[side]![at];
  if (side === 'rows' && (!a.name || isAny(a.name, () => heading(all, a.by)))) a.name = heading(all, by);
  const inner = o[side]![at + 1];
  if (inner?.total && isAny(inner.total, () => subtotal(a.by))) inner.total = subtotal(by);
  a.by = by;
}

/** What to call the total of what is inside one: "Totale Lombardia". */
const subtotal = (by: string) => (by.includes('|') ? ops.quoted(t('Totale')) : `${ops.quoted(t('Totale') + ' ')} & ${by}`);

/** One more level inside the others, by something they do not go by yet. */
export function addAxis(o: Item, side: Side, all: Field[]) {
  const taken = [...o.rows!, ...o.columns!].map((a) => a.by);
  // An amount has a row for each record, which nobody means.
  const keys = charts.keys(all.filter((f) => !f.decimals));
  const by = (keys.find(([k]) => !taken.includes(k)) ?? keys[0])?.[0];
  if (!by) return;
  const outer = o[side]!.at(-1);
  o[side]!.push(axis(by, {
    name: side === 'rows' ? heading(all, by) : '', total: outer ? subtotal(outer.by) : ops.quoted(t('Totale')),
  }));
}

export function removeAxis(o: Item, side: Side, at: number) {
  const [gone] = o[side]!.splice(at, 1);
  // The new outermost one totals everything, and no longer one of these.
  const inner = o[side]![at];
  if (inner?.total && isAny(inner.total, () => subtotal(gone.by))) {
    inner.total = at > 0 ? subtotal(o[side]![at - 1].by) : ops.quoted(t('Totale'));
  }
}

/** The number of a value, without how it prints. */
const number = (of: string) => of.replace(/\s\|\s(money|num)(\([^)]*\))?\s*$/, '');

export type Ordering = 'asc' | 'desc' | 'unsorted' | 'least' | 'most' | 'other';

/** How a level is in order, as the panel offers it. */
export function ordering(o: Item, a: Axis): Ordering {
  if (a.orderBy === null) return a.order;
  if (a.orderBy !== number(o.values![0].of)) return 'other';
  return a.order === 'desc' ? 'most' : 'least';
}

export function setOrdering(o: Item, side: Side, at: number, how: Ordering) {
  const a = o[side]![at];
  if (how === 'other') return;
  const byValue = how === 'most' || how === 'least';
  a.orderBy = byValue ? number(o.values![0].of) : null;
  a.order = how === 'most' ? 'desc' : how === 'least' ? 'asc' : how;
}

/** Measure something else; what goes in order by it still does. */
export function setMeasure(o: Item, at: number, of: string, all: Field[]) {
  const before = number(o.values![0].of);
  const v = o.values![at];
  const name = (e: string) => capital(nameOf(charts.measures(all), e) ?? '');
  const nameless = () => t('Valore {n}', { n: at + 1 });
  const given = isAny(v.name, () => name(v.of)) || isAny(v.name, nameless) || all.some((f) => capital(f.label) === v.name);
  if (!v.name || given) v.name = name(of) || nameless();
  v.of = of;
  if (at > 0) return;
  for (const a of [...o.rows!, ...o.columns!]) if (a.orderBy === before) a.orderBy = number(of);
}

export function addMeasure(o: Item, all: Field[]) {
  const taken = o.values!.map((v) => v.of);
  const [of, name] = charts.measures(all).find(([v]) => !taken.includes(v)) ?? ['count()', t('numero di righe')];
  o.values!.push({ ...charts.measure(of, capital(name)), share: null });
}

export function removeMeasure(o: Item, at: number) {
  const before = number(o.values![0].of);
  o.values!.splice(at, 1);
  const now = number(o.values![0].of);
  for (const a of [...o.rows!, ...o.columns!]) if (a.orderBy === before) a.orderBy = now;
}

/** A name for what `first` leaves out, which without a `first` is nothing. */
export function setFirst(a: Axis, n: string | null) {
  a.first = n;
  if (n === null) a.others = null;
}
