import { Component, ElementRef, computed, effect, inject, signal, viewChild } from '@angular/core';

import { t } from './i18n';
import * as ops from './ops';
import { Store } from './store';
import type { DataSet, Field, Group, Model } from './types';

const OPERATORS = (): [string, string][] => [
  ['=', t('è uguale a')], ['!=', t('è diverso da')], ['>=', t('è almeno')], ['<=', t('è al massimo')], ['>', t('è più di')], ['<', t('è meno di')],
];
const PERIODS = (): [ops.Period, string][] => [['day', t('per giorno')], ['month', t('per mese')], ['year', t('per anno')]];

/**
 * Which records print, in what order and in which groups. Every choice is
 * made at once, and is one step back like any other.
 */
@Component({
  selector: 'pl-groups',
  template: `
    <dialog #dialog aria-labelledby="groups-title" (close)="closed()">
      <h2 id="groups-title">{{ t('Gruppi e ordinamento') }}</h2>
      @if (!choices().length) {
        <p>{{ t('Nei dati non ci sono elenchi da raggruppare. Apri un file JSON con un elenco di righe.') }}</p>
      } @else {
        @if (choices().length > 1) {
          <label class="inline-field">{{ t('Righe di') }}
            <select #list (change)="picked.set(list.value)">
              @for (c of choices(); track c[0]) { <option [value]="c[0]" [selected]="c[0] === target()">{{ c[1] }}</option> }
            </select></label>
        } @else { <p class="note">{{ t('Righe di {list}', { list: choices()[0][1] }) }}</p> }

        <section>
          <h3>{{ t('Righe da stampare') }}</h3>
          <div class="expr">
            <button type="button" class="code" [attr.aria-label]="t('Filtro, modifica formula')" (click)="editFilter()">{{ set()?.where ?? t('tutte') }}</button>
            @if (set()?.where) { <button type="button" class="link" (click)="change((d) => (d.where = null))">{{ t('Togli') }}</button> }
          </div>
          <form class="adder" (submit)="$event.preventDefault(); addFilter(field.value, op.value, value)">
            <select #field [attr.aria-label]="t('Campo da confrontare')">
              @for (f of fields(); track f.path) { <option [value]="f.path">{{ f.label }}</option> }
            </select>
            <select #op [attr.aria-label]="t('Confronto')">
              @for (o of operators(); track o[0]) { <option [value]="o[0]">{{ o[1] }}</option> }
            </select>
            <input #value type="text" [attr.aria-label]="t('Valore')" [placeholder]="t('valore o parametro')" list="param-names">
            <datalist id="param-names">@for (p of s.model().params; track p.name) { <option [value]="'param.' + p.name">{{ p.label }}</option> }</datalist>
            <button type="submit" class="b">{{ t('Aggiungi condizione') }}</button>
          </form>
        </section>

        <section>
          <h3>{{ t('Gruppi, dal più esterno') }}</h3>
          @for (g of set()?.groups; track $index; let i = $index) {
            <div class="entry" role="group" [attr.aria-label]="t('Gruppo {name}', { name: g.name })">
              <strong>{{ g.name }}</strong>
              <button type="button" class="code" [title]="g.by" [attr.aria-label]="t('Raggruppa per {by}, modifica formula', { by: g.by })" (click)="editGroup(i, g)">{{ g.by }}</button>
              <span class="end">
                <button type="button" class="b" [disabled]="i === 0" (click)="change((d) => up(d.groups, i))">{{ t('Sposta su') }}</button>
                <button type="button" class="b" (click)="remove(i)">{{ t('Rimuovi') }}</button></span>
              <span class="flags">
                <label>{{ t('In ordine di') }}
                  <select #measure (change)="change((d) => orderGroups(d.groups[i], measure.value))">
                    @for (o of measures(g); track o[0]) { <option [value]="o[0]" [selected]="o[0] === (g.orderBy ?? '')">{{ o[1] }}</option> }
                  </select></label>
                <select #order [attr.aria-label]="t('Ordine dei gruppi')" (change)="change((d) => (d.groups[i].order = asOrder(order.value)))">
                  @for (o of g.orderBy ? orders().slice(0, 2) : orders(); track o[0]) { <option [value]="o[0]" [selected]="o[0] === g.order">{{ o[1] }}</option> }
                </select>
                <label>{{ t('Solo i primi') }}
                  <input #first class="short" type="text" [value]="g.first ?? ''" [placeholder]="t('tutti')" list="param-names"
                    [title]="t('Un numero o un parametro. Gli altri gruppi non si stampano e non contano nei totali.')" (change)="keep(i, first, g)"></label>
              </span>
              <span class="flags">
                <label class="check"><input type="checkbox" [checked]="g.together" (change)="change((d) => (d.groups[i].together = !g.together))">{{ t('Tieni unito') }}</label>
                <label class="check"><input type="checkbox" [checked]="g.repeat" (change)="change((d) => (d.groups[i].repeat = !g.repeat))">{{ t('Ripeti la testata a ogni pagina') }}</label>
                <label class="check"><input type="checkbox" [checked]="g.newPage" (change)="change((d) => (d.groups[i].newPage = !g.newPage))">{{ t('Ogni gruppo su una pagina nuova') }}</label>
              </span>
            </div>
          } @empty { <p class="note">{{ t('Nessun gruppo. Aggiungendone uno compaiono la sua testata e il suo piè con i totali.') }}</p> }
          <form class="adder" (submit)="$event.preventDefault(); addGroup(by.value)">
            <select #by [attr.aria-label]="t('Campo per il gruppo')" (change)="groupBy.set(by.value)">
              @for (f of fields(); track f.path) { <option [value]="f.path">{{ f.label }}</option> }
            </select>
            @if (isDate(groupBy() ?? by.value)) {
              <select #every [attr.aria-label]="t('Periodo')" (change)="period.set(asPeriod(every.value))">
                @for (p of periods(); track p[0]) { <option [value]="p[0]" [selected]="p[0] === period()">{{ p[1] }}</option> }
              </select>
            }
            <button type="submit" class="b">{{ t('Aggiungi gruppo') }}</button>
          </form>
        </section>

        <section>
          <h3>{{ set()?.groups?.length ? t('Ordine delle righe dentro il gruppo') : t('Ordine delle righe') }}</h3>
          @for (k of set()?.sort; track $index; let i = $index) {
            <div class="entry" role="group" [attr.aria-label]="t('Ordina per {by}', { by: k.by })">
              <button type="button" class="code wide" [attr.aria-label]="t('Ordina per {by}, modifica formula', { by: k.by })" (click)="editSort(i, k.by)">{{ k.by }}</button>
              <select #way [attr.aria-label]="t('Direzione')" (change)="change((d) => (d.sort[i].desc = way.value === 'desc'))">
                <option value="asc" [selected]="!k.desc">{{ t('Crescente') }}</option><option value="desc" [selected]="k.desc">{{ t('Decrescente') }}</option>
              </select>
              <span class="end">
                <button type="button" class="b" [disabled]="i === 0" (click)="change((d) => up(d.sort, i))">{{ t('Sposta su') }}</button>
                <button type="button" class="b" (click)="change((d) => d.sort.splice(i, 1))">{{ t('Rimuovi') }}</button></span>
            </div>
          } @empty { <p class="note">{{ t('Come arrivano dai dati.') }}</p> }
          <form class="adder" (submit)="$event.preventDefault(); addSort(key.value)">
            <select #key [attr.aria-label]="t('Campo per l’ordine')">
              @for (f of fields(); track f.path) { <option [value]="f.path">{{ f.label }}</option> }
            </select>
            <button type="submit" class="b">{{ t('Aggiungi ordine') }}</button>
          </form>
        </section>
      }
      @if (s.problems()[0]; as p) { @if (p.set !== null) { <p class="bad" role="alert">{{ p.message }}</p> } }
      <div class="end"><button type="button" class="main" (click)="dialog.close()">{{ t('Fatto') }}</button></div>
    </dialog>
  `,
})
export class Groups {
  protected readonly t = t;
  protected readonly s = inject(Store);
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('dialog');
  protected readonly operators = OPERATORS;
  protected readonly periods = PERIODS;
  protected readonly orders = (): [Group['order'], string][] => [['asc', t('Crescente')], ['desc', t('Decrescente')], ['unsorted', t('Come arrivano')]];
  protected readonly asOrder = (v: string) => v as Group['order'];
  protected readonly up = ops.moveUp;
  protected readonly orderGroups = ops.orderGroups;

