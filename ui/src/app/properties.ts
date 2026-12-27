import { Component, computed, inject, signal } from '@angular/core';

import * as charts from './charts';
import * as crosstabs from './crosstabs';
import { t } from './i18n';
import * as ops from './ops';
import { Store } from './store';
import * as subreports from './subreports';
import type { Align, BandKind, Cell, ChartKind, FaceStyle, Field, Item, Model, Style, Symbology } from './types';

type Options = [string, string][];

type Row =
  | { t: 'num'; label: string; unit: string; step: number; min?: number; value: number | null; set: (n: number | null) => void }
  | { t: 'text'; label: string; value: string; set: (s: string) => void; fx?: () => void; long?: boolean }
  | { t: 'select' | 'seg'; label: string; value: string; options: Options; set: (s: string) => void }
  | { t: 'check'; label: string; value: boolean; set: (b: boolean) => void }
  | { t: 'color'; label: string; value: string | null; inherited?: string; clear?: () => void; set: (s: string) => void }
  | { t: 'expr'; label: string; value: string | null; none: string; edit: () => void; clear: () => void }
  | { t: 'button'; label: string; run: () => void; off?: boolean }
  | { t: 'note'; label: string };

interface Section {
  title: string;
  rows: Row[];
}

const ALIGNS = (): Options => [['left', t('Sinistra')], ['center', t('Centro')], ['right', t('Destra')]];
const VALIGNS = (): Options => [['top', t('Alto')], ['middle', t('Mezzo')], ['bottom', t('Basso')]];
const FORMATS = (): Options => [
  ['', t('Come sta')], ['money', t('1.234,56')], ['num', '1235'], ['num(2)', t('1234,56')], ['date', t('gg/mm/aaaa')],
  ["date('dd/mm')", t('gg/mm')], ['upper', t('MAIUSCOLO')], ['lower', t('minuscolo')],
];
const SYMBOLOGIES: Options = [
  ['code128', 'Code 128'], ['code39', 'Code 39'], ['ean13', 'EAN-13'], ['ean8', 'EAN-8'], ['qr', 'QR'],
];
/** What each type of code can hold, for who has to choose one. */
const HOLDS = (): Record<Symbology, string> => ({
  code128: t('Lettere senza accenti, cifre e segni, fino a 80 caratteri.'),
  code39: t('Maiuscole, cifre e pochi segni: - . $ / + % e lo spazio.'),
  ean13: t('13 cifre. Con 12, l’ultima di controllo la calcola il motore.'),
  ean8: t('8 cifre. Con 7, l’ultima di controllo la calcola il motore.'),
  qr: t('Qualsiasi testo, anche un indirizzo web.'),
});
const CHARTS = (): Options => [
  ['column', t('Colonne')], ['bar', t('Barre orizzontali')], ['line', t('Linee')], ['area', t('Aree')], ['pie', t('Torta')], ['donut', t('Ciambella')],
];
const PER = (): Record<ChartKind, string> => ({
  column: t('Una colonna per'), bar: t('Una barra per'), line: t('Un punto per'), area: t('Un punto per'), pie: t('Una fetta per'), donut: t('Una fetta per'),
});
const ORDERS = (): Options => [
  ['asc', t('Crescente')], ['desc', t('Decrescente')], ['unsorted', t('Come nei dati')],
  ['most', t('Per valore, dal più grande')], ['least', t('Per valore, dal più piccolo')],
];
const SHARES = (): Options => [['', t('Come numero')], ['row', t('% della riga')], ['column', t('% della colonna')], ['all', t('% del totale')]];
const LEGENDS = (): Options => [['', t('Automatica')], ['none', t('Nessuna')], ['top', t('Sopra')], ['right', t('A destra')], ['bottom', t('Sotto')]];
/** The choice that lets one write what the others do not offer. */
const WRITE = '…';
const TOTALS = (): Options => [
  ['value', t('Il valore')], ['running', t('Totale progressivo')], ['sum', t('Totale')], ['avg', t('Media')], ['min', t('Minimo')], ['max', t('Massimo')],
];
const ROLES = (): Options => [['p', t('Testo')], ['h1', t('Titolo 1')], ['h2', t('Titolo 2')], ['h3', t('Titolo 3')]];
const PAPER: Record<string, [number, number]> = { A4: [210, 297], A5: [148, 210], Letter: [215.9, 279.4], Legal: [215.9, 355.6] };
const FAMILIES = ['Arial', 'Calibri', 'Courier New', 'Georgia', 'Inter', 'Segoe UI', 'Times New Roman', 'Verdana'];

/** The right panel: the properties of whatever is selected. */
@Component({
  selector: 'pl-properties',
  template: `
    <h2 class="title">{{ title() }}</h2>
    <p class="note">{{ subtitle() }}</p>
    @if (s.refs().length) {
      <div class="buttons">
        <button type="button" class="b" (click)="s.duplicate()">{{ t('Duplica') }}</button>
        <button type="button" class="b" (click)="s.restack(true)">{{ t('In primo piano') }}</button>
        <button type="button" class="b" (click)="s.restack(false)">{{ t('Sullo sfondo') }}</button>
        <button type="button" class="b" (click)="s.remove()">{{ t('Elimina') }}</button>
      </div>
    }
    @for (g of sections(); track g.title) {
      <section>
        <h3>{{ g.title }}</h3>
        @for (r of g.rows; track $index) {
          @switch (r.t) {
            @case ('num') {
              <label class="row">{{ r.label }}<span><input type="number" [step]="r.step" [min]="r.min ?? null" [value]="r.value === null ? '' : round(r.value)"
                (change)="number($event, r.set)"><small>{{ r.unit }}</small></span></label>
            }
            @case ('text') {
              <label class="stack">{{ r.label }}
                @if (r.long) { <textarea rows="2" [value]="r.value" (change)="r.set(value($event))"></textarea> }
                @else { <input type="text" [value]="r.value" (change)="r.set(value($event))"> }
              </label>
              @if (r.fx) { <button type="button" class="link" (click)="r.fx()">{{ t('Editor di formule…') }}</button> }
            }
            @case ('select') {
              <label class="row">{{ r.label }}
                <select (change)="r.set(value($event))">
                  @for (o of r.options; track o[0]) { <option [value]="o[0]" [selected]="o[0] === r.value">{{ o[1] }}</option> }
                </select></label>
            }
            @case ('seg') {
              <div class="stack">{{ r.label }}<span class="seg" role="group" [attr.aria-label]="r.label">
                @for (o of r.options; track o[0]) {
                  <button type="button" [attr.aria-pressed]="o[0] === r.value" (click)="r.set(o[0])">{{ o[1] }}</button>
                }</span></div>
            }
            @case ('check') {
              <label class="check"><input type="checkbox" [checked]="r.value" (change)="r.set(checked($event))">{{ r.label }}</label>
            }
            @case ('color') {
              <div class="row"><label class="row grow">{{ r.label }}<span><small class="wide">{{ r.value ?? (r.inherited ? t('dallo stile') : t('nessuno')) }}</small>
                <input type="color" [value]="r.value ?? r.inherited ?? '#ffffff'" (change)="r.set(value($event))"></span></label>
                @if (r.clear && r.value) { <button type="button" class="link" [attr.aria-label]="t('Togli {what}', { what: r.label.toLowerCase() })" (click)="r.clear()">{{ t('Togli') }}</button> }</div>
            }
            @case ('expr') {
              <div class="stack">{{ r.label }}<span class="expr">
                <button type="button" class="code" [attr.aria-label]="t('{label}, modifica formula', { label: r.label })" (click)="r.edit()">{{ r.value ?? r.none }}</button>
                @if (r.value) { <button type="button" class="link" (click)="r.clear()">{{ t('Togli') }}</button> }</span></div>
            }
            @case ('button') { <button type="button" class="b" [disabled]="r.off" (click)="r.run()">{{ r.label }}</button> }
            @case ('note') { <p class="note">{{ r.label }}</p> }
          }
        }
      </section>
    }
  `,
})
export class Properties {
  protected readonly t = t;
  protected readonly s = inject(Store);
  private readonly style = signal<string | null>(null);

