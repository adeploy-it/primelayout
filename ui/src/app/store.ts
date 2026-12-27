import { Injectable, computed, effect, inject, signal, untracked, type WritableSignal } from '@angular/core';

import { blank } from './blank';
import { Engine, StudioEngine, WebEngine, type Answer, type Failure, type Rendered, type Report, type Session } from './engine';
import * as charts from './charts';
import * as crosstabs from './crosstabs';
import { t } from './i18n';
import * as ops from './ops';
import { chooseFile, readPicture } from './pictures';
import { newer, quiet, version } from './reload';
import { download, place } from './saving';
import * as subreports from './subreports';
import type { Band, Field, Item, ItemKind, Model, Ref } from './types';

export type Mode = 'design' | 'preview' | 'text' | 'data';
export type Tool = 'box' | 'line' | 'rect' | 'image' | 'barcode' | 'chart' | 'crosstab' | 'subreport' | null;

export interface FormulaRequest {
  title: string;
  value: string;
  band: number | null;
  /** The data set it belongs to, instead of a section. */
  set?: number;
  save: (value: string) => void;
}

export interface Problem {
  message: string;
  band: number | null;
  item: number | null;
  page: number | null;
  mode: Mode | null;
  /** The data set to look at. */
  set: number | null;
  /** The subreport it is in. */
  report: string | null;
}

/** The template before an edit, and what was open when it was made. */
interface Step {
  model: Model;
  open: string | null;
}

const EMPTY: Model = {
  version: '0.2', leading: [], meta: [], metaComments: [], fonts: [], styles: [], params: [], data: [], images: [], reports: [],
  bands: [], trailing: [],
  page: { w: 210, h: 297, keyword: 'A4', top: 15, right: 15, bottom: 15, left: 15, comments: [] },
};

const UNDO_STEPS = 200;
/** Edits of the same field closer than this are one step back. */
const SAME_EDIT_MS = 1200;
const AUTOSAVE = 'primelayout';
/** What was open when the page reloaded for a newer one of itself. */
const RELOAD = 'primelayout-reload';
const NOT_INSIDE = () => t('Un sottoreport non può stare dentro un altro: torna al report per aggiungerlo.');

@Injectable({ providedIn: 'root' })
export class Store {
  readonly engine = inject(Engine);

  /** The whole template. */
  readonly root = signal<Model>(EMPTY);
  private readonly entered = signal<string | null>(null);
  /** The subreport being worked on, or `null` for the report. */
  readonly open = computed(() => (this.root().reports.some((r) => r.name === this.entered()) ? this.entered() : null));
  /** What is being worked on: the template, or one of its subreports from inside. */
  readonly model = computed(() => ops.enter(this.root(), this.open()));
  /** What a drag shows until it ends. */
  readonly draft = signal<Model | null>(null);
  readonly shown = computed(() => this.draft() ?? this.model());
  readonly data = signal('{}');
  readonly path = signal('');
  readonly dataPath = signal('');
  readonly writable = signal(false);
  readonly ready = signal(false);
  readonly dirty = signal(false);
  /** On the web, whether the browser holds the work not saved to a file. */
  readonly kept = signal(true);
  /** On the web, whether nothing was left from another time. */
  readonly fresh = signal(false);

  readonly mode = signal<Mode>('design');
  readonly tool = signal<Tool>(null);
  /** Pixels per millimetre. */
  readonly zoom = signal(3.6);
  readonly live = signal(true);
  readonly refs = signal<Ref[]>([]);
  /** The section whose properties show; `null` with no objects means the report. */
  readonly band = signal<number | null>(null);
  readonly formula = signal<FormulaRequest | null>(null);
  readonly dialog = signal<'groups' | 'params' | null>(null);
  /** What was typed for each parameter, by name. */
  readonly params = signal<Record<string, string>>({});
  readonly status = signal('');

