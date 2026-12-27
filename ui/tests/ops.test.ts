import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { Item, Model } from '../src/app/types.ts';
import * as ops from '../src/app/ops.ts';

const box = (x: number, y: number, w: number, h: number, content = ''): Item => ({
  kind: 'box', x, y, w, h, content, grow: false, when: null, comments: [],
});

function model(...bands: Partial<Model['bands'][number]>[]): Model {
  return {
    version: '0.2', leading: [], meta: [], metaComments: [], trailing: [],
    fonts: [{ id: 'body', families: ['Inter', 'Arial'], style: 'regular', file: null, comments: [] }],
    styles: [{ name: 'td', font: 'body', size: 9, color: '#000000', leading: 1.25, align: 'left', role: 'p', comments: [] }],
    page: { w: 210, h: 297, keyword: 'A4', top: 15, right: 15, bottom: 15, left: 15, comments: [] },
    params: [], data: [], images: [], reports: [],
    bands: bands.map((b) => ({
      kind: 'detail', group: null, source: null, over: null, h: 20, fill: null, when: null, comments: [], items: [], ...b,
    })),
  };
}

test('sections show in printing order, whatever order the file has', () => {
  const m = model({ kind: 'page-footer', h: 8 }, { kind: 'detail', h: 6 }, { kind: 'report-header', h: 30 });
  const shown = ops.sheet(m).map((s) => [s.band, s.top]);
  assert.deepEqual(shown, [[2, 0], [1, 30], [0, 36]]);
});

test('dropping an object over another section moves it there', () => {
  const m = model({ kind: 'report-header', h: 30, items: [box(0, 5, 40, 5), box(0, 20, 40, 5)] }, { h: 10 });
  const refs = ops.move(m, [{ b: 0, i: 0 }], 10, 27);
  assert.deepEqual(refs, [{ b: 1, i: 0 }]);
  assert.equal(m.bands[0].items.length, 1);
  assert.equal(m.bands[1].items[0].x, 10);
  assert.equal(m.bands[1].items[0].y, 2);
});

test('an object that does not fit makes its section taller, never leaves it', () => {
  const m = model({ h: 10, items: [box(0, 0, 40, 8)] });
  ops.move(m, [{ b: 0, i: 0 }], 0, 6);
  assert.equal(m.bands[0].items[0].y, 6);
  assert.equal(m.bands[0].h, 14);
  ops.move(m, [{ b: 0, i: 0 }], 0, -50);
  assert.equal(m.bands[0].items[0].y, 0);
});

test('objects moved together keep their distances at the edge', () => {
  const m = model({ h: 30, items: [box(0, 2, 10, 5), box(0, 10, 10, 5)] });
  ops.move(m, [{ b: 0, i: 0 }, { b: 0, i: 1 }], 0, -5);
  assert.deepEqual(m.bands[0].items.map((o) => o.y), [0, 8]);
});

test('an object is never dropped into a flowing section', () => {
  const m = model({ kind: 'report-header', h: 10, items: [box(0, 0, 10, 5)] }, { h: null, items: [] });
  assert.deepEqual(ops.move(m, [{ b: 0, i: 0 }], 0, 14), [{ b: 0, i: 0 }]);
  assert.deepEqual([m.bands[0].items[0].y, m.bands[0].h], [5, 10]);
});

test('aligning follows the first object selected', () => {
  const m = model({ h: 40, items: [box(0, 0, 10, 5), box(50, 10, 30, 8), box(90, 20, 10, 5)] });
  const refs = [{ b: 0, i: 1 }, { b: 0, i: 0 }];
  ops.align(m, refs, 'right');
  assert.equal(m.bands[0].items[0].x, 70);
  ops.align(m, refs, 'width');
  assert.equal(m.bands[0].items[0].w, 30);
});

test('distributing leaves equal gaps', () => {
  const m = model({ h: 40, items: [box(0, 0, 10, 5), box(12, 0, 20, 5), box(90, 0, 10, 5)] });
  ops.align(m, [0, 1, 2].map((i) => ({ b: 0, i })), 'gaps-x');
  assert.equal(m.bands[0].items[1].x, 40);
});

test('edges near another edge snap to it, otherwise to the grid', () => {
  assert.deepEqual(ops.snap([10.3, 50.3], [0, 50], 1), { by: -0.3, at: 50 });
  const free = ops.snap([10.3, 40.3], [0, 90], 1);
  assert.deepEqual([free.by, free.at], [0.2, null]);
});