  protected value = (e: Event) => (e.target as HTMLInputElement).value;
  protected readonly round = ops.round;
  protected checked = (e: Event) => (e.target as HTMLInputElement).checked;

  protected number(e: Event, set: (n: number | null) => void) {
    const input = e.target as HTMLInputElement;
    set(input.value === '' || Number.isNaN(input.valueAsNumber) ? null : ops.round(input.valueAsNumber));
  }

  protected readonly title = computed(() => {
    const all = this.s.selected();
    const m = this.s.shown();
    if (all.length > 1) return t('{n} oggetti', { n: all.length });
    if (all.length) return KIND()[all[0].kind];
    return this.s.band() !== null ? ops.bandName(m, this.s.band()!) : this.s.open() === null ? t('Report') : t('Sottoreport {open}', { open: this.s.open() });
  });

  protected readonly subtitle = computed(() => {
    const refs = this.s.refs();
    const m = this.s.shown();
    if (refs.length > 1) return t('Le modifiche valgono per tutti. Allineando comanda il primo selezionato.');
    if (refs.length) return t('in {band}', { band: ops.bandName(m, refs[0].b) });
    if (this.s.band() !== null) return m.bands[this.s.band()!].h === null ? t('Sezione a scorrimento') : t('Sezione a posizione libera');
    return this.s.open() === null ? t('Carta, stili e dati del documento') : t('Usa gli stili e le immagini del report');
  });

  protected readonly sections = computed<Section[]>(() => {
    const m = this.s.shown();
    const all = this.s.selected();
    if (all.length) return this.ofItems(m, all);
    return this.s.band() !== null ? this.ofBand(m, this.s.band()!) : this.ofReport(m);
  });

  // ----------------------------------------------------------------- objects

  private ofItems(m: Model, all: Item[]): Section[] {
    const o = all[0];
    const every = (...kinds: string[]) => all.every((x) => kinds.includes(x.kind));
    const only = (kinds: string[], f: (o: Item, m: Model) => void, key: string) =>
      this.s.setItems((x, now) => { if (kinds.includes(x.kind)) f(x, now); }, key);
    const out: Section[] = [];

    const num = (label: string, key: 'x' | 'y' | 'w' | 'h' | 'x2' | 'y2', least?: number): Row => ({
      t: 'num', label, unit: 'mm', step: 0.5, min: least, value: o[key] ?? 0,
      set: (n) => n !== null && this.s.setItems((x) => { if (x[key] !== undefined) x[key] = Math.max(least ?? -1000, n); }, key),
    });

    if (all.length === 1 && every('box', 'text')) out.push(this.content(o));
    if (all.length === 1 && every('image')) out.push(this.picture(o));
    if (every('barcode')) out.push(this.code(m, o, all.length === 1));
    if (all.length === 1 && every('chart')) out.push(...this.chart(m, o));
    if (all.length === 1 && every('crosstab')) out.push(...this.crosstab(m, o));
    if (all.length === 1 && every('subreport')) out.push(...this.subreport(m, o));
    if (every('box', 'rect', 'image', 'barcode', 'chart', 'crosstab', 'subreport')) {
      out.push({ title: t('Posizione'), rows: [num(t('Da sinistra'), 'x'), num(t('Dall’alto'), 'y', 0), num(t('Larghezza'), 'w', 1), num(t('Altezza'), 'h', 1)] });
    } else if (every('line')) {
      out.push({ title: t('Posizione'), rows: [num(t('Inizio, da sinistra'), 'x'), num(t('Inizio, dall’alto'), 'y', 0), num(t('Fine, da sinistra'), 'x2'), num(t('Fine, dall’alto'), 'y2', 0)] });
    } else if (every('space')) {
      out.push({ title: t('Spazio'), rows: [num(t('Altezza'), 'h', 0)] });
    }

    if (every('box', 'text', 'row')) out.push(this.type(m, o, every('box'), only));
    if (o.kind === 'row' && all.length === 1) out.push(...this.cells(m, o));

    const look: Row[] = [];
    if (every('line', 'rect', 'rule')) {
      look.push(
        { t: 'num', label: t('Spessore'), unit: 'pt', step: 0.25, min: 0, value: o.stroke ?? 0, set: (n) => n !== null && this.s.setItems((x) => { if (x.stroke !== undefined) x.stroke = Math.max(0, n); }, 'stroke') },
        { t: 'color', label: t('Colore'), value: o.color ?? '#000000', set: (v) => this.s.setItems((x) => (x.color = v), 'color') },
      );
    }
    if (every('image')) {
      look.push(
        { t: 'seg', label: t('Proporzioni'), value: o.stretch ? 'stretch' : 'contain', options: [['contain', t('Mantieni')], ['stretch', t('Riempi il riquadro')]], set: (v) => this.s.setItems((x) => (x.stretch = v === 'stretch'), 'stretch') },
      );
      if (!o.stretch) {
        look.push(
          { t: 'seg', label: t('Allineamento'), value: o.align ?? 'left', options: ALIGNS(), set: (v) => this.s.setItems((x) => (x.align = v as Align), 'align') },
          { t: 'seg', label: t('In verticale'), value: o.valign ?? 'top', options: VALIGNS(), set: (v) => this.s.setItems((x) => (x.valign = v as Item['valign']), 'valign') },
        );
      }
    }
    if (every('barcode')) {
      look.push({ t: 'color', label: t('Colore'), value: o.color ?? '#000000', set: (v) => this.s.setItems((x) => (x.color = v), 'color') });
    }
    if (every('box', 'rect', 'barcode', 'chart', 'crosstab')) {
      look.push({
        t: 'color', label: t('Sfondo'), value: o.fill ?? null,
        set: (v) => this.s.setItems((x) => (x.fill = v), 'fill'), clear: () => this.s.setItems((x) => (x.fill = null), 'fill'),
      });
    }
    if (every('box', 'rect', 'line')) {
      look.push({
        t: 'check', label: every('box') ? t('Cresce se il testo è lungo') : t('Segue i testi che crescono'), value: !!o.grow,
        set: (v) => this.s.setItems((x) => (x.grow = v), 'grow'),
      });
    }
    if (look.length) out.push({ title: t('Aspetto'), rows: look });

    out.push({ title: t('Visibilità'), rows: [this.when(o.when, this.s.refs()[0].b, (v) => this.s.setItems((x) => (x.when = v), 'when'))] });
    return out;
  }

