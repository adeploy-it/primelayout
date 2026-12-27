import assert from 'node:assert/strict';
import { test } from 'node:test';

import * as ops from '../src/app/ops.ts';
import * as subreports from '../src/app/subreports.ts';
import type { Band, Item, Model } from '../src/app/types.ts';

const rect = { x: 0, y: 5, w: 120, h: 10 };
const shop = {
  customers: [{ id: 7, name: 'Anna' }, { id: 9, name: 'Bruno' }],
  orders: [{ number: 1, customer: 7, date: '2026-01-02', total: 10.5 }, { number: 2, customer: 9, date: '2026-01-03', total: 20.5 }],
};
const nested = { invoices: [{ number: 1, lines: [{ item: 'A', price: 1.5 }] }, { number: 2, lines: [{ item: 'B', price: 2.5 }] }] };

const band = (more: Partial<Band> = {}): Band =>
  ({ kind: 'detail', group: null, source: null, over: null, h: 20, fill: null, when: null, comments: [], items: [], ...more });

function model(...bands: Partial<Band>[]): Model {
  return {
    version: '0.2', leading: [], meta: [], metaComments: [], trailing: [], styles: [], params: [], data: [], images: [], reports: [],
    fonts: [{ id: 'b', families: ['Inter'], style: 'bold', file: null, comments: [] }],
    page: { w: 210, h: 297, keyword: 'A4', top: 15, right: 15, bottom: 15, left: 15, comments: [] },
    bands: bands.map(band),
  };
}

/** A template with one subreport just drawn, and that subreport from inside. */
function drawn(m: Model, data: unknown): { m: Model; o: Item; inner: Model } {
  const ref = subreports.add(m, 0, rect, data);
  return { m, o: ops.at(m, ref), inner: ops.enter(m, ops.at(m, ref).report!) };
}

test('records with a list of their own are given to it whole', () => {
  const { o, inner } = drawn(model({ source: 'doc.invoices' }), nested);
  assert.deepEqual([o.kind, o.report, o.data, o.params], ['subreport', 'lines', 'row', []]);
  const detail = inner.bands.find((b) => b.kind === 'detail')!;
  assert.equal(detail.source, 'doc.lines');
  assert.deepEqual(detail.items.map((x) => x.content), ['{{ row.item }}', '{{ row.price | money }}']);
  assert.equal(detail.items.at(-1)!.align, 'right');
});

test('another list is linked by the field whose values are the same', () => {
  const { m, o, inner } = drawn(model({ source: 'doc.customers' }), shop);
  assert.deepEqual([o.report, o.data], ['orders', null]);
  assert.deepEqual(o.params, [{ name: 'customer', of: 'row.id', comments: [] }]);
  assert.deepEqual(inner.params.map((p) => [p.name, p.type]), [['customer', 'number']]);
  assert.deepEqual([inner.data[0].source, inner.data[0].where], ['doc.orders', 'row.customer = param.customer']);
  assert.equal(inner.bands.find((b) => b.kind === 'detail')!.source, 'data.orders');
  assert.deepEqual(subreports.links(m, o), [{ param: 'customer', here: 'row.id', there: 'row.customer' }]);
});

test('it starts in the style of plain text, without the field that ties it', () => {
  const m = model({ source: 'doc.customers' });
  const style = (name: string, size: number, role: string, font = 'x') =>
    ({ name, font, size, role, color: '#000000', leading: 1.25, align: 'left' as const, comments: [] });
  m.styles.push(style('title', 9, 'h1'), style('strong', 9, 'p', 'b'), style('label', 7, 'p'), style('td', 9.5, 'p'));
  m.fonts.push({ id: 'x', families: ['Inter'], style: 'regular', file: null, comments: [] });
  const { inner } = drawn(m, shop);
  const detail = inner.bands.find((b) => b.kind === 'detail')!;
  assert.deepEqual(detail.items.map((x) => x.style), ['td', 'td', 'td']);
  assert.ok(!detail.items.some((x) => x.content!.includes('customer')));
  assert.equal(inner.bands[0].items[0].font, 'b');
});