test('resizing cannot turn an object inside out', () => {
  const o = box(10, 10, 20, 10);
  ops.resize(o, 'w', 50, 0);
  assert.ok(o.w! >= 1 && Math.abs(o.x! + o.w! - 30) < 1e-9);
  const line: Item = { kind: 'line', x: 0, y: 0, x2: 10, y2: 0, stroke: 1, color: '#000000', grow: false, when: null, comments: [] };
  ops.resize(line, 'end', 5, 3);
  assert.deepEqual([line.x2, line.y2], [15, 3]);
});

test('pasting offsets the copies and selects them', () => {
  const m = model({ h: 20, items: [box(0, 0, 10, 5, 'a')] });
  const refs = ops.paste(m, ops.copy(m, [{ b: 0, i: 0 }]), null);
  assert.deepEqual(refs, [{ b: 0, i: 1 }]);
  assert.deepEqual([m.bands[0].items[1].x, m.bands[0].items[1].y], [2, 2]);
});

const DATA = { number: 'A', date: '2026-08-28', seller: { name: 'X' }, lines: [{ sku: 'S', qty: 4, price: 55.5 }, { note: 'n' }] };

test('fields come from the data, lists apart', () => {
  const f = ops.fields(DATA);
  assert.deepEqual(f.map((g) => g.list), [null, 'doc.lines']);
  assert.deepEqual(f[0].fields.map((x) => x.path), ['doc.number', 'doc.date', 'doc.seller.name']);
  assert.deepEqual(f[1].fields.map((x) => [x.path, x.type]), [['row.sku', 'text'], ['row.qty', 'number'], ['row.price', 'number'], ['row.note', 'text']]);
});

test('decimals are read from the text, where 55.0 is not 55', () => {
  const text = '{"a": 1, "lines": [{"price": 55.0, "qty": 4, "x\\"y": -2.50}]}';
  const f = ops.fields(JSON.parse(text), text);
  assert.deepEqual(f.flatMap((g) => g.fields).map((x) => x.decimals), [false, true, false, true]);
});

test('a new text looks like its neighbours', () => {
  const m = model({ items: [{ ...box(0, 0, 1, 1), style: 'td' }, { ...box(0, 0, 1, 1), style: 'td' }, box(0, 0, 1, 1)] }, {});
  assert.equal(ops.usualStyle(m, 0), 'td');
  assert.equal(ops.usualStyle(m, 1), null);
});

test('keys that are not plain words are quoted', () => {
  const f = ops.fields({ 'Codice cliente': 1, a: { "l'ora": 2 } });
  assert.deepEqual(f[0].fields.map((x) => x.path), ["doc['Codice cliente']", 'doc.a["l\'ora"]']);
});

test('a list field sets up the section it lands in', () => {
  const m = model({ kind: 'detail' }, { kind: 'report-footer' }, { kind: 'report-header' });
  const price = ops.fields(DATA)[1].fields[2];
  assert.equal(ops.contentFor(m, 0, price), '{{ row.price | money }}');
  assert.equal(m.bands[0].source, 'doc.lines');
  assert.equal(ops.contentFor(m, 1, price), '{{ sum(row.price) | money }}');
  assert.equal(m.bands[1].over, 'doc.lines');
  assert.equal(ops.contentFor(m, 2, price), '{{ doc.lines[0].price | money }}');
});

test('the format of a single field can be read and changed', () => {
  assert.deepEqual(ops.format("{{ row.a & ' | ' | money(3) }}"), { expr: "row.a & ' | '", filter: 'money(3)' });
  assert.equal(ops.format('Totale {{ row.a }}'), null);
  assert.equal(ops.withFormat('{{ row.a | money }}', 'date'), '{{ row.a | date }}');
  assert.equal(ops.withFormat('{{ row.a | money }}', ''), '{{ row.a }}');
});

test('bold asks for a face of the same family, once', () => {
  const m = model({});
  const id = ops.face(m, ['Inter', 'Arial'], 'bold');
  assert.equal(ops.face(m, ['Inter', 'Arial'], 'bold'), id);
  assert.equal(m.fonts.length, 2);
  assert.equal(ops.face(m, ['Inter', 'Arial'], 'regular'), 'body');
});