  private picture(o: Item): Section {
    const ref = this.s.refs()[0];
    const fromData = (v: string) => this.s.change((m) => ops.pictureFrom(m, [ref], v));
    const content = o.content ?? '';
    const now = ops.format(content)?.expr ?? null;
    const rows: Row[] = [
      { t: 'note', label: o.src ? t('Nel modello, con il nome “{src}”.', { src: o.src }) : content ? t('Presa dai dati, in base64.') : t('Ancora nessuna immagine.') },
      { t: 'button', label: o.src ? t('Cambia file…') : t('Scegli un file…'), run: () => void this.s.choosePicture() },
      {
        t: 'expr', label: t('Oppure dai dati'), value: now ?? (content || null), none: t('scegli il campo…'), clear: () => fromData(''),
        edit: () => this.s.formula.set({
          title: t('Immagine dai dati'), value: now ?? '', band: ref.b, save: (v) => fromData(v.trim() && `{{ ${v} }}`),
        }),
      },
    ];
    const set = (v: string | null) => this.s.setItems((x) => (x.alt = v), 'alt');
    const text = o.alt ? ops.literal(o.alt) : '';
    const edit = () => this.s.formula.set({ title: t('Descrizione dell’immagine'), value: o.alt ?? '', band: ref.b, save: (v) => set(v.trim() || null) });
    if (text === null) rows.push({ t: 'expr', label: t('Descrizione per chi non la vede'), value: o.alt!, none: '', edit, clear: () => set(null) });
    else rows.push({ t: 'text', label: t('Descrizione per chi non la vede'), value: text, set: (v) => set(v.trim() ? ops.quoted(v.trim()) : null), fx: edit });
    return { title: t('Immagine'), rows };
  }

  private code(m: Model, o: Item, one: boolean): Section {
    const rows: Row[] = [{
      t: 'select', label: t('Tipo'), value: o.type!, options: SYMBOLOGIES,
      set: (v) => this.s.setItems((x) => ops.setSymbology(x, v as Symbology), 'type'),
    }, { t: 'note', label: HOLDS()[o.type as Symbology] }];
    if (one) rows.push(this.content(o).rows[0]);
    rows.push({ t: 'check', label: t('Scrivi il valore sotto'), value: !!o.caption, set: (v) => this.s.setItems((x) => (x.caption = v), 'caption') });
    if (o.caption) {
      rows.push({
        t: 'select', label: t('Stile del valore'), value: o.style ?? '',
        options: [['', t('Predefinito')], ...m.styles.map((s) => [s.name, s.name] as [string, string])],
        set: (v) => this.s.setItems((x) => (x.style = v || null), 'style'),
      });
    }
    return { title: t('Codice a barre'), rows };
  }

  /** The choice of a chart being written by hand, by its label. */
  private readonly writing = signal('');

  /** Pick an expression from a list, or write another. */
  private pick(label: string, value: string, options: Options, set: (v: string) => void): Row[] {
    const known = options.some(([v]) => v === value);
    const free = !known || this.writing() === label;
    const rows: Row[] = [{
      t: 'select', label, value: free ? WRITE : value, options: [...options, [WRITE, t('Formula…')]],
      set: (v) => {
        this.writing.set(v === WRITE ? label : '');
        if (v !== WRITE) set(v);
      },
    }];
    if (free) rows.push({ t: 'text', label: t('Formula'), value, set: (v) => v.trim() && set(v.trim()) });
    return rows;
  }