  readonly page = signal(1);
  readonly result = signal<Rendered | null>(null);
  readonly failure = signal<Failure | null>(null);
  /** The text tab's own copy, kept while it cannot be read. */
  readonly text = signal('');
  readonly textError = signal<Failure | null>(null);

  readonly undoStack = signal<Step[]>([]);
  readonly redoStack = signal<Step[]>([]);

  readonly name = computed(() => this.path().split(/[\\/]/).pop() || t('Senza nome'));
  readonly selected = computed(() => {
    const m = this.shown();
    return this.refs().filter((r) => m.bands[r.b]?.items[r.i]).map((r) => ops.at(m, r));
  });

  private lastData: unknown = {};
  /** The document of the subreport being worked on, when it has its own. */
  private readonly own = signal<{ report: string; data: unknown } | null>(null);

  /** The fields of the report's document. */
  private readonly rootFields = computed(() => {
    try {
      this.lastData = JSON.parse(this.data());
    } catch {
      // Half-typed data: the fields it had a moment ago are still the best guess.
    }
    return ops.fields(this.lastData, this.data());
  });

  /** The fields of what is being worked on. */
  readonly fields = computed(() => {
    const [own, open] = [this.own(), this.open()];
    const all = this.rootFields();
    return open !== null && own?.report === open ? ops.fields(own.data, this.data()) : all;
  });

  /** The values given to the parameters the report has. */
  private readonly given = computed(() => {
    const typed = this.params();
    const names = this.root().params.map((p) => p.name).filter((n) => typed[n]);
    return Object.fromEntries(names.map((n) => [n, typed[n]]));
  });

  /** What the engine needs to print. */
  report(): Report {
    return { model: this.root(), data: this.data(), params: this.given() };
  }

  /** The same, for a question about what is being worked on. */
  asking(): Report & { report?: string } {
    return { ...this.report(), report: this.open() ?? undefined };
  }

  readonly problems = computed<Problem[]>(() => {
    const f = this.failure();
    if (f) {
      const place: Record<string, Mode> = { data: 'data', template: 'text', params: 'preview' };
      const mode = place[f.stage ?? ''] ?? null;
      const lined = mode && mode !== 'preview' && f.line;
      const message = lined ? t('Riga {line}: {error}', { line: f.line, error: f.error }) : f.error;
      return [{ message, band: f.band ?? null, item: f.item ?? null, page: null, mode, set: f.set ?? null, report: f.report ?? null }];
    }
    const issues = this.result()?.issues ?? [];
    return issues.map((i) => ({ message: i.message, band: null, item: null, page: i.page, mode: null, set: null, report: null }));
  });

  /**
   * What each text showed last time, by what it says and where: a moved
   * object keeps its sample while the next one is on its way.
   */
  private readonly samples = signal(new Map<string, string>());
  /** The same for barcodes: the value, then how it is drawn or why it is not. */
  private readonly codes = signal(new Map<string, string[]>());
  private readonly charts = signal(new Map<string, charts.Drawing | charts.Sheet | string>());

  private editKey = '';
  private editTime = 0;
  private asked = 0;
  private timer = 0;

  constructor() {
    effect(() => {
      const body = { ...this.asking(), page: this.page() };
      if (!this.ready()) return;
      clearTimeout(this.timer);
      this.timer = window.setTimeout(() => this.render(body), 120);
    });
    effect(() => {
      document.title = `${this.dirty() ? '• ' : ''}${this.name()} – PrimeLayout`;
    });
    if (this.engine.web) {
      effect(() => {
        if (!this.ready() || !this.dirty()) return;
        const work = { model: this.root(), data: this.data(), path: this.path() };
        try {
          localStorage.setItem(AUTOSAVE, JSON.stringify(work));
          this.kept.set(true);
        } catch {
          // Private browsing, or data larger than the quota: saving to a file still works.
          this.kept.set(false);
        }
      });
    }
    this.begin();
  }

  // ------------------------------------------------------------------- edits