test('renaming a style renames it where it is used', () => {
  const m = model({ items: [{ ...box(0, 0, 1, 1), style: 'td' }] });
  ops.renameStyle(m, 'td', 'riga');
  assert.equal(m.bands[0].items[0].style, 'riga');
  assert.equal(m.styles[0].name, 'riga');
});

// ------------------------------------------------- data sets, groups, parameters

const SALES = { sales: [{ region: 'Veneto', date: '2026-01-02', year: 2026, amount: 10.5 }] };
const [, SOLD] = ops.fields(SALES);
const field = (name: string) => SOLD.fields.find((f) => f.path === `row.${name}`)!;

/** A detail that lists the sales, and a footer that totals them. */
const sold = () => model(
  { kind: 'detail', source: 'doc.sales', h: 5, items: [{ ...box(150, 0, 30, 5, '{{ row.amount | money }}'), style: 'td', align: 'right' }] },
  { kind: 'report-footer', over: 'doc.sales' },
);

test('grouping a list makes a data set of it, everywhere it is used', () => {
  const m = sold();
  const set = ops.dataSet(m, 'doc.sales');
  assert.equal(ops.dataSet(m, 'doc.sales'), set, 'once');
  assert.deepEqual([m.data.length, m.data[0].name, m.data[0].source], [1, 'sales', 'doc.sales']);
  assert.deepEqual([m.bands[0].source, m.bands[1].over], ['data.sales', 'data.sales']);
  // Fields of the list still belong to the section.
  assert.equal(ops.listOf(m, m.bands[0]), 'doc.sales');
  assert.equal(ops.contentFor(m, 0, field('region')), '{{ row.region }}');
  assert.equal(ops.contentFor(m, 1, field('amount')), '{{ sum(row.amount) | money }}');
  assert.equal(m.bands[1].over, 'data.sales');
});

test('a list of a new report goes to the detail that has none', () => {
  const m = model({ kind: 'detail' });
  ops.dataSet(m, 'doc.sales');
  assert.equal(m.bands[0].source, 'data.sales');
});

test('a group comes with its header and its totals', () => {
  const m = sold();
  const set = ops.dataSet(m, 'doc.sales');
  ops.addGroup(m, set, field('region'));
  ops.addGroup(m, set, field('date'), 'month');
  assert.deepEqual(m.data[0].groups.map((g) => [g.name, g.by, g.order]), [
    ['region', 'row.region', 'asc'], ['date', "row.date | date('yyyy-mm')", 'asc'],
  ]);
  const names = ops.sheet(m).map((s) => ops.bandName(m, s.band));
  assert.deepEqual(names, ['Testata region', 'Testata date', 'Dettaglio', 'Piè date', 'Piè region', 'Piè report']);
  const texts = (kind: string, group: string) => m.bands.find((b) => b.kind === kind && b.group === group)!.items.map((o) => o.content);
  assert.deepEqual(texts('group-header', 'region'), ['{{ row.region }}']);
  assert.deepEqual(texts('group-header', 'date'), ["{{ row.date | date('mm/yyyy') }}"]);
  const foot = m.bands.find((b) => b.kind === 'group-footer' && b.group === 'region')!;
  assert.deepEqual(foot.items.map((o) => [o.content, o.x, o.w]), [
    ['Totale {{ row.region }}', 0, 80], ['{{ sum(row.amount) | money }}', 150, 30],
  ]);
  // A second group on the same field needs another name.
  ops.addGroup(m, set, field('region'));
  assert.equal(m.data[0].groups[2].name, 'region-2');
});

test('a field put in a group section is totalled, unless it makes the group', () => {
  const m = sold();
  const set = ops.dataSet(m, 'doc.sales');
  ops.addGroup(m, set, field('year'));
  const at = m.bands.findIndex((b) => b.kind === 'group-footer');
  assert.equal(ops.contentFor(m, at, field('amount')), '{{ sum(row.amount) | money }}');
  assert.equal(ops.contentFor(m, at, field('year')), '{{ row.year }}');
  assert.equal(ops.contentFor(m, at, field('region')), '{{ row.region }}');
});