  private chart(m: Model, o: Item): Section[] {
    const set = (f: (x: Item) => void, key: string) => this.s.setItems(f, `chart ${key}`);
    const kind = o.type as ChartKind;
    const round = charts.isRound(o);
    const band = this.s.refs()[0].b;
    const groups = this.s.fields();
    const list = charts.listOf(m, band, o);
    const fields = groups.find((g) => g.list === list)?.fields ?? [];
    const keys = charts.keys(fields);
    const lists = charts.sources(m, band, groups.filter((g) => g.list).map((g) => g.list!));
    const values = o.values!;

    const data: Row[] = [
      { t: 'select', label: t('Tipo'), value: kind, options: CHARTS(), set: (v) => set((x) => charts.setKind(x, v as ChartKind), 'type') },
      { t: 'text', label: t('Titolo'), value: o.content ?? '', set: (v) => set((x) => (x.content = v), 'title') },
      ...this.pick(t('Righe di'), o.source ?? '', lists, (v) => set((x) => (x.source = v || null), 'source')),
      ...this.pick(PER()[kind], o.by!, keys, (v) => set((x) => charts.change(x, fields, (y) => (y.by = v)), 'by')),
    ];
    values.forEach((v, i) => {
      const n = values.length > 1 ? ` ${i + 1}` : '';
      data.push(...this.pick(t('Valore{n}', { n }), v.of, charts.measures(fields), (of) => set((x) => charts.change(x, fields, (y) => charts.setMeasure(y, i, of, fields)), `of ${i}`)));
      if (!n) return;
      data.push(
        { t: 'text', label: t('Nome del valore{n}', { n }), value: v.name, set: (name) => set((x) => (x.values![i].name = name), `name ${i}`) },
        { t: 'button', label: t('Togli il valore{n}', { n }), run: () => set((x) => x.values!.splice(i, 1), '') },
      );
    });
    if (!round && !o.series && values.length < charts.COLORS.length) {
      const taken = values.map((v) => v.of);
      const next = charts.measures(fields).find(([v]) => !taken.includes(v)) ?? ['count()', ''];
      data.push({
        t: 'button', label: t('Aggiungi un valore'),
        run: () => set((x) => {
          // With two to tell apart, both need a name.
          x.values![0].name ||= t('Valore {n}', { n: 1 });
          x.values!.push(charts.measure(next[0], next[1]));
        }, ''),
      });
    }
    if (!round && values.length === 1) {
      data.push(...this.pick(t('Una serie per'), o.series ?? '', [['', t('nessuna divisione')], ...keys], (v) => set((x) => charts.setSeries(x, v || null), 'series')));
    }

    const choice: Row[] = [
      {
        t: 'select', label: t('In ordine'), value: o.order ?? '', options: [['', t('Come nei dati')], ['desc', t('Dal più grande')], ['asc', t('Dal più piccolo')]],
        set: (v) => set((x) => (x.order = (v || null) as Item['order']), 'order'),
      },
      {
        t: 'text', label: t('Solo i primi (vuoto: tutti)'), value: o.first ?? '', set: (v) => {
          const n = ops.howMany(v);
          if (n === undefined) return this.s.say(t('Scrivi quanti mostrarne, da 1 in su, o il nome di un parametro.'));
          set((x) => charts.setFirst(x, n), 'first');
        },
      },
    ];
    if (o.first) {
      const name = o.others ? ops.literal(o.others) : '';
      choice.push({
        t: 'text', label: t('Riunisci gli altri con il nome (vuoto: li toglie)'), value: name ?? o.others!,
        // A formula stays one.
        set: (v) => set((x) => (x.others = !v.trim() ? null : name === null ? v.trim() : ops.quoted(v.trim())), 'others'),
      });
    }

    const look: Row[] = [];
    if (charts.canStack(o)) {
      look.push({
        t: 'seg', label: t('Serie'), value: o.percent ? 'percent' : o.stacked ? 'stacked' : '',
        options: [['', kind === 'area' ? t('Sovrapposte') : t('Affiancate')], ['stacked', t('Impilate')], ['percent', t('In percentuale')]],
        set: (v) => set((x) => { x.percent = v === 'percent'; x.stacked = v !== ''; }, 'stacked'),
      });
    }
    look.push(
      { t: 'check', label: t('Scrivi i valori'), value: !!o.labels, set: (v) => set((x) => (x.labels = v), 'labels') },
      { t: 'select', label: t('Legenda'), value: o.legend ?? '', options: LEGENDS(), set: (v) => set((x) => (x.legend = (v || null) as Item['legend']), 'legend') },
      {
        t: 'select', label: t('Stile dei testi'), value: o.style ?? '',
        options: [['', t('Predefinito, piccolo')], ...m.styles.map((s) => [s.name, s.name] as [string, string])],
        set: (v) => set((x) => (x.style = v || null), 'style'),
      },
    );
    for (let i = 0; i < charts.colorsOf(o); i++) {
      const own = o.colors![i] ?? charts.COLORS[i];
      look.push({
        t: 'color', label: charts.colorsOf(o) > 1 ? t('Colore {i}', { i: i + 1 }) : t('Colore'), value: own,
        set: (v) => set((x) => charts.setColor(x, i, v), `color ${i}`),
      });
    }
    if (round) look.push({ t: 'note', label: t('Le fette prendono i colori nell’ordine dei dati, così restano gli stessi in ogni grafico.') });
    return [{ title: t('Grafico'), rows: data }, { title: t('Quali mostrare'), rows: choice }, { title: t('Come si presenta'), rows: look }];
  }

  /** A name kept as an expression: text as it reads, or a formula as it is. */
  private named(label: string, e: string | null, set: (e: string | null) => void): Row {
    const text = e === null ? '' : ops.literal(e);
    return {
      t: 'text', label, value: text ?? e!,
      // A formula stays one.
      set: (v) => set(!v.trim() ? null : text === null ? v.trim() : ops.quoted(v.trim())),
    };
  }

  private crosstab(m: Model, o: Item): Section[] {
    const set = (f: (x: Item) => void, key: string) => this.s.setItems(f, `crosstab ${key}`);
    const band = this.s.refs()[0].b;
    const groups = this.s.fields();
    const list = charts.listOf(m, band, o);
    const fields = groups.find((g) => g.list === list)?.fields ?? [];
    const keys = charts.keys(fields);
    const lists = charts.sources(m, band, groups.filter((g) => g.list).map((g) => g.list!));

    const side = (which: crosstabs.Side): Section => {
      const title = which === 'rows' ? t('Righe') : t('Colonne');
      const rows: Row[] = [];
      o[which]!.forEach((a, i) => {
        const n = i ? t(' (livello {n})', { n: i + 1 }) : '';
        const edit = (f: (x: typeof a) => void, key: string) => set((x) => f(x[which]![i]), `${which} ${i} ${key}`);
        rows.push(...this.pick(which === 'rows' ? t('Una riga per{n}', { n }) : t('Una colonna per{n}', { n }), a.by, keys, (v) => set((x) => crosstabs.setBy(x, which, i, v, fields), `${which} ${i} by`)));
        if (which === 'rows') rows.push({ t: 'text', label: t('Intestazione{n}', { n }), value: a.name, set: (v) => edit((x) => (x.name = v), 'name') });
        const how = crosstabs.ordering(o, a);
        rows.push(
          {
            t: 'select', label: t('In ordine{n}', { n }), value: how, options: how === 'other' ? [...ORDERS(), ['other', t('Per una formula')]] : ORDERS(),
            set: (v) => set((x) => crosstabs.setOrdering(x, which, i, v as crosstabs.Ordering), `${which} ${i} order`),
          },
          {
            t: 'text', label: t('Solo i primi{n} (vuoto: tutti)', { n }), value: a.first ?? '', set: (v) => {
              const many = ops.howMany(v);
              if (many === undefined) return this.s.say(t('Scrivi quanti mostrarne, da 1 in su, o il nome di un parametro.'));
              edit((x) => crosstabs.setFirst(x, many), 'first');
            },
          },
        );
        if (a.first) rows.push(this.named(t('Riunisci gli altri con il nome{n} (vuoto: li toglie)', { n }), a.others, (v) => edit((x) => (x.others = v), 'others')));
        rows.push(this.named(t('Nome del totale{n} (vuoto: nessuno)', { n }), a.total, (v) => edit((x) => (x.total = v), 'total')));
        if (which === 'columns' || o.rows!.length > 1) {
          rows.push({ t: 'button', label: which === 'rows' ? t('Togli la riga{n}', { n }) : t('Togli la colonna{n}', { n }), run: () => set((x) => crosstabs.removeAxis(x, which, i), '') });
        }
      });
      if (o[which]!.length < crosstabs.MOST[which] && keys.length) {
        rows.push({
          t: 'button', label: !o[which]!.length ? t('Dividi in colonne') : which === 'rows' ? t('Aggiungi un livello di righe') : t('Aggiungi un livello di colonne'),
          run: () => set((x) => crosstabs.addAxis(x, which, fields), ''),
        });
      }
      return { title, rows };
    };

    const values: Row[] = this.pick(t('Righe di'), o.source ?? '', lists, (v) => set((x) => (x.source = v || null), 'source'));
    const several = o.values!.length > 1;
    o.values!.forEach((v, i) => {
      const n = several ? ` ${i + 1}` : '';
      values.push(
        ...this.pick(t('Valore{n}', { n }), v.of, charts.measures(fields), (of) => set((x) => crosstabs.setMeasure(x, i, of, fields), `of ${i}`)),
        { t: 'select', label: t('Mostra{n}', { n }), value: v.share ?? '', options: SHARES(), set: (s) => set((x) => (x.values![i].share = (s || null) as typeof v.share), `share ${i}`) },
      );
      // One value alone has its name printed only when there are no columns.
      if (several || !o.columns!.length) {
        values.push({ t: 'text', label: t('Nome del valore{n}', { n }), value: v.name, set: (name) => set((x) => (x.values![i].name = name), `name ${i}`) });
      }
      if (several) values.push({ t: 'button', label: t('Togli il valore{n}', { n }), run: () => set((x) => crosstabs.removeMeasure(x, i), '') });
    });
    if (o.values!.length < crosstabs.MOST.values) {
      values.push({ t: 'button', label: t('Aggiungi un valore'), run: () => set((x) => crosstabs.addMeasure(x, fields), '') });
    }

    const style = (label: string, key: 'style' | 'head' | 'totals', none: string): Row => ({
      t: 'select', label, value: o[key] ?? '', options: [['', none], ...m.styles.map((s) => [s.name, s.name] as [string, string])],
      set: (v) => set((x) => (x[key] = v || null), key),
    });
    const fill = (label: string, key: 'headFill' | 'totalFill'): Row => ({
      t: 'color', label, value: o[key] ?? null, set: (v) => set((x) => (x[key] = v), key), clear: () => set((x) => (x[key] = null), key),
    });
    const look: Row[] = [
      style(t('Stile delle celle'), 'style', t('Predefinito, piccolo')),
      style(t('Stile delle intestazioni'), 'head', t('Come le celle')),
      style(t('Stile dei totali'), 'totals', t('Come le celle')),
      fill(t('Sfondo delle intestazioni'), 'headFill'),
      fill(t('Sfondo dei totali'), 'totalFill'),
      { t: 'seg', label: t('Linee'), value: o.grid!, options: [['none', t('Nessuna')], ['rows', t('Tra le righe')], ['all', t('Tutte')]], set: (v) => set((x) => (x.grid = v as Item['grid']), 'grid') },
    ];
    if (o.grid !== 'none') look.push({ t: 'color', label: t('Colore delle linee'), value: o.color!, set: (v) => set((x) => (x.color = v), 'color') });
    look.push(
      { t: 'check', label: t('Allarga le colonne fino a riempire la larghezza'), value: !!o.stretch, set: (v) => set((x) => (x.stretch = v), 'stretch') },
      { t: 'num', label: t('Colonne larghe almeno'), unit: 'mm', step: 1, min: 0, value: o.cell ?? null, set: (n) => set((x) => (x.cell = n || null), 'cell') },
    );
    const drawn = this.s.chartOf(m, band, o);
    const tall = typeof drawn === 'object' ? drawn.tall : undefined;
    if (tall !== undefined && tall > o.h!) {
      look.push({ t: 'note', label: t('Nel report si allunga con i dati: ora è alta {tall} mm, e spinge in basso quello che ha sotto.', { tall: Math.ceil(tall) }) });
    }
    return [{ title: t('Valori'), rows: values }, side('rows'), side('columns'), { title: t('Come si presenta'), rows: look }];
  }