  /** Change the model as one step back; edits with the same `key` in a row join up. */
  change<T>(f: (m: Model) => T, key = ''): T {
    const open = this.open();
    return this.changeRoot((m) => {
      const view = ops.enter(m, open);
      const out = f(view);
      ops.leave(m, view);
      return out;
    }, key);
  }

  /** The same for the whole template, whatever part of it is open. */
  private changeRoot<T>(f: (m: Model) => T, key = ''): T {
    const before = this.root();
    const step = { model: before, open: this.open() };
    const m = ops.clone(before);
    const out = f(m);
    const now = Date.now();
    const joins = key !== '' && key === this.editKey && now - this.editTime < SAME_EDIT_MS;
    this.editKey = key;
    this.editTime = now;
    if (!joins) this.undoStack.update((u) => [...u.slice(1 - UNDO_STEPS), step]);
    this.redoStack.set([]);
    this.root.set(m);
    this.dirty.set(true);
    return out;
  }

  undo() {
    this.travel(this.undoStack, this.redoStack);
  }

  redo() {
    this.travel(this.redoStack, this.undoStack);
  }

  private travel(from: typeof this.undoStack, to: typeof this.undoStack) {
    const step = from().at(-1);
    if (!step) return;
    const now = this.open();
    // Where the edit was made, if it is still there: that is where it shows.
    const there = this.root().reports.some((r) => r.name === step.open) || step.open === null;
    from.update((s) => s.slice(0, -1));
    to.update((s) => [...s, { model: this.root(), open: there ? step.open : now }]);
    this.editKey = '';
    this.root.set(step.model);
    this.entered.set(step.open);
    if (this.open() !== now) this.select([]);
    const m = this.model();
    this.dirty.set(true);
    if (this.mode() === 'text') void this.refreshText();
    this.refs.update((rs) => rs.filter((r) => m.bands[r.b]?.items[r.i]));
    if (this.band() !== null && !m.bands[this.band()!]) this.band.set(null);
  }

  /** Work on a subreport, or on the report again. */
  enter(name: string | null) {
    if (name === this.open()) return;
    const from = this.open();
    this.draft.set(null);
    this.tool.set(null);
    this.entered.set(name);
    // Back outside, the object it was entered from.
    const m = this.model();
    const back = m.bands.flatMap((x, b) => x.items.map((o, i) => ({ o, r: { b, i } }))).find((x) => from !== null && x.o.report === from);
    this.select(name === null && back ? [back.r] : []);
  }

  renameReport(from: string, to: string): boolean {
    const good = subreports.rename(ops.clone(this.root()), from, to);
    if (good === null) return false;
    const open = this.open();
    this.changeRoot((m) => subreports.rename(m, from, to));
    if (open === from) this.entered.set(good);
    return true;
  }

  dropReport(name: string) {
    this.changeRoot((m) => (m.reports = m.reports.filter((r) => r.name !== name)));
  }

  select(refs: Ref[], band: number | null = null) {
    this.refs.set(refs);
    this.band.set(refs.length ? null : band);
  }

  /** Set a property on every selected object. */
  setItems(f: (o: Item, m: Model) => void, key: string) {
    const refs = this.refs();
    this.change((m) => {
      for (const r of refs) f(ops.at(m, r), m);
      ops.settle(m, refs);
    }, `${key} ${refs.map((r) => `${r.b}:${r.i}`)}`);
  }

  remove() {
    const refs = this.refs();
    if (refs.length) {
      this.change((m) => ops.remove(m, refs));
      this.select([]);
    } else if (this.band() !== null) {
      this.removeBand(this.band()!);
    }
  }

  removeBand(band: number) {
    this.change((m) => ops.removeBand(m, band));
    this.select([]);
  }

  private clips: ops.Clip[] = [];
  /** Whether there is anything to paste. */
  readonly copied = signal(false);

  copy() {
    if (!this.refs().length) return;
    this.clips = ops.copy(this.model(), this.refs());
    this.copied.set(true);
  }

