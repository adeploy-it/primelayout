import { Component, computed, effect, inject, viewChild } from '@angular/core';

import { Canvas } from './canvas';
import { Fields } from './fields';
import { Files } from './files';
import { Formula } from './formula';
import { Groups } from './groups';
import { lang, offered, setLang, t } from './i18n';
import { Menus, type Entry, type Menu } from './menus';
import * as ops from './ops';
import { Params } from './params';
import { Preview } from './preview';
import { BANDS, Properties } from './properties';
import { Store, type Mode, type Tool } from './store';
import type { BandKind } from './types';
import { EXAMPLES, Welcome } from './welcome';

const MODES = (): [Mode, string][] => [['design', t('Progetta')], ['preview', t('Anteprima')], ['text', t('Testo')], ['data', t('Dati')]];

/** Each with its name, its icon, and a shorter name where the first is long. */
const TOOLS = (): [Tool, string, string, string?][] => [
  [null, t('Seleziona'), 'M5 3l10 7-5 1-2 5z'],
  ['box', t('Testo'), 'M4 5h12M10 5v11'],
  ['line', t('Linea'), 'M3 15L17 5'],
  ['rect', t('Riquadro'), 'M3 5h14v10H3z'],
  ['image', t('Immagine'), 'M3 4h14v12H3zM3 14l4-4 3 3 3-4 4 4M7 7h.01'],
  ['barcode', t('Codice a barre'), 'M3 4v12M6 4v12M8 4v12M12 4v12M14 4v12M17 4v12', t('Codice')],
  ['chart', t('Grafico'), 'M3 3v14h14M7 14v-4M11 14V6M15 14v-6'],
  ['crosstab', t('Tabella'), 'M3 4h14v12H3zM3 8h14M8 4v12M8 12h9M12.5 8v8'],
  ['subreport', t('Sottoreport'), 'M3 3h14v14H3zM6 8h8v6H6zM6 5.5h4'],
];

const ALIGNS = (): [ops.How, string, string][] => [
  ['left', t('Allinea a sinistra'), 'M3 2v16M6 5h11v3H6zM6 12h6v3H6z'],
  ['center', t('Allinea al centro'), 'M10 2v16M4 5h12v3H4zM7 12h6v3H7z'],
  ['right', t('Allinea a destra'), 'M17 2v16M3 5h11v3H3zM8 12h6v3H8z'],
  ['top', t('Allinea in alto'), 'M2 3h16M5 6h3v11H5zM12 6h3v6h-3z'],
  ['middle', t('Allinea a metà altezza'), 'M2 10h16M5 4h3v12H5zM12 7h3v6h-3z'],
  ['bottom', t('Allinea in basso'), 'M2 17h16M5 3h3v11H5zM12 8h3v6h-3z'],
  ['width', t('Stessa larghezza'), 'M3 5h14v4H3zM3 14h14M3 14l2-2M3 14l2 2M17 14l-2-2M17 14l-2 2'],
  ['height', t('Stessa altezza'), 'M4 3h4v14H4zM14 3v14M14 3l-2 2M14 3l2 2M14 17l-2-2M14 17l2-2'],
  ['gaps-x', t('Spazia in orizzontale'), 'M3 3v14M17 3v14M8 6h4v8H8z'],
  ['gaps-y', t('Spazia in verticale'), 'M3 3h14M3 17h14M6 8h8v4H6z'],
];

const ZOOMS: [number, string][] = [[2.4, '60%'], [3.6, '95%'], [4.8, '125%'], [6.4, '170%']];