test('removing a group removes its sections, moving it reorders them', () => {
  const m = sold();
  const set = ops.dataSet(m, 'doc.sales');
  ops.addGroup(m, set, field('region'));
  ops.addGroup(m, set, field('year'));
  ops.moveUp(m.data[0].groups, 1);
  assert.deepEqual(ops.sheet(m).map((s) => m.bands[s.band].group), ['year', 'region', null, 'region', 'year', null]);
  ops.removeGroup(m, set, 0);
  assert.deepEqual(m.bands.map((b) => b.group).filter(Boolean), ['region', 'region']);
});

test('a condition is written for whoever does not write formulas', () => {
  assert.equal(ops.condition(field('amount'), '>=', '10,5'), 'row.amount >= 10.5');
  assert.equal(ops.condition(field('region'), '=', "Valle d'Aosta"), "row.region = 'Valle d\\'Aosta'");
  assert.equal(ops.condition(field('region'), '=', '007'), "row.region = '007'");
  assert.equal(ops.condition(field('amount'), '>', 'param.min'), 'row.amount > param.min');
  assert.equal(ops.condition(field('date'), '>=', '2026-01-31'), "row.date >= '2026-01-31'");
  assert.equal(ops.both(null, 'a = 1'), 'a = 1');
  assert.equal(ops.both('a or b', 'c = 1'), '(a or b) and c = 1');
  assert.equal(ops.both('a = 1', 'c = 1'), 'a = 1 and c = 1');
});

test('renaming a parameter renames it wherever it is used', () => {
  const m = sold();
  ops.dataSet(m, 'doc.sales');
  ops.addParam(m);
  ops.addParam(m);
  assert.deepEqual(m.params.map((p) => p.name), ['parametro-1', 'parametro-2']);
  m.params[0].name = 'min';
  m.data[0].where = 'row.amount >= param.min and param.min-2';
  m.bands[0].items[0].content = 'da {{ param.min | money }}';
  m.meta = [['title', '{{ param.min }}']];
  assert.equal(ops.renameParam(m, 'min', 'Soglia minima'), true);
  assert.equal(m.params[0].name, 'Soglia-minima');
  assert.equal(m.data[0].where, 'row.amount >= param.Soglia-minima and param.min-2');
  assert.equal(m.bands[0].items[0].content, 'da {{ param.Soglia-minima | money }}');
  assert.equal(m.meta[0][1], '{{ param.Soglia-minima }}');
  assert.equal(ops.renameParam(m, 'Soglia-minima', 'parametro-2'), false);
});

// ------------------------------------------------------------- pictures, codes

const rect = { x: 0, y: 0, w: 30, h: 20 };
const PNG = 'iVBORw0KGgoAAAANSUhEUg';
const JPEG = '/9j/4AAQSkZJRg';

test('a picture is kept once, under a name of its own', () => {
  const m = model({});
  assert.equal(ops.addImage(m, 'Logo nuovo.png', PNG), 'Logo-nuovo');
  assert.equal(ops.addImage(m, 'altro.png', PNG), 'Logo-nuovo');
  assert.equal(ops.addImage(m, 'Logo nuovo.jpg', JPEG), 'Logo-nuovo-2');
  assert.deepEqual(m.images.map((i) => i.data), [PNG, JPEG]);
});

test('a new picture takes the place of the old one, which goes when nothing shows it', () => {
  const m = model({ h: 30 });
  const a = ops.add(m, 0, ops.create('image', rect));
  const b = ops.add(m, 0, ops.create('image', rect, { content: '{{ row.photo }}' }));
  ops.setPicture(m, [a, b], 'uno.png', PNG);
  assert.deepEqual([ops.at(m, b).src, ops.at(m, b).content], ['uno', '']);
  ops.setPicture(m, [a], 'due.jpg', JPEG);
  assert.deepEqual(m.images.map((i) => i.name), ['uno', 'due']);
  ops.setPicture(m, [b], 'due.jpg', JPEG);
  assert.deepEqual(m.images.map((i) => i.name), ['due']);
});

test('a picture from the data lets go of the one in the template', () => {
  const m = model({ h: 30 });
  const a = ops.add(m, 0, ops.create('image', rect));
  ops.setPicture(m, [a], 'uno.png', PNG);
  ops.pictureFrom(m, [a], '{{ row.photo }}');
  assert.deepEqual([ops.at(m, a).src, ops.at(m, a).content, m.images.length], [null, '{{ row.photo }}', 0]);
});