  paste() {
    if (!this.clips.length) return;
    if (this.open() !== null && this.clips.some((c) => c.item.kind === 'subreport')) return this.say(NOT_INSIDE());
    this.select(this.change((m) => ops.paste(m, this.clips, this.band())));
  }

  selectAll() {
    this.select(this.shown().bands.flatMap((x, b) => x.items.map((_, i) => ({ b, i }))));
  }

  /** Over all the others of their section, or under them. */
  restack(front: boolean) {
    this.select(this.change((m) => ops.restack(m, this.refs(), front)));
  }

  duplicate() {
    const clips = ops.copy(this.model(), this.refs());
    if (clips.length) this.select(this.change((m) => ops.paste(m, clips, null)));
  }

  addItem(kind: ItemKind, band: number, r: ops.Rect, more: Partial<Item> = {}) {
    const beside = { subreport: 'crosstab', crosstab: 'subreport' }[kind as string];
    if (this.model().bands[band].items.some((o) => o.kind === beside)) {
      this.tool.set(null);
      return this.say(t('Un sottoreport e una tabella incrociata non stanno nella stessa sezione: mettili in due sezioni.'));
    }
    if (kind === 'subreport') return this.addSubreport(band, r);
    if (kind === 'chart' || kind === 'crosstab') {
      const some = (kind === 'chart' ? charts : crosstabs).first(this.model(), band, this.fields());
      if (!some) {
        this.tool.set(null);
        return this.say(kind === 'chart' ? t('Un grafico ha bisogno di un elenco nei dati: aggiungilo nella scheda Dati.')
          : t('Una tabella incrociata ha bisogno di un elenco nei dati: aggiungilo nella scheda Dati.'));
      }
      more = { ...some, ...more };
    }
    this.select([this.change((m) => {
      const style = kind === 'box' ? { style: ops.usualStyle(m, band) } : {};
      return ops.add(m, band, ops.create(kind, r, { ...style, ...more }));
    })]);
    this.tool.set(null);
  }

  private addSubreport(band: number, r: ops.Rect) {
    this.tool.set(null);
    if (this.open() !== null) return this.say(NOT_INSIDE());
    if (this.model().bands[band].kind.startsWith('page-')) {
      return this.say(t('In testata e piè pagina un sottoreport non può stare: scegli un’altra sezione.'));
    }
    // Reads the data, if nothing has yet.
    this.rootFields();
    this.select([this.change((m) => subreports.add(m, band, r, this.lastData))]);
    this.say(t('Sottoreport aggiunto: doppio clic per aprirlo.'));
  }

  /** Let the person pick a file for the selected image. */
  async choosePicture(reshape = false) {
    const refs = this.refs();
    await this.usePicture(refs, await chooseFile(), reshape);
  }

  /** Show a file in these images, giving them its proportions if asked. */
  private async usePicture(refs: Ref[], file: File, reshape: boolean) {
    const before = this.model();
    const p = await readPicture(file);
    if (!p) return this.say(t('Non riesco a leggere {name}: scegli un’immagine PNG o JPEG.', { name: file.name }));
    // The objects may have moved or gone while the file was being read.
    if (this.model() !== before) return this.say(t('Il report è cambiato nel frattempo: scegli di nuovo l’immagine.'));
    this.change((m) => {
      ops.setPicture(m, refs, p.name, p.data);
      if (reshape) for (const r of refs) ops.shape(ops.at(m, r), p.w, p.h);
      ops.settle(m, refs);
    });
    this.say(t('Immagine {name} nel modello.', { name: p.name }));
  }

  /** A picture dropped on a section from the disk. */
  async dropPicture(file: File, band: number, x: number, y: number) {
    this.addItem('image', band, { x, y, w: 40, h: 30 });
    await this.usePicture(this.refs(), file, true);
  }