@Component({
  selector: 'pl-app',
  imports: [Canvas, Fields, Files, Formula, Groups, Menus, Params, Preview, Properties, Welcome],
  host: { '(window:beforeunload)': 'leaving($event)', '(document:keydown)': 'key($event)' },
  template: `
    @if (s.engine.web) {
      <div class="small">
        <strong>PrimeLayout</strong>
        <p>{{ t('Disegna report di stampa dai tuoi dati') }}.</p>
        <p>{{ t('Serve uno schermo più grande, con mouse e tastiera: aprilo da un computer, o allarga la finestra.') }}</p>
        <p><a href="guide.html">{{ t('Guida') }}</a> <a href="privacy.html">{{ t('Privacy') }}</a></p>
      </div>
    }
    <header>
      <h1><svg viewBox="0 0 20 20" aria-hidden="true"><path d="M5 5h10M5 10h10M5 15h6" /></svg><span>PrimeLayout</span></h1>
      <pl-menus class="menubar" [menus]="menus()" />
      <span class="file" [title]="s.path()">{{ s.name() }}{{ s.dirty() ? ' •' : '' }}</span>
      <div class="modes" role="group" [attr.aria-label]="t('Vista')">
        @for (x of modes(); track x[0]) { <button type="button" [attr.aria-pressed]="s.mode() === x[0]" (click)="s.setMode(x[0])">{{ x[1] }}</button> }
      </div>
      <pl-menus class="right" [menus]="aside()" />
      <button type="button" class="save" [disabled]="!s.writable()" [title]="s.writable() ? 'Ctrl+S' : t('Studio aperto in sola lettura: riavvialo con --write')" (click)="save()">{{ t('Salva') }}</button>
      <input #picker type="file" hidden multiple accept=".plyt,.json" (change)="picked(picker)">
    </header>

    @switch (s.mode()) {
      @case ('design') {
        <div class="ribbon" role="toolbar" [attr.aria-label]="t('Strumenti')">
          <button type="button" [attr.aria-label]="t('Annulla l’ultima modifica')" [title]="t('Annulla (Ctrl+Z)')" [disabled]="!s.undoStack().length" (click)="s.undo()">
            <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M7 4L3 8l4 4M3 8h9a5 5 0 010 9H8" /></svg><span>{{ t('Annulla##modifica') }}</span></button>
          <button type="button" [attr.aria-label]="t('Ripeti')" [title]="t('Ripeti (Ctrl+Y)')" [disabled]="!s.redoStack().length" (click)="s.redo()">
            <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M13 4l4 4-4 4M17 8H8a5 5 0 000 9h4" /></svg><span>{{ t('Ripeti') }}</span></button>
          <span class="sep"></span>
          @for (x of tools(); track x[0]) {
            <button type="button" [attr.aria-label]="x[1]" [title]="x[1]" [attr.aria-pressed]="s.tool() === x[0]" [disabled]="x[0] === 'subreport' && s.open() !== null" (click)="s.tool.set(x[0])">
              <svg viewBox="0 0 20 20" aria-hidden="true"><path [attr.d]="x[2]" /></svg><span>{{ x[3] ?? x[1] }}</span></button>
          }
          <span class="sep"></span>
          <pl-menus [menus]="adder()" />
          <button type="button" [attr.aria-label]="t('Gruppi e ordinamento')" [title]="t('Gruppi e ordinamento')" (click)="s.dialog.set('groups')">
            <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M3 4h14M6 8h11M9 12h8M6 16h11" /></svg><span>{{ t('Gruppi') }}</span></button>
          <button type="button" [attr.aria-label]="t('Parametri')" [title]="t('Parametri')" (click)="s.dialog.set('params')">
            <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M3 6h8M15 6h2M3 14h2M9 14h8M11 4v4h4V4zM5 12v4h4v-4z" /></svg><span>{{ t('Parametri') }}</span></button>
          <span class="sep"></span>
          <div class="aligns" role="group" [attr.aria-label]="t('Disponi')">
            @for (a of aligns(); track a[0]) {
              <button type="button" [attr.aria-label]="a[1]" [title]="a[1]" [disabled]="!canAlign(a[0])" (click)="align(a[0])">
                <svg viewBox="0 0 20 20" aria-hidden="true"><path [attr.d]="a[2]" /></svg></button>
            }
          </div>
        </div>
        @if (s.open(); as name) {
          <div class="crumbs" role="navigation" [attr.aria-label]="t('Dove sei')">
            <button type="button" class="link" (click)="s.enter(null)">{{ t('Report') }}</button><span aria-hidden="true">›</span>
            <strong>{{ name }}</strong><span class="note">{{ t('Stai modificando il sottoreport, con i dati della sua prima stampa.') }}</span>
            <button type="button" class="b" (click)="s.enter(null)">{{ t('Torna al report') }}</button>
          </div>
        }
        <div class="body">
          <nav [attr.aria-label]="t('Campi e struttura')"><pl-fields /></nav>
          <main tabindex="-1" [attr.aria-label]="t('Foglio')">@if (s.ready()) { <pl-canvas /> } @else { <p class="wait">{{ s.status() || t('Carico il motore…') }}</p> }</main>
          <aside [attr.aria-label]="t('Proprietà')"><pl-properties /></aside>
        </div>
      }
      @case ('preview') { <main class="preview" tabindex="-1" [attr.aria-label]="t('Anteprima')"><pl-preview /></main> }
      @case ('text') {
        <main class="source">
          @if (s.textError(); as e) {
            <p class="banner" role="alert">{{ t('Riga {line}: {error}', { line: e.line ?? '?', error: e.error }) }}
              @if (s.model().fonts.length) { <button type="button" class="link" (click)="s.refreshText()">{{ t('Scarta le modifiche al testo') }}</button> }</p>
          }
          <textarea #text [attr.aria-label]="t('Testo del modello')" spellcheck="false" [value]="s.text()" (input)="s.typeText(text.value)"></textarea>
        </main>
      }
      @case ('data') {
        <main class="source">
          @if (s.failure()?.stage === 'data') { <p class="banner" role="alert">{{ s.problems()[0].message }}</p> }
          <textarea #json [attr.aria-label]="t('Dati in formato JSON')" spellcheck="false" [value]="s.data()" (input)="typeData(json.value)"></textarea>
        </main>
      }
    }

    <footer><span role="status">{{ s.status() }}</span>
      <button type="button" class="link" [class.bad]="s.problems().length" (click)="problems()">{{ count() }}</button>
      <span>{{ s.result()?.pages === 1 ? t('1 pagina') : t('{n} pagine', { n: s.result()?.pages ?? 0 }) }}</span>
      @if (s.mode() === 'design' || s.mode() === 'preview') {
        @if (s.mode() === 'design') { <label class="check"><input type="checkbox" [checked]="s.live()" (change)="s.live.set(!s.live())">{{ t('Dati veri') }}</label> }
        <select [attr.aria-label]="t('Ingrandimento')" #zoom (change)="s.zoom.set(+zoom.value)">
          @for (z of zooms; track z[0]) { <option [value]="z[0]" [selected]="s.zoom() === z[0]">{{ z[1] }}</option> }
        </select>
      }</footer>
    <pl-groups />
    <pl-params />
    <pl-formula />
    <pl-files />
    @if (s.engine.web) { <pl-welcome /> }
  `,
})
export class App {
  protected readonly t = t;
  protected readonly s = inject(Store);
  protected readonly files = viewChild.required(Files);
  private readonly welcome = viewChild(Welcome);
  private readonly fields = viewChild(Fields);
  protected readonly modes = MODES;
  protected readonly tools = TOOLS;
  protected readonly aligns = ALIGNS;
  protected readonly zooms = ZOOMS;