  private subreport(m: Model, o: Item): Section[] {
    const change = (f: (now: Model, x: Item) => void, key = '') => {
      const ref = this.s.refs()[0];
      this.s.change((now) => f(now, ops.at(now, ref)), key && `subreport ${key}`);
    };
    const name = o.report!;
    const r = m.reports.find((x) => x.name === name);
    const band = this.s.refs()[0].b;
    const uses = subreports.uses(m, name);

    const which: Row[] = [
      { t: 'button', label: t('Apri il sottoreport'), run: () => this.s.enter(name), off: !r },
      { t: 'text', label: t('Nome'), value: name, set: (v) => this.renamed(name, v) },
    ];
    if (m.reports.length > 1) {
      which.push({ t: 'select', label: t('Stampa'), value: name, options: m.reports.map((x) => [x.name, x.name]), set: (v) => change((now, x) => subreports.show(now, x, v)) });
    }
    if (uses > 1) {
      which.push(
        { t: 'note', label: t('Lo mostrano {uses} oggetti: quello che cambi dentro vale per tutti.', { uses }) },
        { t: 'button', label: t('Fanne una copia a parte'), run: () => change((now, x) => subreports.part(now, x)) },
      );
    }

    const lists = this.s.fields();
    const list = ops.listOf(m, m.bands[band]);
    const here = [...(lists.find((g) => list !== null && g.list === list)?.fields ?? []), ...ops.paramFields(m), ...lists[0].fields];
    const documents: Options = [['', t('lo stesso del report')], ...(list === null ? [] : [['row', t('il record della sezione')] as [string, string]])];
    const data: Row[] = this.pick(t('Dati'), o.data ?? '', documents, (v) => change((_, x) => (x.data = v || null), 'data'));

    // With a document of its own, what it finds there needs no link.
    const inner = o.data === null ? subreports.listIn(m, o) : null;
    const there = (inner !== null && lists.find((g) => g.list === inner)?.fields) || [];
    const options = (all: Field[], now: string): Options => {
      const known = all.filter((f) => f.type !== 'image').map((f): [string, string] => [f.path, f.label]);
      return known.some(([v]) => v === now) ? known : [...known, [now, now]];
    };
    const links = subreports.links(m, o);
    links.forEach((l, i) => {
      const n = links.length > 1 ? ` ${i + 1}` : '';
      data.push(
        { t: 'select', label: t('Collega{n}: qui', { n }), value: l.here, options: options(here, l.here), set: (v) => change((_, x) => subreports.give(x, l.param, v)) },
        { t: 'select', label: t('uguale a{n}', { n }), value: l.there, options: options(there, l.there), set: (v) => change((now, x) => subreports.setThere(now, x, l.param, v)) },
        { t: 'button', label: t('Togli il collegamento{n}', { n }), run: () => change((now, x) => subreports.removeLink(now, x, l.param)) },
      );
    });
    if (here.length && there.length) {
      if (!links.length && list !== null) data.push({ t: 'note', label: t('Senza collegamento stampa tutte le sue righe ogni volta.') });
      data.push({ t: 'button', label: t('Aggiungi un collegamento'), run: () => change((now, x) => subreports.addLink(now, x, here, there)) });
    }

    const params = (r?.params ?? []).filter((p) => !links.some((l) => l.param === p.name)).map((p): Row => {
      const now = o.params!.find((x) => x.name === p.name)?.of ?? null;
      const set = (v: string | null) => change((_, x) => subreports.give(x, p.name, v));
      return {
        t: 'expr', label: p.label ?? p.name, value: now, none: p.default ? t('predefinito: {value}', { value: p.default }) : t('non indicato'), clear: () => set(null),
        edit: () => this.s.formula.set({ title: t('Parametro {name}', { name: p.name }), value: now ?? '', band, save: (v) => set(v.trim() || null) }),
      };
    });

    const sheet = this.s.sheetOf(m, band, o);
    const tall = typeof sheet === 'object' ? sheet.tall : undefined;
    const size = tall === null ? t('Nel report si allunga con i dati: la prima volta è più lungo di una pagina, e continua sulle seguenti.')
      : tall !== undefined && tall > o.h! ? t('Nel report si allunga con i dati: la prima volta è alto {tall} mm, e spinge in basso quello che ha sotto.', { tall: Math.ceil(tall) }) : '';
    if (size) which.push({ t: 'note', label: size });
    return [
      { title: t('Sottoreport'), rows: which }, { title: t('Quali dati'), rows: data },
      ...(params.length ? [{ title: t('Parametri'), rows: params }] : []),
    ];
  }

