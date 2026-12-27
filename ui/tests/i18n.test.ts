import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { afterEach, test } from 'node:test';

import { blank } from '../src/app/blank.ts';
import * as charts from '../src/app/charts.ts';
import * as crosstabs from '../src/app/crosstabs.ts';
import { LANGUAGES, lang, offer, pickLang, setLang, t } from '../src/app/i18n.ts';
import * as ops from '../src/app/ops.ts';
import type { Field, Item, Model } from '../src/app/types.ts';

afterEach(() => setLang('it'));

const field = (label: string, type: Field['type'], decimals = false): Field =>
  ({ path: `row.${label}`, label, type, decimals, list: 'doc.sales' });
const FIELDS = [field('region', 'text'), field('customer', 'text'), field('date', 'date'), field('amount', 'number', true)];

const app = new URL('../src/app/', import.meta.url);
const sources = readdirSync(app).filter((f) => f.endsWith('.ts') && !['i18n.ts', ...LANGUAGES.map((l) => `${l.code}.ts`)].includes(f));

/** Every text the sources ask for, and the arguments that go with it. */
function asked(): Map<string, string> {
  const all = new Map<string, string>();
  for (const f of sources) {
    const code = readFileSync(new URL(f, app), 'utf8');
    for (const [, key] of code.matchAll(/(?<![\w.$])t\('((?:[^'\\]|\\.)+)'/g)) all.set(key.replace(/\\(.)/g, '$1'), f);
  }
  return all;
}

const holes = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((x) => x[1]).sort();

test('a text comes out in the chosen language, with its values', () => {
  assert.equal(t('Apri'), 'Apri');
  assert.equal(t('Aperto {name}.', { name: 'a.plyt' }), 'Aperto a.plyt.');
  setLang('en');
  assert.equal(lang(), 'en');
  assert.equal(t('Apri'), 'Open');
  assert.equal(t('Aperto {name}.', { name: '{name}' }), 'Opened {name}.');
  assert.equal(t('mai visto'), 'mai visto');
  assert.equal(t('Annulla##modifica'), 'Undo');
  setLang('it');
  assert.equal(t('Annulla##modifica'), 'Annulla');
});

test('the language is the remembered one, or the nearest to the browser’s', () => {
  assert.equal(pickLang('a=1; primelayout-lang=it', ['en-US']), 'it');
  assert.equal(pickLang('', ['it-CH', 'en']), 'it');
  assert.equal(pickLang('', ['de', 'it-IT']), 'it');
  assert.equal(pickLang('', ['fr-FR']), 'en');
  assert.equal(pickLang('primelayout-lang=xx', ['en-GB']), 'en');
});

test('a page may offer some of the languages, and then speaks one of those', () => {
  const codes = (only?: string) => offer(only).map((l) => l.code);
  assert.deepEqual(codes(), ['it', 'en']);
  assert.deepEqual(codes('en'), ['en']);
  assert.deepEqual(codes('xx'), ['it', 'en']);
  assert.equal(pickLang('primelayout-lang=it', ['it-IT'], offer('en')), 'en');
});

test('every text is in every catalogue, and no other', () => {
  const keys = asked();
  assert.ok(keys.size > 300);
  for (const { code, texts } of LANGUAGES.filter((l) => l.texts)) {
    assert.deepEqual([...keys].filter(([k]) => !(k in texts!)).map(([k, f]) => `${f}: ${k}`), [], `missing in ${code}`);
    assert.deepEqual(Object.keys(texts!).filter((k) => !keys.has(k)), [], `unused in ${code}`);
    for (const [k, v] of Object.entries(texts!)) assert.deepEqual(holes(v), holes(k), `${code}: ${k}`);
  }
});

test('texts are asked for when shown, not once when the page loads', () => {
  for (const f of sources) {
    const code = readFileSync(new URL(f, app), 'utf8');
    const early = [...code.matchAll(/^(?:export )?const \w+(?:: [^=]+)? = (?!\(|<)[\s\S]*?;$/gm)].filter(([s]) => /(?<![\w.$])t\('/.test(s));
    assert.deepEqual(early.map(([s]) => s.slice(0, 60)), [], f);
  }
});

test('a new report is written in the language of who starts it', () => {
  assert.match(blank(), /lang: it\n {2}locale: it-IT[\s\S]*style:titolo \| Nuovo report[\s\S]*Pagina \{\{ page\.number \}\} di/);
  setLang('en');
  assert.match(blank(), /title: New report\n {2}lang: en\n {2}locale: en-GB[\s\S]*style:title \| New report[\s\S]*Page \{\{ page\.number \}\} of \{\{ page\.total \}\}/);
  assert.doesNotMatch(blank(), /titolo|piccolo/);
});

test('names given in one language still follow a change made in another', () => {
  const chart = { by: 'row.region', values: [charts.measure('sum(row.amount) | money(0)', 'amount')], content: 'Totale di amount per region' } as Item;
  setLang('en');
  charts.change(chart, FIELDS, (o) => (o.by = "row.date | date('mm/yyyy')"));
  assert.equal(chart.content, 'Total of amount by month of date');
  setLang('it');
  charts.change(chart, FIELDS, (o) => (o.by = 'row.customer'));
  assert.equal(chart.content, 'Totale di amount per customer');

  const table = { rows: [crosstabs.axis('row.region', { name: 'Region' }), crosstabs.axis('row.customer', { total: "'Totale ' & row.region" })], columns: [], values: [] } as unknown as Item;
  setLang('en');
  crosstabs.setBy(table, 'rows', 0, "row.date | date('yyyy')", FIELDS);
  assert.equal(table.rows![0].name, 'Year');
  assert.equal(table.rows![1].total, "'Total'");
  setLang('it');
  crosstabs.setBy(table, 'rows', 0, 'row.region', FIELDS);
  assert.equal(table.rows![0].name, 'Region');
  assert.equal(table.rows![1].total, "'Totale ' & row.region");
});

test('yes and no are read in both languages', () => {
  const paid = field('paid', 'bool');
  for (const v of ['sì', 'si', 'Yes', 'true']) assert.equal(ops.condition(paid, '=', v), 'row.paid = true');
  assert.equal(ops.condition(paid, '=', 'no'), 'row.paid = false');
});

test('sections and objects are named in the chosen language', () => {
  const m = { bands: [{ kind: 'group-header', group: 'region', items: [] }, { kind: 'detail', group: null, items: [] }] } as unknown as Model;
  assert.equal(ops.bandName(m, 0), 'Testata region');
  setLang('en');
  assert.equal(ops.bandName(m, 0), 'region header');
  assert.equal(ops.bandName(m, 1), 'Detail');
  assert.equal(ops.itemName({ kind: 'line' } as Item), 'Line');
});