  private readonly placed = computed(() => this.s.selected().filter(ops.isPlaced).length);
  protected readonly count = computed(() => {
    const n = this.s.problems().length;
    return n === 0 ? t('Nessun problema') : n === 1 ? t('1 problema') : t('{n} problemi', { n });
  });

  /** One more header or footer for each group. */
  private readonly groupBands = computed(() => {
    const names = this.s.model().data.flatMap((d) => d.groups.map((g) => g.name));
    const kinds: BandKind[] = ['group-header', 'group-footer'];
    return names.flatMap((n) => kinds.map((k): [BandKind, string] => [k, n]));
  });

  /** Every section that can be added, for the toolbar and the menu. */
  private readonly sections = computed<Entry[]>(() => {
    const add = (kind: BandKind, group: string | null) => () => this.s.select([], this.s.change((m) => ops.addBand(m, kind, group)));
    const m = this.s.model();
    return [
      ...BANDS().map(([k, label]) => ({ label, off: !ops.canAdd(m, k), run: add(k, null) })),
      ...this.groupBands().map(([k, n], i) => ({ label: ops.groupBandName(k, n), apart: i === 0, run: add(k, n) })),
    ];
  });

  protected readonly adder = computed<Menu[]>(() =>
    [{ label: t('Sezione'), name: t('Aggiungi sezione'), icon: 'M3 3h14v5H3zM10 11v7M6.5 14.5h7', entries: this.sections() }]);

  private readonly exports = computed<Entry[]>(() => [
    { label: t('Esporta PDF'), run: () => this.s.export('pdf') },
    { label: t('Esporta HTML'), run: () => this.s.export('html') },
  ]);

  protected readonly aside = computed<Menu[]>(() => [
    ...(offered.length === 1 ? [] : [{
      label: lang().toUpperCase(), name: t('Lingua del programma'),
      entries: offered.map((l) => ({ label: l.name, one: true, on: l.code === lang(), run: () => this.speak(l.code) })),
    }]),
    { label: t('Esporta'), entries: this.exports() },
  ]);