test('outside the records it prints a whole list, and without any a text', () => {
  const all = drawn(model({ kind: 'report-header' }), shop);
  assert.deepEqual([all.o.params, all.inner.data], [[], []]);
  assert.equal(all.inner.bands.find((b) => b.kind === 'detail')!.source, 'doc.customers');
  const none = drawn(model({ kind: 'report-header' }), { a: 1 });
  assert.equal(none.inner.bands[0].items[0].content, 'Sottoreport');
});

test('inside, the sheet is as wide as the box and has no margins', () => {
  const { m, o, inner } = drawn(model({ source: 'doc.customers' }), shop);
  assert.equal(ops.contentWidth(inner), 120);
  assert.equal(inner.page.left, 0);
  assert.ok(inner.bands.every((b) => b.items.every((x) => ops.bounds(x).x + ops.bounds(x).w <= 120)));
  assert.deepEqual([ops.canAdd(inner, 'page-header'), ops.canAdd(inner, 'detail')], [false, true]);
  assert.equal(ops.enter(m, null), m);
  o.w = 60;
  assert.equal(ops.contentWidth(ops.enter(m, 'orders')), 60);
});

test('what changes inside goes back where it belongs', () => {
  const { m, inner } = drawn(model({ source: 'doc.customers' }), shop);
  ops.addBand(inner, 'report-footer');
  inner.fonts = [...inner.fonts, { ...inner.fonts[0], id: 'c' }];
  inner.page.w = 1;
  ops.leave(m, inner);
  assert.equal(m.reports[0].bands.at(-1)!.kind, 'report-footer');
  assert.deepEqual([m.bands.length, m.fonts.length, m.page.w], [1, 2, 210]);
  assert.ok(!('outer' in m) && !('inside' in m));
});

test('a link can be changed, added and taken away', () => {
  const { m, o } = drawn(model({ source: 'doc.customers' }), shop);
  subreports.setThere(m, o, 'customer', 'row.number');
  assert.equal(m.reports[0].data[0].where, 'row.number = param.customer');
  subreports.addLink(m, o, ops.fields(shop)[1].fields, ops.fields(shop)[2].fields);
  assert.equal(o.params!.length, 2);
  assert.match(m.reports[0].data[0].where!, /^row\.number = param\.customer and row\.\w+ = param\.[\w-]+$/);
  subreports.removeLink(m, o, 'customer');
  assert.equal(subreports.links(m, o).length, 1);
  assert.doesNotMatch(m.reports[0].data[0].where!, /and|row\.number/);
  subreports.removeLink(m, o, subreports.links(m, o)[0].param);
  assert.deepEqual([m.reports[0].data[0].where, m.reports[0].params, o.params], [null, [], []]);
});

test('a link to a subreport without a data set makes one', () => {
  const { m, o } = drawn(model({ kind: 'report-header' }), shop);
  const [, there, here] = ops.fields(shop);
  subreports.addLink(m, o, here.fields, there.fields);
  const r = m.reports[0];
  assert.equal(r.data[0].where, `row.${r.params[0].name} = param.${r.params[0].name}`);
  assert.equal(r.bands.find((b) => b.kind === 'detail')!.source, `data.${r.data[0].name}`);
});

test('a condition that is more than links stays whole', () => {
  const { m, o } = drawn(model({ source: 'doc.customers' }), shop);
  m.reports[0].data[0].where = "row.customer = param.customer and row.note != 'a and b'";
  subreports.removeLink(m, o, 'customer');
  assert.equal(m.reports[0].data[0].where, "row.note != 'a and b'");
});

test('a parameter renamed or removed inside is so where it is given', () => {
  const { m, o } = drawn(model({ source: 'doc.customers' }), shop);
  const inner = ops.enter(m, 'orders');
  ops.renameParam(inner, 'customer', 'who');
  ops.leave(m, inner);
  assert.equal(o.params![0].name, 'who');
  assert.equal(m.reports[0].data[0].where, 'row.customer = param.who');
  const again = ops.enter(m, 'orders');
  ops.removeParam(again, 0);
  ops.leave(m, again);
  assert.deepEqual([o.params, m.reports[0].params], [[], []]);
});

