import assert from 'node:assert/strict';
import { test } from 'node:test';

import * as charts from '../src/app/charts.ts';
import * as ops from '../src/app/ops.ts';
import type { Band, Item, Model } from '../src/app/types.ts';

const rect = { x: 0, y: 0, w: 100, h: 60 };
const data = { title: 'x', sales: [{ date: '2026-01-02', region: 'Nord', agent: 'Rossi', qty: 2, amount: 10.5 }] };
const groups = ops.fields(data);

function model(band: Partial<Band>): Model {
  return {
    version: '0.2', leading: [], meta: [], metaComments: [], trailing: [], fonts: [], styles: [], params: [], data: [], images: [], reports: [],
    page: { w: 210, h: 297, keyword: 'A4', top: 15, right: 15, bottom: 15, left: 15, comments: [] },
    bands: [{ kind: 'report-header', group: null, source: null, over: null, h: 20, fill: null, when: null, comments: [], items: [], ...band }],
  };
}

const chart = (more: Partial<Item> = {}) => ops.create('chart', rect, { by: 'row.region', values: [charts.measure('count()')], ...more });

test('a new chart shows an amount by a name, and makes room for itself', () => {
  const m = model({});
  const o = ops.create('chart', rect, charts.first(m, 0, groups)!);
  assert.deepEqual([o.source, o.by, o.values![0].of, o.content], ['doc.sales', 'row.region', 'sum(row.amount) | money(0)', 'Totale di amount per region']);
  ops.add(m, 0, o);
  assert.equal(m.bands[0].h, 60);
  assert.equal(ops.itemName(o), 'Grafico: Totale di amount per region');
});

test('in a group it is of the group, by something else', () => {
  const m = model({ kind: 'group-footer', group: 'region' });
  m.data.push({ name: 'sales', source: 'doc.sales', where: null, sort: [], comments: [], groups: [
    { name: 'region', by: 'row.region', order: 'asc', orderBy: null, first: null, together: false, repeat: false, newPage: false },
  ] });
  const c = charts.first(m, 0, groups)!;
  assert.deepEqual([c.source, c.by], [null, 'row.agent']);
  assert.equal(charts.sources(m, 0, ['doc.sales'])[0][1], 'righe del gruppo region');
});

test('without a list there is nothing to chart', () => {
  assert.equal(charts.first(model({}), 0, ops.fields({ a: 1 })), null);
});

test('dates go by month and year as well', () => {
  const names = charts.keys(groups[1].fields).map(([, name]) => name);
  assert.deepEqual(names, ['mese di date', 'anno di date', 'giorno di date', 'region', 'agent', 'qty', 'amount']);
});

test('a type lets go of what it cannot show', () => {
  const o = chart({ stacked: true, values: [charts.measure('count()'), charts.measure('sum(row.qty)')] });
  charts.setKind(o, 'line');
  assert.deepEqual([o.stacked, o.values!.length], [false, 2]);
  charts.setKind(o, 'pie');
  assert.equal(o.values!.length, 1);
  const s = chart();
  charts.setSeries(s, 'row.agent');
  charts.setKind(s, 'donut');
  assert.equal(s.series, null);
});

test('others go with the first ones', () => {
  const o = chart({ others: "'Altri'" });
  charts.setFirst(o, '3');
  assert.equal(o.others, "'Altri'");
  charts.setFirst(o, null);
  assert.equal(o.others, null);
});

test('one colour changed leaves the others as they are', () => {
  const o = chart({ series: 'row.agent' });
  assert.equal(charts.colorsOf(o), 3);
  charts.setColor(o, 2, '#112233');
  assert.deepEqual(o.colors, [charts.COLORS[0], charts.COLORS[1], '#112233']);
  assert.equal(charts.colorsOf(o), 4);
  charts.setColor(o, 2, null);
  assert.deepEqual(o.colors, []);
});

test('charts follow a list into its data set, and a parameter into its new name', () => {
  const m = model({ items: [chart({ source: 'doc.sales', first: 'param.top', values: [charts.measure('sum(row.amount) * param.top', '{{ param.top }}')] })] });
  m.params.push({ name: 'top', type: 'number', label: null, default: '3', comments: [] });
  ops.dataSet(m, 'doc.sales');
  ops.renameParam(m, 'top', 'quanti');
  const o = m.bands[0].items[0];
  assert.deepEqual([o.source, o.first, o.values![0].of, o.values![0].name], ['data.sales', 'param.quanti', 'sum(row.amount) * param.quanti', '{{ param.quanti }}']);
});

test('how a chart looks does not depend on where it is', () => {
  assert.equal(charts.looks(chart()), charts.looks(chart({ x: 50, when: 'true' })));
  assert.notEqual(charts.looks(chart()), charts.looks(chart({ labels: false })));
});

test('the title follows what the chart shows, until someone writes one', () => {
  const all = groups[1].fields;
  const o = ops.create('chart', rect, charts.first(model({}), 0, groups)!);
  charts.change(o, all, (x) => (x.by = "row.date | date('mm/yyyy')"));
  assert.equal(o.content, 'Totale di amount per mese di date');
  charts.change(o, all, (x) => charts.setMeasure(x, 0, 'count()', all));
  assert.equal(o.content, 'Numero di righe per mese di date');
  o.content = 'Vendite';
  charts.change(o, all, (x) => (x.by = 'row.agent'));
  assert.equal(o.content, 'Vendite');
});

test('a measure keeps the name it was given', () => {
  const all = groups[1].fields;
  const o = chart({ values: [charts.measure('count()', 'numero di righe'), charts.measure('count()', 'Pezzi')] });
  charts.setMeasure(o, 0, 'sum(row.qty)', all);
  charts.setMeasure(o, 1, 'sum(row.qty)', all);
  charts.setMeasure(o, 0, 'sum(row.qty) * 2', all);
  assert.deepEqual(o.values!.map((v) => v.name), ['Valore 1', 'Pezzi']);
});