  private renamed(from: string, to: string) {
    if (ops.asName(to) === from) return;
    if (!this.s.renameReport(from, to)) this.s.say(t('Quel nome è già di un altro sottoreport, o non ha lettere.'));
  }

  private content(o: Item): Section {
    const text = o.content ?? '';
    const ref = this.s.refs()[0];
    const f = ops.format(text);
    const rows: Row[] = [{
      t: 'text', label: t('Contenuto'), long: true, value: text,
      set: (v) => this.s.setItems((x) => (x.content = v.replace(/\s*\n\s*/g, ' ')), 'content'),
      fx: () => this.s.formula.set({
        title: f ? t('Modifica formula') : t('Aggiungi una formula al testo'), value: f?.expr ?? '', band: ref.b,
        save: (v) => this.s.change((m) => {
          const x = ops.at(m, ref);
          x.content = f ? `{{ ${v}${f.filter && ` | ${f.filter}`} }}` : `${text} {{ ${v} }}`.trim();
        }),
      }),
    }];
    if (f) {
      const c = ops.calc(f.expr);
      const number = /^(money|num)/.test(f.filter) || this.s.fields().some((g) => g.fields.some((x) => x.path === f.expr && x.type === 'number'));
      if (c && (number || c.how !== 'value')) rows.push(...this.calc(c, ref.b, f.filter));
      const options = FORMATS().some(([v]) => v === f.filter) ? FORMATS() : [...FORMATS(), [f.filter, f.filter] as [string, string]];
      rows.push({
        t: 'select', label: t('Formato'), value: f.filter, options,
        set: (v) => this.s.setItems((x) => (x.content = ops.withFormat(x.content ?? '', v)), 'format'),
      });
    }
    return { title: t('Testo'), rows };
  }

  /** A field as it is, or a total of it: what a summary is, without a formula. */
  private calc(c: ops.Calc, band: number, filter: string): Row[] {
    const set = (now: Partial<ops.Calc>) =>
      this.s.setItems((x) => (x.content = `{{ ${ops.calcText({ ...c, ...now })}${filter && ` | ${filter}`} }}`), 'calc');
    const rows: Row[] = [{ t: 'select', label: t('Mostra'), value: c.how, options: TOTALS(), set: (v) => set({ how: v as ops.Total }) }];
    if (c.how === 'value') return rows;
    const options = ops.calcRows(this.s.shown(), band);
    if (!options.some(([v]) => v === c.rows)) options.push([c.rows, c.rows]);
    // One place to count from is no choice.
    if (options.length > 1) rows.push({ t: 'select', label: t('Su quali righe'), value: c.rows, options, set: (v) => set({ rows: v }) });
    if (c.how === 'running') rows.push({ t: 'note', label: t('Somma le righe stampate fin qui, compresa questa.') });
    return rows;
  }

  private type(m: Model, o: Item, box: boolean, only: (k: string[], f: (o: Item, m: Model) => void, key: string) => void): Section {
    const set = (f: (o: Item, m: Model) => void, key: string) => only(['box', 'text', 'row'], f, key);
    const rows: Row[] = [{
      t: 'select', label: t('Stile'), value: o.style ?? '',
      options: [['', t('Predefinito')], ...m.styles.map((s) => [s.name, s.name] as [string, string])],
      set: (v) => set((x) => (x.style = v || null), 'style'),
    }];
    if (box) {
      const font = ops.fontOf(m, o);
      const style = ops.styleOf(m, o.style);
      const families = this.families(m);
      const bold = !!font?.style.includes('bold');
      const italic = !!font?.style.includes('italic');
      const face = (b: boolean, i: boolean): FaceStyle => (b && i ? 'bold-italic' : b ? 'bold' : i ? 'italic' : 'regular');
      rows.push(
        {
          t: 'select', label: t('Carattere'), value: font?.families[0] ?? '', options: families,
          set: (v) => set((x, now) => (x.font = ops.face(now, familiesFor(now, v), ops.fontOf(now, x)?.style ?? 'regular')), 'family'),
        },
        {
          t: 'check', label: t('Grassetto'), value: bold,
          set: (v) => set((x, now) => { const f = ops.fontOf(now, x); if (f) x.font = ops.face(now, f.families, face(v, f.style.includes('italic'))); }, 'bold'),
        },
        {
          t: 'check', label: t('Corsivo'), value: italic,
          set: (v) => set((x, now) => { const f = ops.fontOf(now, x); if (f) x.font = ops.face(now, f.families, face(f.style.includes('bold'), v)); }, 'italic'),
        },
        {
          t: 'num', label: t('Dimensione'), unit: 'pt', step: 0.5, min: 1, value: o.size ?? style?.size ?? null,
          set: (n) => set((x) => (x.size = n === null ? null : Math.max(1, n)), 'size'),
        },
        {
          t: 'color', label: t('Colore'), value: o.color ?? null, inherited: style?.color ?? '#000000',
          set: (v) => set((x) => (x.color = v), 'color'), clear: () => set((x) => (x.color = null), 'color'),
        },
      );
    }
    if (o.kind !== 'row') {
      rows.push({ t: 'seg', label: t('Allineamento'), value: ops.alignOf(m, o), options: ALIGNS(), set: (v) => set((x) => { if (x.kind !== 'row') x.align = v as Align; }, 'align') });
    }
    if (box) {
      rows.push({ t: 'seg', label: t('In verticale'), value: o.valign ?? 'top', options: VALIGNS(), set: (v) => set((x) => (x.valign = v as Item['valign']), 'valign') });
    }
    return { title: t('Carattere'), rows };
  }

