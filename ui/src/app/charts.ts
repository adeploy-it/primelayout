// What the designer knows about charts: how to start one from the data, and
// what goes with each type.

import { isAny, t } from './i18n.ts';
import * as ops from './ops.ts';
import type { ChartKind, Field, Item, Measure, Model } from './types.ts';

/** The engine's own colours, in the order it gives them (`chart.rs`). */
export const COLORS = ['#257de0', '#f47230', '#00b894', '#f2a600', '#ee7fac', '#008a17', '#6a4ce2', '#ec4647'];

export const isRound = (o: Item) => o.type === 'pie' || o.type === 'donut';
export const canStack = (o: Item) => !isRound(o) && o.type !== 'line';

/** The list a chart goes through, or `null` for one of a section without any. */
export function listOf(m: Model, band: number, o: Item): string | null {
  const b = m.bands[band];
  return o.source ? ops.listAt(m, o.source) : ops.listOf(m, { ...b, source: b.source ?? b.over });
}

/** The records a chart can go through, starting with those its section is on. */
export function sources(m: Model, band: number, lists: string[]): [string, string][] {
  const b = m.bands[band];
  const own: [string, string][] = [];
  if (b.group !== null) own.push(['', t('righe del gruppo {group}', { group: b.group })]);
  else if (b.over !== null) own.push(['', t('righe dei totali della sezione')]);
  return [
    ...own,
    ...m.data.map((d) => [`data.${d.name}`, t('{name} (filtro e gruppi)', { name: d.name })] as [string, string]),
    ...lists.map((l) => [l, ops.listName(l)] as [string, string]),
  ];
}

/** What makes a column or a slice: each field, and for dates longer spans too. */
export function keys(all: Field[]): [string, string][] {
  return all.filter((f) => f.type !== 'image').flatMap((f): [string, string][] => f.type !== 'date'
    ? [[f.path, f.label]]
    : [
      [`${f.path} | date('mm/yyyy')`, t('mese di {label}', { label: f.label })], [`${f.path} | date('yyyy')`, t('anno di {label}', { label: f.label })],
      [`${f.path} | date`, t('giorno di {label}', { label: f.label })],
    ]);
}

/** What can be measured, with the format that suits it. */
export function measures(all: Field[]): [string, string][] {
  const numbers = all.filter((f) => f.type === 'number');
  const of = (how: string, name: (label: string) => string) =>
    numbers.map((f) => [`${how}(${f.path})${filter(f)}`, name(f.label)] as [string, string]);
  return [
    ...of('sum', (label) => t('totale di {label}', { label })), ['count()', t('numero di righe')],
    ...of('avg', (label) => t('media di {label}', { label })), ...of('min', (label) => t('minimo di {label}', { label })),
    ...of('max', (label) => t('massimo di {label}', { label })),
  ];
}

/** Cents say little on a chart. */
const filter = (f: Field) => (f.decimals ? ' | money(0)' : '');

export const measure = (of: string, name = ''): Measure => ({ of, name, comments: [] });

/** A chart that already shows something, or `null` when there is no list. */
export function first(m: Model, band: number, groups: ops.FieldGroup[]): Partial<Item> | null {
  const lists = groups.filter((g) => g.list !== null && g.fields.length);
  const [source] = sources(m, band, lists.map((g) => g.list!))[0] ?? [];
  if (source === undefined) return null;
  const list = listOf(m, band, { source: source || null } as Item);
  const all = lists.find((g) => g.list === list)?.fields;
  if (!all) return null;
  // Inside a group its own key is the same for every record.
  const group = ops.setOf(m, m.bands[band])?.groups.find((g) => g.name === m.bands[band].group);
  const free = all.filter((f) => f.path !== group?.by);
  const by = free.find((f) => f.type === 'text') ?? free.find((f) => f.type === 'date') ?? free[0] ?? all[0];
  const [key, name] = keys([by])[0] ?? [by.path, by.label];
  const amount = all.find((f) => f.decimals) ?? all.find((f) => f.type === 'number' && f !== by);
  const [of, what] = measures(amount ? [amount] : [])[0];
  return { source: source || null, by: key, values: [measure(of, amount?.label ?? '')], content: titled(what, name) };
}

const titled = (what: string, by: string) => capital(t('{what} per {by}', { what, by }));

/** Change a chart, and with it the title it was given, unless someone wrote another. */
export function change(o: Item, all: Field[], f: (o: Item) => void) {
  const name = (of: [string, string][], e: string) => of.find(([v]) => v === e)?.[1] ?? '';
  const title = () => {
    const [what, by] = [name(measures(all), o.values![0].of), name(keys(all), o.by!)];
    return what && by ? titled(what, by) : null;
  };
  const given = isAny(o.content, title);
  f(o);
  if (given) o.content = title() ?? o.content;
}

/** Measure something else, under its name if the old one was. */
export function setMeasure(o: Item, at: number, of: string, all: Field[]) {
  const v = o.values![at];
  const name = (e: string) => measures(all).find(([x]) => x === e)?.[1];
  const nameless = () => t('Valore {n}', { n: at + 1 });
  if (!v.name || isAny(v.name, () => name(v.of)) || isAny(v.name, nameless)) v.name = name(of) ?? nameless();
  v.of = of;
}

const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** Change the type, letting go of what the new one cannot show. */
export function setKind(o: Item, type: ChartKind) {
  o.type = type;
  if (isRound(o)) {
    o.series = null;
    o.values = o.values!.slice(0, 1);
  }
  if (!canStack(o)) o.stacked = o.percent = false;
}

/** One series for each thing, which takes the place of several values. */
export function setSeries(o: Item, by: string | null) {
  o.series = by;
  if (by) o.values = o.values!.slice(0, 1);
}

export function setFirst(o: Item, n: string | null) {
  o.first = n;
  if (n === null) o.others = null;
}

/** Colours go by position: one changed keeps those before it as they are. */
export function setColor(o: Item, at: number, color: string | null) {
  const all = COLORS.map((c, i) => o.colors?.[i] ?? c);
  all[at] = color ?? COLORS[at];
  while (all.length && all[all.length - 1] === COLORS[all.length - 1]) all.pop();
  o.colors = all;
}

/** How many colours to offer: one for each value, or a few to go by. */
export function colorsOf(o: Item): number {
  if (!isRound(o) && !o.series) return o.values!.length;
  return Math.min(COLORS.length, Math.max(3, o.colors!.length + 1));
}

/** All that decides how a chart comes out, but where it is. */
export function looks(o: Item): string {
  const { x, y, when, comments, grow, ...rest } = o;
  return JSON.stringify(rest);
}

/** A chart as the engine draws it, in millimetres. */
export interface Drawing {
  shapes: { d: string; fill: string; opacity: number; stroke: string; width: number }[];
  labels: { x: number; y: number; up: boolean; text: string; font: string; size: number; color: string }[];
  w: number;
  h: number;
  /** How tall all of a crosstab is, whatever its box holds. */
  tall?: number;
}

/** A subreport as the engine draws it. */
export interface Sheet {
  svg: string;
  /** How tall all of it is; `null` when it is longer than a page. */
  tall: number | null;
}