  /** Put a field in a section; a long text grows rather than be cut. */
  addField(f: Field, band: number, x: number, y: number) {
    const made = this.change((m) => {
      const content = ops.contentFor(m, band, f);
      if (f.type === 'image') return ops.add(m, band, ops.create('image', { x: Math.max(0, x), y, w: 30, h: 30 }, { content }));
      const align = f.type === 'number' ? 'right' : null;
      const w = f.type === 'text' ? 40 : 25;
      const left = Math.min(x, ops.contentWidth(m) - w);
      const o = ops.create('box', { x: Math.max(0, left), y, w, h: 5 }, {
        content, align, style: ops.usualStyle(m, band), grow: f.type === 'text' && f.list !== null,
      });
      return ops.add(m, band, o);
    });
    this.select([made]);
  }

  /** The section a field goes to when it is clicked and not dragged. */
  bandFor(f: Field): number | null {
    const m = this.model();
    const free = (b: number) => m.bands[b]?.h !== null && m.bands[b] !== undefined;
    const now = this.band() ?? this.refs()[0]?.b;
    if (now !== undefined && now !== null && free(now)) return now;
    const kind = f.list === null && f.path !== ops.ROW_NUMBER ? 'report-header' : 'detail';
    const some = m.bands.findIndex((b, i) => b.kind === kind && free(i));
    const any = some >= 0 ? some : m.bands.findIndex((_, i) => free(i));
    return any >= 0 ? any : null;
  }

  // ------------------------------------------------------------------ engine

  /** Turn a flowing section into one with objects placed where they print. */
  async place(band: number) {
    const before = this.root();
    const r = await this.engine.call<{ model: Model }>('place', { ...this.asking(), band });
    if (this.root() !== before) return;
    if (!r.ok) return this.say(t('Conversione non riuscita: {error}', { error: r.error }));
    this.changeRoot((m) => Object.assign(m, r.model));
    this.select([], band);
    this.say(t('Sezione convertita: ora gli oggetti si spostano liberamente.'));
  }

  private async render(body: Report & { report?: string } & Record<string, unknown>) {
    const turn = ++this.asked;
    const r = await this.engine.call<Rendered>('render', body);
    // A newer request is on its way, and its answer is the one that counts.
    if (turn !== this.asked) return;
    if (!r.ok) {
      this.failure.set(r);
      return;
    }
    await this.loadFonts(r);
    const samples = new Map<string, string>();
    const codes = new Map<string, string[]>();
    const drawn = new Map<string, charts.Drawing | charts.Sheet | string>();
    ops.enter(body.model!, body.report ?? null).bands.forEach((b, i) =>
      b.items.forEach((o, j) => {
        if (o.kind === 'barcode') codes.set(o.type + sampleKey(b, o.content ?? ''), r.samples[i]?.[j] ?? []);
        if (o.kind === 'subreport') {
          const [json, why] = r.samples[i]?.[j] ?? [];
          const c = json ? JSON.parse(json) : why || t('Nessuna riga da mostrare');
          const { w, h, ...same } = o;
          drawn.set(sampleKey(b, charts.looks(o)), c).set(sampleKey(b, charts.looks(same)), c);
        }
        if (o.kind === 'chart' || o.kind === 'crosstab') {
          const [json, why] = r.samples[i]?.[j] ?? [];
          const c = json ? { ...JSON.parse(json), w: o.w, h: o.h } : why || t('Nessuna riga da mostrare');
          // Under its size too, to show something while that changes.
          const { w, h, ...same } = o;
          drawn.set(sampleKey(b, charts.looks(o)), c).set(sampleKey(b, charts.looks(same)), c);
        }
        const texts = o.cells?.map((c) => c.content) ?? [o.content ?? ''];
        texts.forEach((t, k) => samples.set(sampleKey(b, t), r.samples[i]?.[j]?.[k] ?? ''));
      }),
    );
    this.samples.set(samples);
    this.codes.set(codes);
    this.charts.set(drawn);
    this.own.set(body.report !== undefined && r.inside && r.inside.data !== null ? { report: body.report, data: r.inside.data } : null);
    this.failure.set(null);
    this.result.set(r);
    if (this.page() > r.pages) this.page.set(Math.max(1, r.pages));
  }

