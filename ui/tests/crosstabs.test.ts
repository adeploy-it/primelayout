import assert from 'node:assert/strict';
import { test } from 'node:test';

import * as crosstabs from '../src/app/crosstabs.ts';
import * as ops from '../src/app/ops.ts';
import type { Band, Item, Model } from '../src/app/types.ts';

const rect = { x: 0, y: 0, w: 100, h: 30 };
const data = { title: 'x', sales: [{ date: '2026-01-02', region: 'Nord', agent: 'Rossi', qty: 2, amount: 10.5 }] };
const groups = ops.fields(data);
const fields = groups[1].fields;

function model(band: Partial<Band> = {}): Model {
  return {
    version: '0.2', leading: [], meta: [], metaComments: [], trailing: [], styles: [], params: [], data: [], images: [], reports: [],
    fonts: [{ id: 'b', families: ['Inter'], style: 'bold', file: null, comments: [] }],
    page: { w: 210, h: 297, keyword: 'A4', top: 15, right: 15, bottom: 15, left: 15, comments: [] },
    bands: [{ kind: 'report-header', group: null, source: null, over: null, h: 20, fill: null, when: null, comments: [], items: [], ...band }],
  };
}

const style = (name: string, font: string, size: number, role = 'p') =>
  ({ name, font, size, role, color: '#000000', leading: 1.25, align: 'left' as const, comments: [] });
const table = (m = model()): Item => ops.create('crosstab', rect, crosstabs.first(m, 0, groups)!);

test('a new crosstab has rows, months across and totals', () => {
  const m = model();
  m.styles.push(style('title', 'b', 9, 'h1'), style('strong', 'b', 8), style('body', 'x', 8));
  const o = table(m);
  assert.deepEqual([o.source, o.rows![0].by, o.rows![0].name, o.rows![0].total], ['doc.sales', 'row.region', 'Region', "'Totale'"]);
  assert.deepEqual([o.columns![0].by, o.columns![0].name], ["row.date | date('mm/yyyy')", '']);
  assert.deepEqual([o.values![0].of, o.head, o.totals], ['sum(row.amount) | money(0)', 'strong', 'strong']);
  assert.equal(ops.itemName(o), "Tabella incrociata: region, date | date('mm/yyyy')");
  ops.add(m, 0, o);
  assert.equal(m.bands[0].h, 30);
});

test('without a list there is nothing to cross', () => {
  assert.equal(crosstabs.first(model(), 0, ops.fields({ a: 1 })), null);
});

test('a level inside another totals under its name', () => {
  const o = table();
  crosstabs.addAxis(o, 'rows', fields);
  assert.deepEqual([o.rows![1].by, o.rows![1].name, o.rows![1].total], ["row.date | date('yyyy')", 'Anno', "'Totale ' & row.region"]);
  crosstabs.setBy(o, 'rows', 0, 'row.agent', fields);
  assert.deepEqual([o.rows![0].name, o.rows![1].total], ['Agent', "'Totale ' & row.agent"]);
  o.rows![0].name = 'Venditore';
  crosstabs.setBy(o, 'rows', 0, 'row.region', fields);
  assert.equal(o.rows![0].name, 'Venditore');
  crosstabs.removeAxis(o, 'rows', 0);
  assert.deepEqual([o.rows!.length, o.rows![0].total], [1, "'Totale'"]);
});

test('order by value follows the value', () => {
  const o = table();
  assert.equal(crosstabs.ordering(o, o.rows![0]), 'asc');
  crosstabs.setOrdering(o, 'rows', 0, 'most');
  assert.deepEqual([o.rows![0].orderBy, o.rows![0].order], ['sum(row.amount)', 'desc']);
  crosstabs.setMeasure(o, 0, 'count()', fields);
  assert.deepEqual([o.rows![0].orderBy, crosstabs.ordering(o, o.rows![0]), o.values![0].name], ['count()', 'most', 'Numero di righe']);
  crosstabs.addMeasure(o, fields);
  assert.equal(o.values!.length, 2);
  crosstabs.removeMeasure(o, 0);
  assert.equal(o.rows![0].orderBy, o.values![0].of.replace(/ \| .*/, ''));
  crosstabs.setOrdering(o, 'rows', 0, 'unsorted');
  assert.deepEqual([o.rows![0].orderBy, o.rows![0].order], [null, 'unsorted']);
  o.rows![0].orderBy = 'max(row.qty)';
  o.rows![0].order = 'asc';
  assert.equal(crosstabs.ordering(o, o.rows![0]), 'other');
});

test('renaming reaches inside it', () => {
  const m = model();
  m.params.push({ name: 'top', type: 'number', label: null, default: '3', comments: [] });
  m.styles.push(style('strong', 'b', 8));
  const o = table(m);
  o.rows![0].first = 'param.top';
  ops.add(m, 0, o);
  assert.ok(ops.renameParam(m, 'top', 'quanti'));
  assert.equal(o.rows![0].first, 'param.quanti');
  assert.ok(ops.styleUsed(m, 'strong'));
  ops.renameStyle(m, 'strong', 'forte');
  assert.deepEqual([o.head, o.totals], ['forte', 'forte']);
  assert.ok(!JSON.stringify(m).includes('strong'));
});