test('removing the last object that shows a picture removes it, and pasting brings it back', () => {
  const m = model({ h: 30 });
  const a = ops.add(m, 0, ops.create('image', rect));
  ops.setPicture(m, [a], 'uno.png', PNG);
  const clips = ops.copy(m, [a]);
  ops.remove(m, [a]);
  assert.equal(m.images.length, 0);
  // Another picture took the name meanwhile.
  ops.addImage(m, 'uno', JPEG);
  const [r] = ops.paste(m, clips, null);
  assert.equal(ops.at(m, r).src, 'uno-2');
  assert.equal(m.images[1].data, PNG);
});

test('removing a section removes the pictures only it showed', () => {
  const m = model({ h: 30 }, { h: 30 });
  ops.setPicture(m, [ops.add(m, 0, ops.create('image', rect))], 'uno.png', PNG);
  ops.setPicture(m, [ops.add(m, 1, ops.create('image', rect))], 'due.jpg', JPEG);
  ops.removeBand(m, 0);
  assert.deepEqual([m.bands.length, m.images.map((i) => i.name)], [1, ['due']]);
});

test('a box takes the shape of its picture, within the sheet', () => {
  const o = ops.create('image', { x: 170, y: 0, w: 40, h: 30 });
  ops.shape(o, 400, 100);
  assert.deepEqual([o.w, o.h], [40, 10]);
  ops.shape(o, 100, 1000);
  assert.deepEqual([o.w, o.h], [6, 60]);
});

test('pictures and codes move and resize like any object', () => {
  const m = model({ h: 30 });
  const a = ops.add(m, 0, ops.create('image', rect));
  const b = ops.add(m, 0, ops.create('barcode', rect));
  ops.move(m, [a, b], 5, 5);
  assert.deepEqual(m.bands[0].items.map((o) => [o.x, o.y]), [[5, 5], [5, 5]]);
  assert.deepEqual(m.bands[0].items.map(ops.itemName), ['Immagine', 'Codice a barre: 123456']);
});

test('a code changes shape with its type, and keeps a value it can hold', () => {
  const o = ops.create('barcode', { x: 0, y: 0, w: 50, h: 15 }, { caption: true });
  ops.setSymbology(o, 'qr');
  assert.deepEqual([o.type, o.w, o.h, o.content], ['qr', 25, 25, '123456']);
  ops.setSymbology(o, 'ean13');
  assert.deepEqual([o.type, o.w, o.h, o.content], ['ean13', 50, 15, '123456789012']);
  o.content = '{{ row.ean }}';
  ops.setSymbology(o, 'ean8');
  assert.deepEqual([o.w, o.content], [50, '{{ row.ean }}']);
});

test('a field that holds a picture is known as one', () => {
  const [, rows] = ops.fields({ items: [{ a: PNG, b: `data:image/jpeg;base64,${JPEG}`, c: 'iVB' }, { c: '' }] });
  assert.deepEqual(rows.fields.map((f) => f.type), ['image', 'image', 'text']);
});

test('what a picture is, by its first letters', () => {
  assert.equal(ops.pictureUrl(PNG), `data:image/png;base64,${PNG}`);
  assert.equal(ops.pictureUrl(JPEG), `data:image/jpeg;base64,${JPEG}`);
  assert.equal(ops.pictureUrl(`data:image/png;base64,${PNG}`), `data:image/png;base64,${PNG}`);
  assert.equal(ops.pictureUrl('https://example.com/a.png'), null);
  assert.equal(ops.pictureUrl(''), null);
});

test('a description is typed as text, and is a formula only when it has to be', () => {
  assert.equal(ops.quoted("L'arco \\ sera"), "'L\\'arco \\\\ sera'");
  assert.equal(ops.literal(ops.quoted("L'arco \\ sera")), "L'arco \\ sera");
  assert.equal(ops.literal('row.name'), null);
  assert.equal(ops.literal("'a' & 'b'"), null);
  assert.equal(ops.literal('"Marchio"'), 'Marchio');
});

test('a description follows a renamed parameter', () => {
  const m = model({ h: 30 });
  ops.addParam(m);
  ops.add(m, 0, ops.create('image', rect, { alt: 'param.parametro-1' }));
  ops.renameParam(m, 'parametro-1', 'zona');
  assert.equal(m.bands[0].items[0].alt, 'param.zona');
});