test('a parameter of the report renamed is so where a subreport takes it', () => {
  const { m, o } = drawn(model({ source: 'doc.customers' }), shop);
  ops.addParam(m);
  o.params![0].of = `param.${m.params[0].name}`;
  ops.renameParam(m, m.params[0].name, 'chosen');
  assert.equal(o.params![0].of, 'param.chosen');
});

test('renaming follows, and a name that is taken is refused', () => {
  const { m, o } = drawn(model({ source: 'doc.customers' }), shop);
  subreports.add(m, 0, rect, shop);
  assert.deepEqual(m.reports.map((r) => r.name), ['orders', 'orders-2']);
  assert.equal(subreports.rename(m, 'orders', 'orders-2'), null);
  assert.equal(subreports.rename(m, 'orders', 'gli ordini'), 'gli-ordini');
  assert.equal(o.report, 'gli-ordini');
});

test('a subreport goes with the last object that shows it, and comes back with a copy', () => {
  const { m } = drawn(model({ source: 'doc.customers' }), shop);
  const clips = ops.copy(m, [{ b: 0, i: 0 }]);
  ops.paste(m, clips, 0);
  assert.equal(m.reports.length, 1);
  ops.remove(m, [{ b: 0, i: 0 }]);
  assert.equal(m.reports.length, 1);
  ops.remove(m, [{ b: 0, i: 0 }]);
  assert.equal(m.reports.length, 0);
  ops.paste(m, clips, 0);
  assert.equal(m.reports[0].name, 'orders');
});

test('one shown twice can be parted from itself', () => {
  const { m, o } = drawn(model({ source: 'doc.customers' }), shop);
  ops.paste(m, ops.copy(m, [{ b: 0, i: 0 }]), 0);
  assert.equal(subreports.uses(m, 'orders'), 2);
  subreports.part(m, o);
  assert.deepEqual([o.report, m.reports.length, subreports.uses(m, 'orders')], ['orders-2', 2, 1]);
  assert.notEqual(m.reports[0].bands, m.reports[1].bands);
});

test('one does not go inside another', () => {
  const { m } = drawn(model({ source: 'doc.customers' }), shop);
  const clips = ops.copy(m, [{ b: 0, i: 0 }]);
  const inner = ops.enter(m, 'orders');
  assert.deepEqual(ops.paste(inner, clips, 0), []);
});

test('pictures and styles used on the other side are not lost', () => {
  const { m } = drawn(model({ source: 'doc.customers' }), shop);
  const picture = () => ops.create('image', rect, { src: 'logo' });
  m.images.push({ name: 'logo', data: 'x', comments: [] });
  ops.add(m, 0, picture());
  m.bands[0].items.push(ops.create('box', rect, { style: 'td' }));
  const inner = ops.enter(m, 'orders');
  const r = ops.add(inner, 0, picture());
  ops.remove(inner, [r]);
  ops.leave(m, inner);
  assert.equal(m.images.length, 1);
  assert.ok(ops.styleUsed(inner, 'td'));
  ops.renameStyle(inner, 'td', 'cell');
  assert.equal(m.bands[0].items.at(-1)!.style, 'cell');
});

test('it has a name in the tree', () => {
  const { o } = drawn(model({ source: 'doc.customers' }), shop);
  assert.equal(ops.itemName(o), 'Sottoreport: orders');
});

test('showing another keeps only the parameters it has', () => {
  const { m, o } = drawn(model({ source: 'doc.customers' }), shop);
  m.reports.push({ name: 'notes', params: [], data: [], bands: [], comments: [] });
  subreports.show(m, o, 'notes');
  assert.deepEqual([o.report, o.params, m.reports.length], ['notes', [], 2]);
});
