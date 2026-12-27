import { Component, ElementRef, computed, effect, inject, signal, viewChild } from '@angular/core';

import { t } from './i18n';
import * as ops from './ops';
import { Store, type FormulaRequest } from './store';

const OPERATORS = ['+', '-', '*', '/', '&', '=', '!=', '<', '<=', '>', '>=', 'and', 'or', 'not', '(', ')'];

/** Inserted text, with `¦` where the caret goes. */
const FUNCTIONS = (): [string, string][] => [
  ['sum(¦)', t('somma delle righe')], ['count()', t('numero di righe')], ['avg(¦)', t('media')], ['min(¦)', t('minimo')], ['max(¦)', t('massimo')],
  ['running(¦)', t('totale progressivo')],
  ["if(¦, '', '')", t('se, allora, altrimenti')], ['round(¦, 2)', t('arrotonda')], ['abs(¦)', t('senza segno')],
  ['| money', t('numero con migliaia e decimali')], ['| date', t('data gg/mm/aaaa')], ["| default('¦')", t('se manca')], ['| upper', t('maiuscolo')],
];

/** The formula editor: every keystroke is tried on the first record. */
@Component({
  selector: 'pl-formula',
  template: `
    <dialog #dialog aria-labelledby="formula-title" (cancel)="close()" (close)="close()">
      <h2 id="formula-title">{{ request()?.title }}</h2>
      <label class="stack">{{ t('Formula') }}
        <textarea #box rows="4" spellcheck="false" class="code" [value]="source()" (input)="source.set(box.value)"
          (keydown.control.enter)="save()"></textarea></label>
      <p role="status" [class.bad]="error()" [class.good]="!error()">{{ message() }}</p>
      <div class="keys">@for (o of operators; track o) { <button type="button" class="b" (click)="insert(o)">{{ o }}</button> }</div>
      <div class="columns">
        <div><h3>{{ t('Campi') }}</h3><div class="grid">
          @for (f of fields(); track $index) { <button type="button" class="line" [title]="f" (click)="insert(f)">{{ f }}</button> }
        </div></div>
        <div><h3>{{ t('Funzioni e formati') }}</h3><div class="grid">
          @for (f of functions(); track f[0]) {
            <button type="button" class="line" (click)="insert(f[0])"><strong>{{ short(f[0]) }}</strong><small>{{ f[1] }}</small></button>
          }
          @for (f of totals(); track f[0]) {
            <button type="button" class="line" (click)="insert(f[0])"><strong>{{ f[0].replace('¦', '…') }}</strong><small>{{ f[1] }}</small></button>
          }
        </div></div>
      </div>
      <div class="end">
        <button type="button" class="b" (click)="close()">{{ t('Annulla') }}</button>
        <button type="button" class="main" [disabled]="!source().trim() || !!error()" (click)="save()">{{ t('Applica') }}</button>
      </div>
    </dialog>
  `,
})
export class Formula {
  protected readonly t = t;
  private readonly s = inject(Store);
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('dialog');
  private readonly box = viewChild.required<ElementRef<HTMLTextAreaElement>>('box');

  protected readonly operators = OPERATORS;
  protected readonly functions = FUNCTIONS;
  protected short = (f: string) => f.replace(/\(.*\)/, '()');
  protected readonly request = this.s.formula;
  protected readonly source = signal('');
  protected readonly error = signal('');
  private readonly value = signal('');

  protected readonly message = computed(() => {
    if (!this.source().trim()) return t('Scrivi una formula, o scegli un campo qui sotto.');
    return this.error() || t('Sul primo record vale: {value}', { value: this.value() || t('(vuoto)') });
  });

  /** The fields that mean something in the section the formula is for. */
  protected readonly fields = computed(() => {
    const r = this.request();
    const m = this.s.model();
    const b = r && r.band !== null ? m.bands[r.band] : undefined;
    const set = r?.set === undefined ? undefined : m.data[r.set];
    const list = set ? ops.rootOf(m, set) : b ? (ops.listOf(m, b) ?? ops.listAt(m, b.over)) : null;
    const groups = this.s.fields();
    const rows = groups.filter((g) => g.list !== null && g.list === list).flatMap((g) => g.fields);
    const page = set ? [] : ['page.number', 'page.total'];
    return [...rows, ...ops.paramFields(m), ...groups[0].fields].map((f) => f.path).concat(page);
  });

  /** Totals of more than the section's own records: of a group, of all. */
  protected readonly totals = computed<[string, string][]>(() => {
    const r = this.request();
    const m = this.s.model();
    const b = r && r.band !== null ? m.bands[r.band] : undefined;
    const set = b && ops.setOf(m, b);
    if (!set) return [];
    const inside = b.group === null ? set.groups.length : set.groups.findIndex((g) => g.name === b.group) + 1;
    const groups = set.groups.slice(0, inside).map((g): [string, string] => [`sum(¦, group.${g.name})`, t('totale di {name}', { name: g.name })]);
    return [...groups, [`sum(¦, data.${set.name})`, t('totale di tutto')]];
  });

  constructor() {
    effect(() => {
      const r = this.request();
      const d = this.dialog().nativeElement;
      if (r && !d.open) {
        this.source.set(r.value);
        d.showModal();
        const box = this.box().nativeElement;
        setTimeout(() => {
          box.focus();
          box.setSelectionRange(box.value.length, box.value.length);
        });
      } else if (!r && d.open) {
        d.close();
      }
    });
    effect(() => {
      const r = this.request();
      const expr = this.source();
      if (r && expr.trim()) this.try(expr, r);
      else this.error.set('');
    });
  }

  private async try(expr: string, { band, set }: FormulaRequest) {
    const body = { ...this.s.asking(), band, set, expr };
    const r = await this.s.engine.call<{ value: string }>('try', body);
    if (this.source() !== expr) return;
    this.error.set(r.ok ? '' : r.error);
    if (r.ok) this.value.set({ true: t('sì'), false: t('no') }[r.value] ?? r.value);
  }

  protected insert(text: string) {
    const box = this.box().nativeElement;
    const [from, to] = [box.selectionStart, box.selectionEnd];
    const before = box.value.slice(0, from);
    const space = (a: string, b: string) => (/[\w)\]'"]$/.test(a) && /^[^(),]/.test(b) ? ' ' : '');
    const gap = space(before, text) || (/[-+*/&=<>|]$|\b(?:and|or|not)$/.test(before) ? ' ' : '');
    const put = gap + text;
    const caret = put.includes('¦') ? put.indexOf('¦') : put.length;
    box.value = before + put.replace('¦', '') + box.value.slice(to);
    box.focus();
    box.setSelectionRange(from + caret, from + caret);
    this.source.set(box.value);
  }

  protected save() {
    const r = this.request();
    const text = this.source().replace(/\s*\n\s*/g, ' ').trim();
    if (!r || !text || this.error()) return;
    this.close();
    r.save(text);
  }

  protected close() {
    if (this.request()) this.request.set(null);
  }
}