  /** What a text shows on the surface: its sample, or as it is written. */
  textOf(m: Model, band: number, content: string): string {
    if (!this.live() || !content.includes('{{')) return content;
    return this.samples().get(sampleKey(m.bands[band], content)) ?? content;
  }

  /** A barcode's sample, if the engine has answered for it. */
  codeOf(m: Model, band: number, o: Item): string[] {
    return this.codes().get(o.type + sampleKey(m.bands[band], o.content ?? '')) ?? [];
  }

  /** A chart or a crosstab as last drawn, or why it is not; perhaps from before it was resized. */
  chartOf(m: Model, band: number, o: Item): charts.Drawing | string | undefined {
    return this.drawnAs(m, band, o) as charts.Drawing | string | undefined;
  }

  /** The same for a subreport. */
  sheetOf(m: Model, band: number, o: Item): charts.Sheet | string | undefined {
    return this.drawnAs(m, band, o) as charts.Sheet | string | undefined;
  }

  private drawnAs(m: Model, band: number, o: Item) {
    const { w, h, ...same } = o;
    const get = (x: Item) => this.charts().get(sampleKey(m.bands[band], charts.looks(x)));
    return get(o) ?? get(same);
  }

  private readonly faces = new Map<string, { key: string; face: FontFace }>();

  private async loadFonts(r: Rendered) {
    for (const f of r.fonts) {
      const old = this.faces.get(f.id);
      if (old?.key === f.key) continue;
      const face = new FontFace(`pl-${f.id}`, await this.engine.font(f));
      await face.load();
      if (old) document.fonts.delete(old.face);
      document.fonts.add(face);
      this.faces.set(f.id, { key: f.key, face });
      this.metrics.delete(f.id);
    }
  }

  private readonly metrics = new Map<string, number>();

  /** A face's ascent plus descent, as a share of its size. */
  lineBox(font: string): number {
    this.result();
    const known = this.metrics.get(font);
    if (known) return known;
    const c = document.createElement('canvas').getContext('2d')!;
    c.font = `100px "pl-${font}"`;
    const x = c.measureText('x');
    const share = (x.fontBoundingBoxAscent + x.fontBoundingBoxDescent) / 100;
    if (this.faces.has(font)) this.metrics.set(font, share);
    return share;
  }

  // ------------------------------------------------------------- text and mode

  private textTimer = 0;
  /** The text as the model wrote it: with nothing typed there is nothing to read. */
  private written: string | null = null;

  typeText(text: string) {
    this.text.set(text);
    clearTimeout(this.textTimer);
    this.textTimer = window.setTimeout(() => this.applyText(), 300);
  }

  /** Read the text tab into the model. Answers whether it could. */
  async applyText(): Promise<boolean> {
    clearTimeout(this.textTimer);
    const template = this.text();
    if (template === this.written) {
      this.textError.set(null);
      return true;
    }
    const r = await this.engine.call<{ model: Model }>('model', { template });
    if (this.text() !== template) return false;
    if (r.ok && this.textError()) this.say('');
    this.textError.set(r.ok ? null : r);
    if (!r.ok) return false;
    if (JSON.stringify(r.model) !== JSON.stringify(this.root())) {
      this.changeRoot((m) => Object.assign(m, r.model), 'text');
      this.select([]);
    }
    this.written = template;
    return true;
  }

  async setMode(mode: Mode) {
    if (mode === this.mode()) return;
    if (this.mode() === 'text' && !(await this.applyText())) {
      return this.say(t('Il testo ha un errore: correggilo o scarta le modifiche.'));
    }
    if (mode === 'text') await this.refreshText();
    this.mode.set(mode);
  }

  async refreshText() {
    const r = await this.engine.call<{ template: string }>('source', { model: this.root() });
    if (r.ok) this.text.set((this.written = r.template));
    else this.say(t('Il testo non è disponibile: {error}', { error: r.error }));
    this.textError.set(null);
  }

