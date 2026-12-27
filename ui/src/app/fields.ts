import { Component, computed, inject, signal } from '@angular/core';

import { t } from './i18n';
import * as ops from './ops';
import { Store, type Problem } from './store';
import type { Field } from './types';

type Tab = 'fields' | 'tree' | 'problems';

/** The left panel: what can be put on the sheet, and what is on it. */
@Component({
  selector: 'pl-fields',
  template: `
    <div class="tabs" role="group" [attr.aria-label]="t('Pannello')">
      <button type="button" [attr.aria-pressed]="tab() === 'fields'" (click)="tab.set('fields')">{{ t('Campi') }}</button>
      <button type="button" [attr.aria-pressed]="tab() === 'tree'" (click)="tab.set('tree')">{{ t('Struttura') }}</button>
      <button type="button" [attr.aria-pressed]="tab() === 'problems'" (click)="tab.set('problems')">{{ t('Problemi') }}
        @if (s.problems().length) { <b class="count">{{ s.problems().length }}</b> }</button>
    </div>
    <div class="scroll">
      @switch (tab()) {
        @case ('fields') {
          @for (g of groups(); track $index) {
            <h2>{{ g.title }}</h2>
            @for (f of g.fields; track f.path) {
              <button type="button" class="line field" draggable="true" [title]="t('{path} – trascina sul foglio', { path: f.path })"
                (dragstart)="start($event, f)" (click)="add(f)"><i>{{ badge()[f.type] }}</i>{{ f.label }}</button>
            } @empty {
              <p class="note">{{ t('Nessun campo.') }}</p>
            }
          }
          <button type="button" class="link" (click)="calculated()">{{ t('Nuovo campo calcolato…') }}</button>
          <button type="button" class="link" (click)="s.dialog.set('params')">{{ s.open() === null ? t('Parametri del report…') : t('Parametri del sottoreport…') }}</button>
        }
        @case ('tree') {
          @for (st of strips(); track st.band) {
            <button type="button" class="line strong" [class.on]="s.band() === st.band" (click)="s.select([], st.band)">{{ name(st.band) }}</button>
            @for (o of s.shown().bands[st.band].items; track $index) {
              <button type="button" class="line sub" [class.on]="isOn(st.band, $index)"
                (click)="pick($event, st.band, $index)" (dblclick)="o.report && s.enter(o.report)">{{ itemName(o) }}</button>
            }
          }
        }
        @case ('problems') {
          @for (p of s.problems(); track $index) {
            <button type="button" class="line problem" (click)="go(p)">
              @if (where(p); as w) { <strong>{{ w }}</strong> }{{ p.message }}</button>
          } @empty {
            <p class="note">{{ t('Nessun problema. Qui compaiono gli errori delle formule, i testi tagliati e gli oggetti fuori dal foglio.') }}</p>
          }
        }
      }
    </div>
  `,
})
export class Fields {
  protected readonly t = t;
  protected readonly s = inject(Store);
  readonly tab = signal<Tab>('fields');
  protected readonly strips = computed(() => ops.sheet(this.s.shown()));
  protected readonly itemName = ops.itemName;
  protected readonly badge = () => ({ text: 'Abc', number: '123', date: t('Data'), bool: t('Sì'), image: 'Img' });

  protected readonly groups = computed(() => {
    const page = (path: string, label: string): Field => ({ path, label, type: 'text', decimals: false, list: null });
    const params = ops.paramFields(this.s.shown());
    return [
      ...this.s.fields().map((g) => ({ title: g.list ? t('Righe di {list}', { list: ops.listName(g.list) }) : t('Documento'), fields: g.fields })),
      ...(params.length ? [{ title: t('Parametri'), fields: params }] : []),
      {
        title: t('Pagina e righe'), fields: [
          page('page.number', t('Numero di pagina')), page('page.total', t('Pagine totali')),
          { ...page(ops.ROW_NUMBER, t('Numero di riga')), type: 'number' as const },
        ],
      },
    ];
  });

  protected name = (b: number) => ops.bandName(this.s.shown(), b);
  protected isOn = (b: number, i: number) => this.s.refs().some((r) => r.b === b && r.i === i);

  protected start(e: DragEvent, f: Field) {
    e.dataTransfer?.setData('application/x-primelayout-field', JSON.stringify(f));
  }

  protected add(f: Field) {
    const band = this.s.bandFor(f);
    if (band === null) return this.s.say(t('Serve una sezione a posizione libera: aggiungine una o converti quelle che ci sono.'));
    this.s.addField(f, band, ...this.freeSpot(band));
  }

  /** Right of what is on the section already, or under it when full. */
  private freeSpot(band: number): [number, number] {
    const m = this.s.model();
    const all = m.bands[band].items.map(ops.bounds);
    if (!all.length) return [0, 0];
    const right = Math.max(...all.map((r) => r.x + r.w));
    if (right + 42 <= ops.contentWidth(m)) return [right + 2, Math.min(...all.map((r) => r.y))];
    return [0, Math.max(...all.map((r) => r.y + r.h))];
  }

  protected calculated() {
    const kind = 'detail';
    const m = this.s.model();
    const now = this.s.band() ?? this.s.refs()[0]?.b;
    const band = now !== undefined && m.bands[now]?.h !== null ? now : m.bands.findIndex((b) => b.kind === kind && b.h !== null);
    if (band < 0) return this.s.say(t('Scegli prima una sezione a posizione libera.'));
    this.s.formula.set({
      title: t('Nuovo campo calcolato'), value: '', band,
      save: (v) => {
        const [x, y] = this.freeSpot(band);
        this.s.addItem('box', band, { x, y, w: 30, h: 5 }, { content: `{{ ${v} }}`, align: 'right' });
      },
    });
  }

  protected pick(e: MouseEvent, b: number, i: number) {
    const r = { b, i };
    const refs = this.s.refs();
    if (!e.ctrlKey && !e.metaKey && !e.shiftKey) return this.s.select([r]);
    this.s.select(this.isOn(b, i) ? refs.filter((x) => !ops.same(x, r)) : [...refs, r]);
  }

  protected where(p: Problem): string {
    if (p.page !== null) return t('Pagina {page}', { page: p.page });
    const m = ops.enter(this.s.root(), p.report);
    const inside = p.report === null ? '' : `${p.report}: `;
    if (p.set !== null) return inside + t('Gruppi e ordinamento');
    const b = p.band === null ? undefined : m.bands[p.band];
    if (!b) return p.report ?? '';
    const o = p.item === null ? undefined : b.items[p.item];
    return inside + ops.bandName(m, p.band!) + (o ? `, ${ops.itemName(o)}` : '');
  }

  protected go(p: Problem) {
    if (p.set !== null || p.band !== null) this.s.enter(p.report);
    if (p.set !== null) return this.s.dialog.set('groups');
    if (p.mode) return void this.s.setMode(p.mode);
    if (p.page !== null) {
      this.s.page.set(p.page);
      return void this.s.setMode('preview');
    }
    if (p.band !== null && p.item !== null) this.s.select([{ b: p.band, i: p.item }]);
    else if (p.band !== null) this.s.select([], p.band);
  }
}