  private cells(m: Model, o: Item): Section[] {
    const set = (i: number, f: (c: Cell) => void, key: string) => this.s.setItems((x) => f(x.cells![i]), `${key}${i}`);
    const header: Section = {
      title: t('Riga'),
      rows: [{ t: 'check', label: t('È l’intestazione della tabella'), value: !!o.header, set: (v) => this.s.setItems((x) => (x.header = v), 'header') }],
    };
    return [header, ...(o.cells ?? []).map((c, i): Section => ({
      title: t('Colonna {i}', { i: i + 1 }),
      rows: [
        { t: 'text', label: t('Contenuto'), value: c.content, set: (v) => set(i, (x) => (x.content = v), 'content') },
        { t: 'num', label: t('Larghezza'), unit: 'mm', step: 1, min: 1, value: c.w, set: (n) => n !== null && set(i, (x) => (x.w = Math.max(1, n)), 'w') },
        {
          t: 'seg', label: t('Allineamento'), options: ALIGNS(),
          value: c.align ?? ops.styleOf(m, c.style ?? o.style)?.align ?? 'left',
          set: (v) => set(i, (x) => (x.align = v as Align), 'align'),
        },
      ],
    }))];
  }

  private when(value: string | null, band: number, save: (v: string | null) => void): Row {
    return {
      t: 'expr', label: t('Stampa solo se'), value, none: t('sempre'), clear: () => save(null),
      edit: () => this.s.formula.set({ title: t('Stampa solo se'), value: value ?? '', band, save }),
    };
  }

  // ---------------------------------------------------------------- sections

  private ofBand(m: Model, band: number): Section[] {
    const b = m.bands[band];
    const set = (f: (x: Model['bands'][number]) => void, key = '') => this.s.change((now) => f(now.bands[band]), key && `${key} ${band}`);
    const lists = [
      ...m.data.map((d) => [`data.${d.name}`, t('{name} (filtro e gruppi)', { name: d.name })] as [string, string]),
      ...this.s.fields().filter((g) => g.list).map((g) => [g.list!, ops.listName(g.list!)] as [string, string]),
    ];
    const pick = (key: 'source' | 'over', label: string, none: string): Row => {
      const now = b[key];
      const options: Options = [['', none], ...lists];
      if (now && !lists.some(([v]) => v === now)) options.push([now, now]);
      return { t: 'select', label, value: now ?? '', options, set: (v) => set((x) => (x[key] = v || null)) };
    };
    const out: Section[] = [];
    if (b.h === null) {
      out.push({
        title: t('Posizione'), rows: [
          { t: 'note', label: t('Qui gli oggetti stanno uno sotto l’altro. Convertendola li sposti liberamente, ma la sezione non si divide più tra due pagine.') },
          { t: 'button', label: t('Converti in posizione libera'), run: () => this.s.place(band) },
        ],
      });
    } else {
      out.push({
        title: t('Aspetto'), rows: [
          {
            t: 'num', label: t('Altezza'), unit: 'mm', step: 0.5, min: ops.leastHeight(b), value: b.h,
            set: (n) => n !== null && set((x) => (x.h = Math.max(ops.leastHeight(x), n)), 'h'),
          },
          { t: 'color', label: t('Sfondo'), value: b.fill, set: (v) => set((x) => (x.fill = v), 'fill'), clear: () => set((x) => (x.fill = null)) },
        ],
      });
    }
    const rows: Row[] = [];
    if (b.kind === 'detail') rows.push(pick('source', t('Ripeti per ogni riga di'), t('una volta sola')));
    if (b.source === null && b.group === null) rows.push(pick('over', t('Totali calcolati su'), t('niente')));
    if (b.group !== null) rows.push({ t: 'note', label: t('Si stampa per ogni gruppo “{group}”. I totali contano le righe del gruppo.', { group: b.group }) });
    if (b.kind === 'detail' || b.group !== null) rows.push({ t: 'button', label: t('Gruppi e ordinamento…'), run: () => this.s.dialog.set('groups') });
    if (rows.length) out.push({ title: t('Dati'), rows });
    out.push({ title: t('Visibilità'), rows: [this.when(b.when, band, (v) => set((x) => (x.when = v)))] });

    const go = (by: -1 | 1) => this.s.select([], this.s.change((now) => ops.shiftBand(now, band, by)));
    const order: Row[] = [];
    if (m.bands.filter((x) => x.kind === b.kind && x.group === b.group).length > 1) {
      order.push({ t: 'button', label: t('Sposta su'), run: () => go(-1) }, { t: 'button', label: t('Sposta giù'), run: () => go(1) });
    }
    order.push({ t: 'button', label: t('Elimina la sezione'), run: () => this.s.removeBand(band) });
    out.push({ title: t('Sezione'), rows: order });
    return out;
  }

  // ------------------------------------------------------------------ report

  private ofReport(m: Model): Section[] {
    if (m.inside !== undefined) return this.ofSubreport(m);
    const page = (f: (p: Model['page']) => void, key: string) => this.s.change((now) => f(now.page), `page ${key}`);
    const wide = m.page.w > m.page.h;
    const known = Object.entries(PAPER).find(([, [w, h]]) => near(w, Math.min(m.page.w, m.page.h)) && near(h, Math.max(m.page.w, m.page.h)))?.[0];
    const paper = (name: string, lie: boolean) => page((p) => {
      const [w, h] = PAPER[name] ?? [Math.min(p.w, p.h), Math.max(p.w, p.h)];
      [p.w, p.h] = lie ? [h, w] : [w, h];
      p.keyword = lie || !PAPER[name] ? null : name;
    }, 'paper');
    const side = (label: string, key: 'top' | 'right' | 'bottom' | 'left'): Row => ({
      t: 'num', label, unit: 'mm', step: 1, min: 0, value: m.page[key], set: (n) => n !== null && page((p) => (p[key] = Math.max(0, n)), key),
    });
    const long = (label: string, key: 'w' | 'h'): Row => ({
      t: 'num', label, unit: 'mm', step: 1, min: 20, value: m.page[key],
      set: (n) => n !== null && page((p) => { p[key] = Math.max(20, n); p.keyword = null; }, key),
    });
    const size: Row[] = [
      { t: 'select', label: t('Formato'), value: known ?? '', options: [...Object.keys(PAPER).map((k) => [k, k] as [string, string]), ['', t('Su misura')]], set: (v) => paper(v, wide) },
      { t: 'seg', label: t('Orientamento'), value: wide ? 'h' : 'v', options: [['v', t('Verticale')], ['h', t('Orizzontale')]], set: (v) => paper(known ?? '', v === 'h') },
    ];
    if (!known) size.push(long(t('Larghezza'), 'w'), long(t('Altezza'), 'h'));

    const meta = (key: string, label: string): Row => ({
      t: 'text', label, value: m.meta.find(([k]) => k === key)?.[1] ?? '',
      set: (v) => this.s.change((now) => {
        const pair = now.meta.find(([k]) => k === key);
        if (!v.trim()) now.meta = now.meta.filter(([k]) => k !== key);
        else if (pair) pair[1] = v;
        else now.meta.push([key, v]);
      }, `meta ${key}`),
    });
    return [
      { title: t('Foglio'), rows: size },
      { title: t('Margini'), rows: [side(t('Sopra'), 'top'), side(t('Destra'), 'right'), side(t('Sotto'), 'bottom'), side(t('Sinistra'), 'left')] },
      { title: t('Documento'), rows: [meta('title', t('Titolo')), meta('author', t('Autore')), meta('lang', t('Lingua')), meta('locale', t('Formato dei numeri'))] },
      ...(m.reports.length ? [this.reports(m)] : []),
      this.styles(m),
    ];
  }