  say(message: string) {
    this.status.set(message);
  }

  // ------------------------------------------------------------------- files

  private async begin() {
    if (version) void newer().then(() => this.reload());
    if (version && this.resume()) return;
    if (this.engine.web && (await this.restore())) return;
    await this.adopt(await this.engine.start());
    this.fresh.set(this.engine.web && this.ready());
  }

  /** What a reload must not lose. */
  private carried() {
    return [
      this.root, this.entered, this.data, this.path, this.dataPath, this.writable, this.dirty, this.mode, this.zoom, this.live,
      this.refs, this.band, this.params, this.page, this.text, this.undoStack, this.redoStack,
    ] as WritableSignal<unknown>[];
  }

  /** Start again with the newer page, once nobody is in the middle of something. */
  private async reload() {
    await quiet(() => this.draft() !== null || this.formula() !== null);
    if (!this.ready()) return location.reload();
    const all = this.carried();
    const values = all.map((x) => x());
    const put = () => sessionStorage.setItem(RELOAD, JSON.stringify({ values, written: this.written }));
    try {
      try {
        put();
      } catch {
        // More than the browser keeps: the work matters more than the steps back.
        values[all.indexOf(this.undoStack as WritableSignal<unknown>)] = [];
        values[all.indexOf(this.redoStack as WritableSignal<unknown>)] = [];
        put();
      }
    } catch {
      return this.say(t('C’è una versione nuova della pagina: salva e ricaricala.'));
    }
    location.reload();
  }

  private resume(): boolean {
    const saved = sessionStorage.getItem(RELOAD);
    sessionStorage.removeItem(RELOAD);
    if (!saved) return false;
    const { values, written } = JSON.parse(saved);
    const all = this.carried();
    // Kept by a page that kept other things: open as usual.
    if (values.length !== all.length) return false;
    all.forEach((x, i) => x.set(values[i]));
    this.written = written;
    this.ready.set(true);
    if (this.mode() === 'text') void this.applyText();
    this.say(t('Pagina aggiornata: il lavoro è rimasto aperto.'));
    return true;
  }

  private async restore(): Promise<boolean> {
    try {
      const work = JSON.parse(localStorage.getItem(AUTOSAVE) ?? 'null');
      if (!work) return false;
      // Work left by a version that had none of these yet.
      const model = { params: [], data: [], images: [], reports: [], ...work.model };
      const r = await this.engine.call<{ template: string }>('source', { model });
      if (!r.ok || typeof work.data !== 'string') return false;
      const session = { template: r.template, data: work.data, path: String(work.path), dataPath: '', writable: true };
      if (!(await this.adopt({ ok: true, ...session }))) return false;
      this.say(t('Ripreso il lavoro lasciato in questo browser.'));
      return true;
    } catch {
      return false;
    }
  }

  /** Make an opened report the current one. */
  async adopt(s: Answer<Session>): Promise<boolean> {
    if (!s.ok) {
      this.say(t('Non riesco ad aprire: {error}', { error: s.error }));
      return false;
    }
    const r = await this.engine.call<{ model: Model }>('model', { template: s.template });
    if (!r.ok && this.ready()) {
      this.say(`${s.path}: ${t('Riga {line}: {error}', { line: r.line ?? '?', error: r.error })}`);
      return false;
    }
    this.path.set(s.path);
    this.dataPath.set(s.dataPath);
    this.writable.set(s.writable);
    this.data.set(s.data);
    this.undoStack.set([]);
    this.redoStack.set([]);
    this.entered.set(null);
    this.select([]);
    this.page.set(1);
    this.params.set({});
    this.written = null;
    this.text.set(s.template);
    if (r.ok) {
      this.root.set(r.model);
      if (this.mode() === 'text') await this.refreshText();
    } else {
      // The first file does not read: the text is where it can be mended.
      this.textError.set(r);
      this.mode.set('text');
    }
    this.dirty.set(false);
    this.ready.set(true);
    return true;
  }