  /** All the designer does, by what it is for. What works on the sheet is off elsewhere. */
  protected readonly menus = computed<Menu[]>(() => {
    const { s } = this;
    const away = s.mode() !== 'design';
    const none = away || !s.refs().length;
    const web = s.engine.web;
    return [
      {
        label: t('File'), entries: [
          { label: t('Nuovo'), run: () => this.create() },
          { label: t('Apri…'), run: () => this.open() },
          { label: t('Salva'), keys: 'Ctrl+S', apart: true, off: !s.writable(), run: () => this.save() },
          ...(web ? [] : [{ label: t('Salva con nome…'), off: !s.writable(), run: () => this.files().show(true) }]),
          ...this.exports().map((e, i) => ({ ...e, apart: i === 0 })),
          ...(web ? [{ label: t('Esempi'), apart: true }, ...EXAMPLES().map(([name, label]) => ({ label, run: () => this.example(name, label) }))] : []),
        ],
      },
      {
        label: t('Modifica'), entries: [
          { label: t('Annulla modifica'), keys: 'Ctrl+Z', off: !s.undoStack().length, run: () => s.undo() },
          { label: t('Ripeti'), keys: 'Ctrl+Y', off: !s.redoStack().length, run: () => s.redo() },
          { label: t('Taglia'), keys: 'Ctrl+X', apart: true, off: none, run: () => { s.copy(); s.remove(); } },
          { label: t('Copia'), keys: 'Ctrl+C', off: none, run: () => s.copy() },
          { label: t('Incolla'), keys: 'Ctrl+V', off: away || !s.copied(), run: () => s.paste() },
          { label: t('Duplica'), keys: 'Ctrl+D', off: none, run: () => s.duplicate() },
          { label: t('Elimina'), keys: t('Canc'), off: none, run: () => s.remove() },
          { label: t('Seleziona tutto'), keys: 'Ctrl+A', apart: true, off: away, run: () => s.selectAll() },
        ],
      },
      {
        label: t('Inserisci'), entries: [
          ...TOOLS().filter(([k]) => k).map(([k, label]) => ({ label, off: away || (k === 'subreport' && s.open() !== null), run: () => s.tool.set(k) })),
          { label: t('Nuova sezione'), apart: true },
          ...this.sections().map((e) => ({ ...e, off: away || e.off, apart: false })),
        ],
      },
      {
        label: t('Disponi'), entries: [
          ...ALIGNS().map(([how, label], i) => ({ label, apart: i === 3 || i === 6 || i === 8, off: away || !this.canAlign(how), run: () => this.align(how) })),
          { label: t('In primo piano'), apart: true, off: none, run: () => s.restack(true) },
          { label: t('Sullo sfondo'), off: none, run: () => s.restack(false) },
        ],
      },
      {
        label: t('Report'), entries: [
          { label: t('Gruppi e ordinamento…'), run: () => s.dialog.set('groups') },
          { label: t('Parametri…'), run: () => s.dialog.set('params') },
        ],
      },
      {
        label: t('Visualizza'), entries: [
          ...MODES().map(([k, label]) => ({ label, one: true, on: s.mode() === k, run: () => s.setMode(k) })),
          { label: t('Dati veri nel foglio'), apart: true, on: s.live(), run: () => s.live.set(!s.live()) },
          { label: t('Ingrandimento'), apart: true },
          ...ZOOMS.map(([k, label]) => ({ label, one: true, on: s.zoom() === k, run: () => s.zoom.set(k) })),
        ],
      },
      ...(web ? [{
        label: t('Aiuto'), entries: [
          { label: t('Per iniziare'), run: () => this.welcome()?.show() },
          { label: t('Guida'), run: () => open('guide.html') },
          { label: t('Codice sorgente e licenza'), run: () => open('https://github.com/adeploy-it/primelayout') },
          { label: t('Privacy'), run: () => open('privacy.html') },
        ],
      }] : []),
    ];
  });

  constructor() {
    effect(() => {
      if (this.s.fresh()) this.welcome()?.show();
    });
  }

  protected canAlign = (how: ops.How) => this.placed() >= (how.startsWith('gaps') ? 3 : 2);

  protected align(how: ops.How) {
    this.s.change((m) => ops.align(m, this.s.refs(), how));
  }

  protected typeData(text: string) {
    this.s.data.set(text);
    this.s.dirty.set(true);
  }

  protected async problems() {
    const p = this.s.problems()[0];
    if (this.s.mode() !== 'design' && p?.mode !== this.s.mode()) await this.s.setMode('design');
    setTimeout(() => this.fields()?.tab.set('problems'));
  }

  /** What was said before stays in the other language, so it goes. */
  private speak(code: string) {
    setLang(code);
    if (this.s.ready()) this.s.say('');
  }

  private async create() {
    if (this.s.sure()) await this.s.create();
  }

  private async example(name: string, title: string) {
    if (this.s.sure()) await this.s.example(name, title);
  }

  private open() {
    if (!this.s.sure()) return;
    if (this.s.engine.web) document.querySelector<HTMLInputElement>('header input[type=file]')!.click();
    else this.files().show(false);
  }

  protected async picked(input: HTMLInputElement) {
    await this.s.openFiles(input.files ?? []);
    input.value = '';
  }

  protected save() {
    if (!this.s.writable()) return;
    if (!this.s.path() && !this.s.engine.web) this.files().show(true);
    else this.s.save();
  }

  protected key(e: KeyboardEvent) {
    if (!(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== 's') return;
    e.preventDefault();
    // Leaves the field being typed in, so what it holds is saved too.
    (document.activeElement as HTMLElement | null)?.blur();
    this.save();
  }

  /** The web version keeps the work in the browser, and warns only when it cannot. */
  protected leaving(e: BeforeUnloadEvent) {
    if (this.s.dirty() && !(this.s.engine.web && this.s.kept())) e.preventDefault();
  }
}