  protected measures(g: Group): [string, string][] {
    const all: [string, string][] = [['', t('nome del gruppo')], ...ops.measures(this.fields())];
    if (g.orderBy && !all.some(([v]) => v === g.orderBy)) all.push([g.orderBy, g.orderBy]);
    return all;
  }

  protected keep(i: number, input: HTMLInputElement, g: Group) {
    const n = ops.howMany(input.value);
    if (n === undefined) {
      input.value = g.first ?? '';
      return this.s.say(t('Scrivi quanti gruppi tenere, da 1 in su, o il nome di un parametro.'));
    }
    this.change((d) => (d.groups[i].first = n));
  }
  protected readonly picked = signal<string | null>(null);
  protected readonly groupBy = signal<string | null>(null);
  protected readonly period = signal<ops.Period>('month');
  protected readonly asPeriod = (v: string) => v as ops.Period;

  /** The data sets, and the lists that have none yet. */
  protected readonly choices = computed<[string, string][]>(() => {
    const m = this.s.model();
    const lists = this.s.fields().flatMap((g) => (g.list === null ? [] : [g.list]));
    return [
      ...m.data.map((d) => [`data.${d.name}`, d.name] as [string, string]),
      ...lists.filter((l) => !m.data.some((d) => d.source === l)).map((l) => [l, ops.listName(l)] as [string, string]),
    ];
  });