  /** Whether what is open may go: it is saved, or the person says so. */
  sure(): boolean {
    // eslint-disable-next-line no-alert
    return !this.dirty() || confirm(t('Ci sono modifiche non salvate. Le lascio perdere?'));
  }

  async example(name: string, title: string): Promise<boolean> {
    const done = await this.adopt(await (this.engine as WebEngine).example(name));
    if (done) this.say(t('Aperto l’esempio {name}.', { name: title }));
    return done;
  }

  /** A new report, over the data given or those already open. */
  async create(data = untracked(this.data)) {
    const session = { template: untracked(blank), data, path: '', dataPath: '', writable: this.writable() };
    if (await this.adopt({ ok: true, ...session })) this.say(t('Nuovo report, con i dati già aperti.'));
  }

  /** Templates and data the browser read from the person's disk. */
  async openFiles(files: Iterable<File>) {
    const all = [...files];
    const template = all.find((f) => /\.plyt$/i.test(f.name));
    const data = all.find((f) => /\.json$/i.test(f.name));
    if (!template && !data) return this.say(t('Scegli un file .plyt, un file .json, o tutti e due insieme.'));
    const json = data ? await data.text() : this.data();
    if (template) {
      const session = { template: await template.text(), data: json, path: template.name, dataPath: '', writable: true };
      if (await this.adopt({ ok: true, ...session })) this.say(t('Aperto {name}.', { name: template.name }));
    } else {
      this.data.set(json);
      this.dirty.set(true);
      this.say(t('Dati presi da {name}.', { name: data!.name }));
    }
  }

  /** Save over the open files, or as `path`. Answers whether it is saved. */
  async save(path?: string): Promise<boolean> {
    if (this.mode() === 'text' && !(await this.applyText())) {
      this.say(t('Non salvato: il testo del modello ha un errore.'));
      return false;
    }
    const model = this.root();
    const data = this.data();
    const r = await this.engine.call<{ template: string }>('source', { model });
    if (!r.ok) {
      this.say(t('Non salvato: {error}', { error: r.error }));
      return false;
    }
    if (this.engine.web) {
      const name = this.name().replace(/\.plyt$/i, '');
      download(new Blob([r.template]), `${name}.plyt`);
      download(new Blob([data]), `${name}.json`);
      this.say(t('Scaricati {name}.plyt e {name}.json.', { name }));
    } else {
      const saved = await (this.engine as StudioEngine).ask<Session>('/api/save', { template: r.template, data, path });
      if (!saved.ok) {
        this.say(t('Non salvato: {error}', { error: saved.error }));
        return false;
      }
      this.path.set(saved.path);
      this.dataPath.set(saved.dataPath);
      this.say(t('Salvato in {path}', { path: saved.path }));
    }
    if (this.root() === model && this.data() === data) this.dirty.set(false);
    return true;
  }

  async export(format: 'pdf' | 'html') {
    if (this.mode() === 'text' && !(await this.applyText())) {
      return this.say(t('Non esportato: il testo del modello ha un errore.'));
    }
    const name = `${this.name().replace(/\.plyt$/i, '')}.${format}`;
    const to = await place({ name, mime: format === 'pdf' ? 'application/pdf' : 'text/html' });
    if (!to) return this.say(t('Esportazione annullata.'));
    this.say(t('Preparo il file…'));
    const r = await this.engine.export(this.report(), format);
    try {
      if (r instanceof Blob) return this.say(t('Esportato {name}.', { name: await to.write(r) }));
      this.say(t('Non esportato: {error}', { error: r.error }));
      await to.leave();
    } catch (e) {
      // A full disk, or a file another program holds open.
      this.say(t('Non esportato: {error}', { error: e instanceof Error ? e.message : String(e) }));
    }
  }
}

function sampleKey(b: Band, content: string) {
  return JSON.stringify([b.source, b.over, b.group && b.kind, b.group, content]);
}