  private ofSubreport(m: Model): Section[] {
    const uses = subreports.uses(m, m.inside!);
    return [
      {
        title: t('Sottoreport'), rows: [
          { t: 'text', label: t('Nome'), value: m.inside!, set: (v) => this.renamed(m.inside!, v) },
          { t: 'note', label: t('Largo {w} mm, come il riquadro che lo mostra nel report.', { w: ops.round(m.page.w) }) },
          ...(uses > 1 ? [{ t: 'note', label: t('Lo mostrano {uses} oggetti.', { uses }) } as Row] : []),
          { t: 'button', label: t('Parametri…'), run: () => this.s.dialog.set('params') },
          { t: 'button', label: t('Torna al report'), run: () => this.s.enter(null) },
        ],
      },
      this.styles(m),
    ];
  }

  private reports(m: Model): Section {
    return {
      title: t('Sottoreport'), rows: m.reports.flatMap((r): Row[] => [
        { t: 'button', label: t('Apri {name}', { name: r.name }), run: () => this.s.enter(r.name) },
        ...(subreports.uses(m, r.name) ? [] : [
          { t: 'note', label: t('{name} non è mostrato da nessun oggetto.', { name: r.name }) } as Row,
          { t: 'button', label: t('Elimina {name}', { name: r.name }), run: () => this.s.dropReport(r.name) } as Row,
        ]),
      ]),
    };
  }

  private styles(m: Model): Section {
    const add: Row = {
      t: 'button', label: t('Nuovo stile'), run: () => {
        const name = free(t('stile'), m.styles.map((s) => s.name));
        this.s.change((now) => {
          const like = ops.styleOf(now, null);
          const font = like?.font ?? ops.face(now, familiesFor(now, 'Inter'), 'regular');
          now.styles.push({ name, font, size: 10, color: '#000000', leading: 1.25, align: 'left', role: 'p', comments: [] });
        });
        this.style.set(name);
      },
    };
    const st = m.styles.find((x) => x.name === this.style()) ?? m.styles[0];
    if (!st) return { title: t('Stili'), rows: [add] };
    const set = (f: (x: Style, now: Model) => void, key: string) =>
      this.s.change((now) => f(now.styles.find((x) => x.name === st.name)!, now), `style ${key} ${st.name}`);
    const font = m.fonts.find((f) => f.id === st.font);
    const faces: Options = [['regular', t('Normale')], ['bold', t('Grassetto')], ['italic', t('Corsivo')], ['bold-italic', t('Grassetto corsivo')]];
    return {
      title: t('Stili'), rows: [
        { t: 'select', label: t('Stile'), value: st.name, options: m.styles.map((x) => [x.name, x.name]), set: (v) => this.style.set(v) },
        {
          t: 'text', label: t('Nome'), value: st.name, set: (v) => {
            const name = v.trim().replace(/[\s:|{}@]+/g, '-');
            if (!name || m.styles.some((x) => x.name === name)) return;
            this.s.change((now) => ops.renameStyle(now, st.name, name));
            this.style.set(name);
          },
        },
        { t: 'select', label: t('Carattere'), value: font?.families[0] ?? '', options: this.families(m), set: (v) => set((x, now) => (x.font = ops.face(now, familiesFor(now, v), font?.style ?? 'regular')), 'family') },
        { t: 'select', label: t('Peso'), value: font?.style ?? 'regular', options: faces, set: (v) => set((x, now) => (x.font = ops.face(now, font?.families ?? ['Inter'], v as FaceStyle)), 'face') },
        { t: 'num', label: t('Dimensione'), unit: 'pt', step: 0.5, min: 1, value: st.size, set: (n) => n !== null && set((x) => (x.size = Math.max(1, n)), 'size') },
        { t: 'num', label: t('Interlinea'), unit: '×', step: 0.05, min: 0.5, value: st.leading, set: (n) => n !== null && set((x) => (x.leading = Math.max(0.5, n)), 'leading') },
        { t: 'color', label: t('Colore'), value: st.color, set: (v) => set((x) => (x.color = v), 'color') },
        { t: 'seg', label: t('Allineamento'), value: st.align, options: ALIGNS(), set: (v) => set((x) => (x.align = v as Align), 'align') },
        { t: 'select', label: t('Ruolo nel documento'), value: st.role, options: ROLES().some(([v]) => v === st.role) ? ROLES() : [...ROLES(), [st.role, st.role]], set: (v) => set((x) => (x.role = v), 'role') },
        add,
        {
          t: 'button', label: t('Elimina questo stile'), off: m.styles.length < 2 || ops.styleUsed(m, st.name),
          run: () => this.s.change((now) => (now.styles = now.styles.filter((x) => x.name !== st.name))),
        },
      ],
    };
  }

  /** Families the template names first, and the usual ones. */
  private families(m: Model): Options {
    const own = m.fonts.map((f) => f.families[0]).filter(Boolean);
    return [...new Set([...own, ...FAMILIES])].sort().map((f) => [f, f]);
  }
}

/** The list a template already uses for a family, with its fallbacks. */
function familiesFor(m: Model, family: string): string[] {
  return m.fonts.find((f) => f.families[0] === family)?.families ?? [family, 'Arial', 'Liberation Sans', 'DejaVu Sans'];
}

function free(base: string, taken: string[]): string {
  let n = 1;
  while (taken.includes(`${base}-${n}`)) n++;
  return `${base}-${n}`;
}

const near = (a: number, b: number) => Math.abs(a - b) < 0.5;

const KIND = (): Record<Item['kind'], string> => ({
  box: t('Testo'), line: t('Linea'), rect: t('Riquadro'), text: t('Testo'), row: t('Riga di tabella'), rule: t('Linea'), space: t('Spazio'),
  image: t('Immagine'), barcode: t('Codice a barre'), chart: t('Grafico'), crosstab: t('Tabella incrociata'),
  subreport: t('Sottoreport'),
});

/** What the toolbar offers to add. */
export const BANDS = (): [BandKind, string][] => ops.KINDS.filter((k) => !k.startsWith('group')).map((k) => [k, ops.KIND_NAMES()[k]]);