  /** What the dialog is about: what was picked, or what prints. */
  protected readonly target = computed(() => {
    const m = this.s.model();
    const all = this.choices().map(([v]) => v);
    const now = this.s.band() ?? this.s.refs()[0]?.b;
    const path = (b: Model['bands'][number] | undefined) => {
      const set = b && ops.setOf(m, b);
      return set ? `data.${set.name}` : (b?.source ?? null);
    };
    const wanted = [this.picked(), path(m.bands[now!]), ...m.bands.map(path)];
    return wanted.find((v) => v !== null && all.includes(v)) ?? all[0] ?? null;
  });

  private readonly at = computed(() => this.s.model().data.findIndex((d) => `data.${d.name}` === this.target()));
  protected readonly set = computed<DataSet | undefined>(() => this.s.model().data[this.at()]);
  protected readonly fields = computed<Field[]>(() => {
    const list = ops.listAt(this.s.model(), this.target());
    return this.s.fields().find((g) => g.list === list)?.fields ?? [];
  });

  constructor() {
    effect(() => {
      const open = this.s.dialog() === 'groups';
      const d = this.dialog().nativeElement;
      if (open && !d.open) d.showModal();
      else if (!open && d.open) d.close();
    });
  }

  protected closed() {
    this.picked.set(null);
    this.groupBy.set(null);
    if (this.s.dialog() === 'groups') this.s.dialog.set(null);
  }

  /** Change the data set, which starts to exist with the first change. */
  protected change(f: (d: DataSet, m: Model, at: number) => unknown) {
    const target = this.target();
    if (target === null) return;
    const at = this.s.change((m) => {
      const i = this.at() >= 0 ? this.at() : ops.dataSet(m, target);
      f(m.data[i], m, i);
      return i;
    });
    this.picked.set(`data.${this.s.model().data[at].name}`);
  }

  protected isDate = (path: string) => this.fields().find((f) => f.path === path)?.type === 'date';

  private field(path: string): Field | undefined {
    return this.fields().find((f) => f.path === path);
  }

  protected addFilter(path: string, op: string, input: HTMLInputElement) {
    const f = this.field(path);
    if (!f || !input.value.trim()) return input.focus();
    const c = ops.condition(f, op, input.value);
    input.value = '';
    this.change((d) => (d.where = ops.both(d.where, c)));
  }

  protected addGroup(path: string) {
    const f = this.field(path);
    if (f) this.change((_, m, at) => ops.addGroup(m, at, f, this.period()));
  }

  protected remove(i: number) {
    this.change((_, m, at) => ops.removeGroup(m, at, i));
    this.s.select([]);
  }

  protected addSort(by: string) {
    if (by) this.change((d) => d.sort.push({ by, desc: false }));
  }

  private edit(title: string, value: string, save: (d: DataSet, v: string) => void) {
    // The formula is tried on the set, so the set has to be there.
    if (this.at() < 0) this.change(() => undefined);
    this.s.formula.set({ title, value, band: null, set: this.at(), save: (v) => this.change((d) => save(d, v)) });
  }

  protected editFilter() {
    this.edit(t('Stampa solo le righe per cui'), this.set()?.where ?? '', (d, v) => (d.where = v));
  }

  protected editGroup(i: number, g: Group) {
    this.edit(t('Raggruppa {name} per', { name: g.name }), g.by, (d, v) => (d.groups[i].by = v));
  }

  protected editSort(i: number, by: string) {
    this.edit(t('Ordina per'), by, (d, v) => (d.sort[i].by = v));
  }
}