test('a copy of the template to edit shares its pictures', () => {
  const m = model({ items: [box(0, 0, 1, 1)] });
  ops.addImage(m, 'uno', PNG);
  const c = ops.clone(m);
  assert.deepEqual(c, m);
  c.images[0].name = 'due';
  c.bands[0].items[0].x = 9;
  assert.deepEqual([m.images[0].name, m.bands[0].items[0].x], ['uno', 0]);
});

// ----------------------------------------------------- totals without formulas

test('a number becomes a total, and back, without writing formulas', () => {
  assert.deepEqual(ops.calc('row.amount'), { how: 'value', path: 'row.amount', rows: '' });
  assert.deepEqual(ops.calc("sum(row['Importo netto'], group.region)"), { how: 'sum', path: "row['Importo netto']", rows: 'group.region' });
  assert.deepEqual(ops.calc('row.a * (row.b + 1)'), { how: 'value', path: 'row.a * (row.b + 1)', rows: '' });
  assert.deepEqual(ops.calc("sum(if(row.a = ',)', 1, row.b), doc.x)"), { how: 'sum', path: "if(row.a = ',)', 1, row.b)", rows: 'doc.x' });
  assert.equal(ops.calc('sum(row.a) + sum(row.b)'), null);
  assert.equal(ops.calc('doc.a'), null);
  assert.equal(ops.calc('sum(row.a) / 2'), null);
  assert.equal(ops.calc('sum(row.a'), null);
  assert.equal(ops.calc('row.a)'), null);
  for (const e of ['row.amount', 'running(row.amount)', 'avg(row.a.b, data.sales)']) assert.equal(ops.calcText(ops.calc(e)!), e);
  assert.equal(ops.calcText({ how: 'value', path: 'row.a', rows: 'group.x' }), 'row.a');
});

test('what a total can go through depends on the section', () => {
  const m = sold();
  const set = ops.dataSet(m, 'doc.sales');
  ops.addGroup(m, set, field('region'));
  ops.addGroup(m, set, field('year'));
  const values = (b: number) => ops.calcRows(m, b).map(([v]) => v);
  const at = (kind: string, group: string) => m.bands.findIndex((b) => b.kind === kind && b.group === group);
  assert.deepEqual(values(0), ['', 'group.region', 'group.year']);
  assert.deepEqual(values(1), ['']);
  assert.deepEqual(values(at('group-footer', 'region')), ['', 'data.sales']);
  assert.deepEqual(values(at('group-footer', 'year')), ['', 'group.region', 'data.sales']);
});

test('a page header carries over what the pages before it printed', () => {
  const m = model({ kind: 'page-header', h: 10 }, { kind: 'detail', source: 'doc.sales' });
  assert.equal(ops.contentFor(m, 0, field('amount')), '{{ running(row.amount) | money }}');
  assert.equal(m.bands[0].over, 'doc.sales');
});

test('groups go by their total, the largest first', () => {
  const m = sold();
  const set = ops.dataSet(m, 'doc.sales');
  ops.addGroup(m, set, field('region'));
  const g = m.data[set].groups[0];
  assert.deepEqual([g.orderBy, g.first], [null, null]);
  ops.orderGroups(g, 'sum(row.amount)');
  assert.deepEqual([g.orderBy, g.order], ['sum(row.amount)', 'desc']);
  ops.orderGroups(g, '');
  assert.deepEqual([g.orderBy, g.order], [null, 'asc']);
  const all = ops.measures(SOLD.fields).map(([v]) => v);
  assert.deepEqual(all.slice(-1), ['count()']);
  assert.ok(all.includes('sum(row.amount)') && !all.includes('sum(row.region)'));
});

test('how many groups to keep is a number or a parameter', () => {
  assert.equal(ops.howMany(' 10 '), '10');
  assert.equal(ops.howMany('param.top'), 'param.top');
  assert.equal(ops.howMany(''), null);
  for (const bad of ['0', '-1', '2,5', 'dieci']) assert.equal(ops.howMany(bad), undefined, bad);
});

test('totals over a group survive it', () => {
  const m = sold();
  const set = ops.dataSet(m, 'doc.sales');
  ops.addGroup(m, set, field('region'));
  m.bands[0].items[0].content = '{{ running(row.amount, group.region) | money }}';
  ops.removeGroup(m, set, 0);
  assert.equal(m.bands[0].items[0].content, '{{ running(row.amount) | money }}');
});
