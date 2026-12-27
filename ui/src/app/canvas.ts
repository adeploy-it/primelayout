import { Component, ElementRef, computed, inject, signal, viewChild } from '@angular/core';
import { DomSanitizer, type SafeHtml } from '@angular/platform-browser';

import type { Drawing } from './charts';
import { t } from './i18n';
import * as ops from './ops';
import { Store } from './store';
import type { Field, Item, Model, Ref } from './types';

const MM_PER_PT = 25.4 / 72;
const SNAP_PX = 5;
/** Less than this is a click with an unsteady hand. */
const DRAG_PX = 3;

type Drag =
  | { kind: 'move'; refs: Ref[] }
  | { kind: 'size'; ref: Ref; grip: ops.Grip }
  | { kind: 'band'; band: number }
  | { kind: 'draw'; band: number }
  | { kind: 'marquee'; keep: Ref[] };

interface View {
  ref: Ref;
  o: Item;
  name: string;
  /** Pixels, from the section's corner. */
  box: ops.Rect;
  text: string;
  css: Record<string, string>;
  /** An image's address, and where it goes in its box. */
  url?: string | null;
  code?: Code;
  chart?: Drawing;
  sheet?: SafeHtml;
}

/** A barcode as the engine draws it, over the value when that shows. */
interface Code {
  path: string;
  view: string;
  aspect: string;
  value: string;
  /** Pixels for the bars. */
  h: number;
}

/** The sheet: sections one under the other, and the objects on them. */
@Component({
  selector: 'pl-canvas',
  host: { '(document:keydown)': 'key($event)' },
  template: `
    <div class="desk">
      <button type="button" class="corner" (click)="s.select([])" [title]="s.open() === null ? t('Proprietà del report') : t('Proprietà del sottoreport')">{{ s.open() === null ? t('Report') : t('Sottoreport') }}</button>
      <div class="ruler" [style.width.px]="px(m().page.w)">
        @for (n of ticks(); track n) {
          <span [style.left.px]="px(m().page.left + n * 10)">{{ n }}</span>
        }
      </div>
      <div>
        @for (st of strips(); track st.band) {
          <div class="gutter" [class.on]="s.band() === st.band" [style.height.px]="px(st.h)">
            <button type="button" class="name" [title]="name(st.band)" (click)="s.select([], st.band)">{{ name(st.band) }}</button>
            @if (m().bands[st.band].h === null) {
              <button type="button" class="convert" [attr.aria-label]="t('Converti in posizione libera: {name}', { name: name(st.band) })"
                [title]="t('Converti in posizione libera, per spostare gli oggetti a mano')" (click)="s.place(st.band)">{{ t('Converti') }}</button>
            }
          </div>
        }
      </div>
      <div #sheet class="sheet" [class.tool]="s.tool()" [style.width.px]="px(m().page.w)"
        (pointerdown)="down($event)" (pointermove)="moved($event)" (pointerup)="up()" (pointercancel)="cancel()"
        (dblclick)="edit($event)" (dragover)="$event.preventDefault()" (drop)="drop($event)">
        @for (st of strips(); track st.band) {
          <div class="band" [class.on]="s.band() === st.band" [class.lifted]="lifted(st.band)" [attr.data-band]="st.band"
            [style.height.px]="px(st.h)">
            <div class="paper" [style.left.px]="px(m().page.left)" [style.width.px]="px(width())"
              [style.background]="m().bands[st.band].fill"></div>
            <div class="origin" [style.left.px]="px(m().page.left)">
              @if (m().bands[st.band].h === null) {
                @for (o of m().bands[st.band].items; track $index) {
                  <button type="button" class="flow" [class.on]="isOn(st.band, $index)" [attr.data-ref]="st.band + ':' + $index"
                    [style.width.px]="px(width())" [style.height.px]="px(flowHeight(o))">
                    @if (o.kind === 'rule') {
                      <span class="rule" [style.background]="o.color"></span>
                    } @else if (o.kind === 'row') {
                      @for (c of o.cells; track $index) {
                        <span class="cell" [style.width.px]="px(c.w)" [style]="look(o, c)">{{ s.textOf(m(), st.band, c.content) }}</span>
                      }
                    } @else if (o.kind === 'text') {
                      <span class="cell" [style.width.%]="100" [style]="look(o, o)">{{ s.textOf(m(), st.band, o.content ?? '') }}</span>
                    }
                  </button>
                }
              }
              @for (v of views()[st.band]; track $index) {
                @if (v.o.kind === 'box') {
                  <div class="obj" role="img" [attr.aria-label]="v.name" [class.on]="isOn(v.ref.b, v.ref.i)"
                    [attr.data-ref]="v.ref.b + ':' + v.ref.i" [style.left.px]="v.box.x" [style.top.px]="v.box.y"
                    [style.width.px]="v.box.w" [style.height.px]="v.box.h" [style.background]="v.o.fill"
                    [style.align-items]="valign(v.o)">
                    @if (!isEditing(v.ref)) {
                      <span [style]="v.css">{{ v.text }}</span>
                    }
                  </div>
                } @else if (v.o.kind === 'image' || v.o.kind === 'barcode' || v.o.kind === 'chart' || v.o.kind === 'crosstab' || v.o.kind === 'subreport') {
                  <div class="obj" role="img" [attr.aria-label]="v.name" [class.on]="isOn(v.ref.b, v.ref.i)"
                    [attr.data-ref]="v.ref.b + ':' + v.ref.i" [style.left.px]="v.box.x" [style.top.px]="v.box.y"
                    [style.width.px]="v.box.w" [style.height.px]="v.box.h" [style.background]="v.o.fill">
                    @if (v.url) {
                      <img alt="" draggable="false" [src]="v.url" [style]="v.css">
                    } @else if (v.code; as c) {
                      <svg class="bars" aria-hidden="true" width="100%" [attr.height]="c.h" [attr.viewBox]="c.view"
                        [attr.preserveAspectRatio]="c.aspect"><path [attr.d]="c.path" [attr.fill]="v.o.color" /></svg>
                      @if (v.o.caption) { <span class="value" [style]="v.css" [style.top.px]="c.h">{{ c.value }}</span> }
                    } @else if (v.sheet) {
                      <div class="nested" aria-hidden="true" [innerHTML]="v.sheet"></div>
                    } @else if (v.chart; as c) {
                      <svg class="bars" aria-hidden="true" width="100%" height="100%" [attr.viewBox]="'0 0 ' + c.w + ' ' + c.h"
                        preserveAspectRatio="none">
                        @for (p of c.shapes; track $index) {
                          <path [attr.d]="p.d" [attr.fill]="p.fill" [attr.fill-opacity]="p.opacity" [attr.stroke]="p.stroke"
                            [attr.stroke-width]="p.width" stroke-linejoin="round" />
                        }
                        @for (t of c.labels; track $index) {
                          <text [attr.x]="t.x" [attr.y]="t.y" [attr.font-family]="'pl-' + t.font" [attr.font-size]="t.size" [attr.fill]="t.color"
                            [attr.transform]="t.up ? 'rotate(-90 ' + t.x + ' ' + t.y + ')' : null">{{ t.text }}</text>
                        }
                      </svg>
                    } @else {
                      <span class="empty">{{ v.text }}</span>
                    }
                  </div>
                } @else {
                  <svg class="shape" role="img" [attr.aria-label]="v.name" [attr.data-ref]="v.ref.b + ':' + v.ref.i"
                    [class.on]="isOn(v.ref.b, v.ref.i)" [style.left.px]="0" [style.top.px]="0" width="1" height="1">
                    @if (v.o.kind === 'line') {
                      <line class="grab" [attr.x1]="px(v.o.x)" [attr.y1]="px(v.o.y)" [attr.x2]="px(v.o.x2)" [attr.y2]="px(v.o.y2)" />
                      <line [attr.x1]="px(v.o.x)" [attr.y1]="px(v.o.y)" [attr.x2]="px(v.o.x2)" [attr.y2]="px(v.o.y2)"
                        [attr.stroke]="v.o.color" [attr.stroke-width]="stroke(v.o)" />
                    } @else {
                      <rect class="grab" [attr.x]="v.box.x" [attr.y]="v.box.y" [attr.width]="v.box.w" [attr.height]="v.box.h"
                        [class.full]="v.o.fill" />
                      <rect [attr.x]="v.box.x" [attr.y]="v.box.y" [attr.width]="v.box.w" [attr.height]="v.box.h"
                        [attr.fill]="v.o.fill ?? 'none'" [attr.stroke]="v.o.color" [attr.stroke-width]="stroke(v.o)" />
                    }
                  </svg>
                }
              }
              @if (editing(); as r) {
                @if (r.b === st.band && item(r); as o) {
                  <textarea #inline class="inline" [attr.aria-label]="t('Contenuto')" [value]="o.content" [style.left.px]="px(o.x)"
                    [style.top.px]="px(o.y)" [style.min-width.px]="px(o.w)" [style.min-height.px]="px(o.h)"
                    (keydown.enter)="$event.preventDefault(); inline.blur()" (keydown.escape)="editing.set(null)"
                    (pointerdown)="$event.stopPropagation()" (blur)="write(r, inline.value)"></textarea>
                }
              }
              @for (g of grips(); track g.grip) {
                @if (g.band === st.band) {
                  <i class="grip" [attr.data-grip]="g.grip" [style.left.px]="g.x" [style.top.px]="g.y" [style.cursor]="g.cursor"></i>
                }
              }
            </div>
            @if (m().bands[st.band].h !== null) {
              <div class="edge" [attr.data-edge]="st.band" [title]="t('Trascina per cambiare l’altezza')"></div>
            }
          </div>
        }
        <div class="margin" [style.left.px]="px(m().page.left)"></div>
        <div class="margin" [style.left.px]="px(m().page.left + width())"></div>
        @if (guideX() !== null) { <div class="guide v" [style.left.px]="px(m().page.left + guideX()!)"></div> }
        @if (guideY() !== null) { <div class="guide h" [style.top.px]="px(guideY()!)"></div> }
        @if (area(); as a) {
          <div class="marquee" [style.left.px]="px(m().page.left + a.x)" [style.top.px]="px(a.y)"
            [style.width.px]="px(a.w)" [style.height.px]="px(a.h)"></div>
        }
      </div>
    </div>
  `,
})
export class Canvas {
  protected readonly t = t;
  protected readonly s = inject(Store);
  protected readonly m = this.s.shown;
  protected readonly strips = computed(() => ops.sheet(this.m()));
  protected readonly width = computed(() => ops.contentWidth(this.m()));
  protected readonly ticks = computed(() => Array.from({ length: Math.floor(this.width() / 10) + 1 }, (_, i) => i));
  protected flowHeight = (o: Item) => ops.flowHeight(this.m(), o);
  protected readonly editing = signal<Ref | null>(null);
  protected readonly guideX = signal<number | null>(null);
  protected readonly guideY = signal<number | null>(null);
  protected readonly area = signal<ops.Rect | null>(null);

  private readonly sheet = viewChild.required<ElementRef<HTMLElement>>('sheet');
  private readonly inline = viewChild<ElementRef<HTMLTextAreaElement>>('inline');

  protected px = (mm: number | null | undefined) => (mm ?? 0) * this.s.zoom();
  protected name = (band: number) => ops.bandName(this.m(), band);
  protected isOn = (b: number, i: number) => this.s.refs().some((r) => r.b === b && r.i === i);
  protected lifted = (b: number) => this.s.refs().some((r) => r.b === b);
  protected isEditing = (r: Ref) => this.editing() !== null && ops.same(this.editing()!, r);
  protected stroke = (o: Item) => (o.stroke ? Math.max(0.6, this.px(o.stroke * MM_PER_PT)) : 0);
  protected valign = (o: Item) => ({ top: 'flex-start', middle: 'center', bottom: 'flex-end' })[o.valign ?? 'top'];

  /** The object being typed in, if it is still there. */
  protected item(r: Ref): Item | undefined {
    return this.m().bands[r.b]?.items[r.i];
  }

  protected readonly views = computed<View[][]>(() => {
    const m = this.m();
    return m.bands.map((b, bi) =>
      b.h === null
        ? []
        : b.items.map((o, i) => {
            const r = ops.bounds(o);
            const box = { x: this.px(r.x), y: this.px(r.y), w: this.px(r.w), h: this.px(r.h) };
            const v = { ref: { b: bi, i }, o, name: ops.itemName(o), box, text: '', css: {} };
            if (o.kind === 'box') return { ...v, text: this.s.textOf(m, bi, o.content ?? ''), css: this.look(o, o) };
            if (o.kind === 'image') return { ...v, ...this.picture(m, bi, o) };
            if (o.kind === 'barcode') return { ...v, ...this.code(m, bi, o, box.h) };
            if (o.kind === 'chart' || o.kind === 'crosstab') {
              const c = this.s.live() ? this.s.chartOf(m, bi, o) : undefined;
              return typeof c === 'object' ? { ...v, chart: c } : { ...v, text: c ?? v.name };
            }
            if (o.kind === 'subreport') {
              const c = this.s.live() ? this.s.sheetOf(m, bi, o) : undefined;
              return typeof c === 'object' ? { ...v, sheet: this.drawn(c.svg) } : { ...v, text: c ?? v.name };
            }
            return v;
          }),
    );
  });

  private readonly clean = inject(DomSanitizer);
  private readonly sheets = new Map<string, SafeHtml>();

  /**
   * Trusted because the engine wrote it, escaping every text it was given.
   * The same drawing is the same object, or a drag would draw it anew.
   */
  private drawn(svg: string): SafeHtml {
    const known = this.sheets.get(svg);
    if (known) return known;
    if (this.sheets.size > 50) this.sheets.clear();
    const made = this.clean.bypassSecurityTrustHtml(svg);
    this.sheets.set(svg, made);
    return made;
  }

  private picture(m: Model, band: number, o: Item): Partial<View> {
    const kept = m.images.find((i) => i.name === o.src)?.data;
    const url = ops.pictureUrl(kept ?? this.s.textOf(m, band, o.content ?? ''));
    const at = { top: 'top', middle: 'center', bottom: 'bottom' }[o.valign ?? 'top'];
    const css = { 'object-fit': o.stretch ? 'fill' : 'contain', 'object-position': `${o.align ?? 'left'} ${at}` };
    return { url, css, text: o.content || o.src || t('Immagine') };
  }

  private code(m: Model, band: number, o: Item, height: number): Partial<View> {
    const [value, w, h, path] = this.s.codeOf(m, band, o);
    const text = o.content || t('Codice a barre');
    if (!path || !this.s.live()) return { text: this.s.live() && value ? value : text };
    // The bars' colour is not the value's, which has its style's.
    const css = this.look({ ...o, color: null }, { style: o.style, align: 'center' });
    const room = height - (o.caption ? parseFloat(css['line-height']) : 0);
    if (room <= 0) return { text: value };
    const aspect = o.type === 'qr' ? 'xMidYMid meet' : 'none';
    return { css, code: { path, view: `0 0 ${w} ${h}`, aspect, value, h: room } };
  }

  /**
   * Type the way the engine sets it: the first line's ascent touches the top
   * of the box, where CSS would share the leading above and below.
   */
  protected look(o: Item, part: { style?: string | null; align?: Item['align'] }): Record<string, string> {
    const m = this.m();
    const style = ops.styleOf(m, part.style ?? o.style);
    const font = o.font ?? style?.font ?? '';
    const size = this.px((o.size ?? style?.size ?? 10) * MM_PER_PT);
    const line = size * (style?.leading ?? 1.25);
    const spare = (line - size * this.s.lineBox(font)) / 2;
    return {
      'font-family': `"pl-${font}", Inter, sans-serif`,
      'font-size': `${size}px`,
      'line-height': `${line}px`,
      margin: `${-spare}px 0`,
      color: o.color ?? style?.color ?? '#000000',
      'text-align': part.align ?? style?.align ?? 'left',
    };
  }

  protected readonly grips = computed(() => {
    const refs = this.s.refs();
    const m = this.m();
    const o = refs.length === 1 ? m.bands[refs[0].b]?.items[refs[0].i] : undefined;
    if (!o || !ops.isPlaced(o) || this.editing()) return [];
    const band = refs[0].b;
    const spot = (grip: ops.Grip, x: number, y: number, cursor: string) => ({ band, grip, x: this.px(x), y: this.px(y), cursor });
    if (o.kind === 'line') return [spot('start', o.x!, o.y!, 'crosshair'), spot('end', o.x2!, o.y2!, 'crosshair')];
    const { x, y, w, h } = ops.bounds(o);
    const all = [
      spot('nw', x, y, 'nwse-resize'), spot('ne', x + w, y, 'nesw-resize'),
      spot('sw', x, y + h, 'nesw-resize'), spot('se', x + w, y + h, 'nwse-resize'),
    ];
    // On a short object the middle handles would cover the corners.
    if (this.px(w) > 28) all.push(spot('n', x + w / 2, y, 'ns-resize'), spot('s', x + w / 2, y + h, 'ns-resize'));
    if (this.px(h) > 28) all.push(spot('w', x, y + h / 2, 'ew-resize'), spot('e', x + w, y + h / 2, 'ew-resize'));
    return all;
  });

  // ----------------------------------------------------------------- pointer

  private drag: Drag | null = null;
  private from = { x: 0, y: 0 };
  private base: Model | null = null;
  private going = false;

  /** Millimetres from the content's left edge and the sheet's top. */
  private point(e: MouseEvent) {
    const r = this.sheet().nativeElement.getBoundingClientRect();
    const z = this.s.zoom();
    return { x: (e.clientX - r.left) / z - this.m().page.left, y: (e.clientY - r.top) / z };
  }

  private bandAt(y: number) {
    return this.strips().findLast((st) => st.top <= y) ?? this.strips()[0];
  }

  protected down(e: PointerEvent) {
    if (e.button !== 0) return;
    const on = e.target as HTMLElement;
    // Leaves any field being typed in, so its change is kept.
    (document.activeElement as HTMLElement | null)?.blur();
    e.preventDefault();
    const hit = on.closest<HTMLElement>('[data-ref]')?.dataset['ref'];
    const grip = on.dataset['grip'] as ops.Grip | undefined;
    const edge = on.dataset['edge'];
    const p = this.point(e);
    const under = this.bandAt(p.y)?.band;
    const refs = this.s.refs();

    if (this.s.tool()) {
      if (under === undefined) return;
      if (this.s.model().bands[under].h === null) {
        return this.s.say(t('Questa sezione è a scorrimento: convertila in posizione libera per disegnarci.'));
      }
      this.drag = { kind: 'draw', band: under };
    } else if (grip) {
      this.drag = { kind: 'size', ref: refs[0], grip };
    } else if (edge) {
      this.s.select([], Number(edge));
      this.drag = { kind: 'band', band: Number(edge) };
    } else if (hit) {
      const [b, i] = hit.split(':').map(Number);
      const r = { b, i };
      const known = refs.some((x) => ops.same(x, r));
      if (e.shiftKey || e.ctrlKey || e.metaKey) {
        this.s.select(known ? refs.filter((x) => !ops.same(x, r)) : [...refs, r]);
        return;
      }
      if (!known) this.s.select([r]);
      this.drag = { kind: 'move', refs: this.s.refs() };
    } else {
      const keep = e.shiftKey ? refs : [];
      this.s.select(keep, under ?? null);
      this.drag = { kind: 'marquee', keep };
    }
    this.from = p;
    this.base = this.s.model();
    this.going = false;
    this.sheet().nativeElement.setPointerCapture(e.pointerId);
  }

  protected moved(e: PointerEvent) {
    const d = this.drag;
    if (!d || !this.base) return;
    const p = this.point(e);
    let dx = p.x - this.from.x;
    let dy = p.y - this.from.y;
    if (!this.going && Math.hypot(this.px(dx), this.px(dy)) < DRAG_PX) return;
    this.going = true;

    if (d.kind === 'marquee' || d.kind === 'draw') {
      if (d.kind === 'draw' && this.s.tool() === 'line' && e.shiftKey) {
        if (Math.abs(dx) > Math.abs(dy)) dy = 0;
        else dx = 0;
      }
      this.stretch = { dx, dy };
      this.area.set({ x: Math.min(0, dx) + this.from.x, y: Math.min(0, dy) + this.from.y, w: Math.abs(dx), h: Math.abs(dy) });
      return;
    }
    const m = ops.clone(this.base);
    if (d.kind === 'band') {
      const b = m.bands[d.band];
      b.h = Math.max(ops.leastHeight(b), ops.round(Math.round((b.h! + dy) / ops.GRID) * ops.GRID));
      this.s.draft.set(m);
      return;
    }
    const refs = d.kind === 'move' ? d.refs : [d.ref];
    const by = e.altKey ? { x: ops.round(dx), y: ops.round(dy) } : this.snapped(m, d, refs, dx, dy);
    if (d.kind === 'move') {
      this.shift = by;
      ops.nudge(m, refs, by.x, by.y);
    } else {
      ops.resize(ops.at(m, d.ref), d.grip, by.x, by.y);
      ops.settle(m, refs);
    }
    this.s.draft.set(m);
  }

  private shift = { x: 0, y: 0 };
  private stretch = { dx: 0, dy: 0 };

  /** Pull the moving edges to those of the objects that stay, and the margins. */
  private snapped(m: Model, d: Drag & { kind: 'move' | 'size' }, refs: Ref[], dx: number, dy: number) {
    const tops = new Map(this.strips().map((st) => [st.band, st.top]));
    const xs = [0, this.width()];
    const ys: number[] = [];
    m.bands.forEach((b, bi) => {
      if (b.h === null) return;
      const top = tops.get(bi)!;
      ys.push(top, top + b.h);
      b.items.forEach((o, i) => {
        if (refs.some((r) => ops.same(r, { b: bi, i }))) return;
        const r = ops.bounds(o);
        xs.push(r.x, r.x + r.w);
        ys.push(top + r.y, top + r.y + r.h);
      });
    });
    let ex: number[] = [];
    let ey: number[] = [];
    if (d.kind === 'move') {
      const all = refs.map((r) => ({ top: tops.get(r.b)!, o: ops.at(m, r) })).filter((x) => ops.isPlaced(x.o));
      if (!all.length) return { x: 0, y: 0 };
      const rs = all.map(({ top, o }) => ({ ...ops.bounds(o), top }));
      ex = [Math.min(...rs.map((r) => r.x)), Math.max(...rs.map((r) => r.x + r.w))];
      ey = [Math.min(...rs.map((r) => r.top + r.y)), Math.max(...rs.map((r) => r.top + r.y + r.h))];
    } else {
      const o = ops.at(m, d.ref);
      const top = tops.get(d.ref.b)!;
      const r = ops.bounds(o);
      if (d.grip === 'start') [ex, ey] = [[o.x!], [top + o.y!]];
      else if (d.grip === 'end') [ex, ey] = [[o.x2!], [top + o.y2!]];
      else {
        if (d.grip.includes('e')) ex = [r.x + r.w];
        if (d.grip.includes('w')) ex = [r.x];
        if (d.grip.includes('n')) ey = [top + r.y];
        if (d.grip.includes('s')) ey = [top + r.y + r.h];
      }
    }
    const reach = SNAP_PX / this.s.zoom();
    const go = (edges: number[], targets: number[], by: number) =>
      edges.length ? ops.snap(edges.map((v) => v + by), targets, reach) : { by: 0, at: null };
    const x = go(ex, xs, dx);
    const y = go(ey, ys, dy);
    this.guideX.set(x.at);
    this.guideY.set(y.at);
    return { x: ops.round(dx + x.by), y: ops.round(dy + y.by) };
  }

  protected up() {
    const d = this.drag;
    const draft = this.s.draft();
    const area = this.area();
    const going = this.going;
    this.cancel();
    if (!d) return;
    if (d.kind === 'draw') {
      this.draw(d.band, going && area ? area : null);
    } else if (!going) {
      return;
    } else if (d.kind === 'marquee' && area) {
      const inside = this.within(area).filter((r) => !d.keep.some((k) => ops.same(k, r)));
      if (inside.length) this.s.select([...d.keep, ...inside]);
    } else if (d.kind === 'move') {
      this.s.select(this.s.change((m) => ops.move(m, d.refs, this.shift.x, this.shift.y)));
    } else if (draft) {
      this.s.change((m) => Object.assign(m, draft));
    }
  }

  protected cancel() {
    this.drag = null;
    this.going = false;
    this.s.draft.set(null);
    this.guideX.set(null);
    this.guideY.set(null);
    this.area.set(null);
  }

  private within(a: ops.Rect): Ref[] {
    const refs: Ref[] = [];
    for (const st of this.strips()) {
      this.m().bands[st.band].items.forEach((o, i) => {
        if (!ops.isPlaced(o)) return;
        const r = ops.bounds(o);
        const y = r.y + st.top;
        const meets = r.x <= a.x + a.w && r.x + r.w >= a.x && y <= a.y + a.h && y + r.h >= a.y;
        // A frame around the area is not something the area was drawn over.
        const around = o.kind === 'rect' && r.x < a.x && r.x + r.w > a.x + a.w && y < a.y && y + r.h > a.y + a.h;
        if (meets && !around) refs.push({ b: st.band, i });
      });
    }
    return refs;
  }

  private draw(band: number, area: ops.Rect | null) {
    const kind = this.s.tool()!;
    const top = this.strips().find((st) => st.band === band)!.top;
    const grid = (n: number) => Math.round(n / ops.GRID) * ops.GRID;
    const usual = { box: { w: 40, h: 5 }, line: { w: 60, h: 0 }, rect: { w: 40, h: 15 },
      image: { w: 40, h: 30 }, barcode: { w: 50, h: 15 }, chart: { w: 100, h: 60 }, crosstab: { w: 0, h: 30 },
      subreport: { w: 0, h: 15 } }[kind];
    let r = { x: grid(this.from.x), y: grid(this.from.y - top), ...usual };
    // As many columns as the data makes, or a report of its own: all the way across.
    if (kind === 'crosstab' || kind === 'subreport') r.w = Math.max(40, ops.contentWidth(this.m()) - r.x);
    if (area && kind === 'line') {
      // A line keeps the direction it was drawn in.
      r = { x: r.x, y: r.y, w: grid(this.stretch.dx), h: grid(this.stretch.dy) };
    } else if (area) {
      r = { x: grid(area.x), y: grid(area.y - top), w: Math.max(ops.GRID * 2, grid(area.w)), h: Math.max(ops.GRID * 2, grid(area.h)) };
    }
    this.s.addItem(kind, band, r);
    if (kind === 'box') this.open(this.s.refs()[0]);
    if (kind === 'image') void this.s.choosePicture(!area);
  }

  // -------------------------------------------------------------------- text

  protected edit(e: MouseEvent) {
    // The sheet holds the pointer since it went down, and is what the event names.
    const under = document.elementsFromPoint(e.clientX, e.clientY).map((x) => x.closest<HTMLElement>('[data-ref]'));
    const hit = under.find((x) => x)?.dataset['ref'];
    if (!hit) return;
    const [b, i] = hit.split(':').map(Number);
    const o = this.m().bands[b].items[i];
    if (o.kind === 'box') this.open({ b, i });
    if (o.kind === 'image') void this.s.choosePicture();
    if (o.kind === 'subreport') this.s.enter(o.report!);
  }

  private open(r: Ref) {
    this.editing.set(r);
    setTimeout(() => {
      this.inline()?.nativeElement.focus();
      this.inline()?.nativeElement.select();
    });
  }

  protected write(r: Ref, value: string) {
    if (!this.isEditing(r)) return;
    this.editing.set(null);
    const text = value.replace(/\s*\n\s*/g, ' ');
    if (text !== this.item(r)?.content) this.s.change((m) => (ops.at(m, r).content = text));
  }

  protected drop(e: DragEvent) {
    const raw = e.dataTransfer?.getData('application/x-primelayout-field');
    const file = [...(e.dataTransfer?.files ?? [])].find((f) => f.type.startsWith('image/'));
    if (!raw && !file) return;
    e.preventDefault();
    const p = this.point(e);
    const st = this.bandAt(p.y);
    if (!st) return;
    if (this.m().bands[st.band].h === null) {
      return this.s.say(t('Questa sezione è a scorrimento: convertila in posizione libera per aggiungere oggetti.'));
    }
    const grid = (n: number) => Math.round(n / ops.GRID) * ops.GRID;
    if (file) return void this.s.dropPicture(file, st.band, Math.max(0, grid(p.x)), Math.max(0, grid(p.y - st.top)));
    this.s.addField(JSON.parse(raw!) as Field, st.band, grid(p.x), Math.max(0, grid(p.y - st.top - 2)));
  }

  // ---------------------------------------------------------------- keyboard

  protected key(e: KeyboardEvent) {
    const on = e.target as HTMLElement;
    if (on.closest('input, textarea, select, dialog')) return;
    const c = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    const arrows: Record<string, [number, number]> = {
      arrowleft: [-1, 0], arrowright: [1, 0], arrowup: [0, -1], arrowdown: [0, 1],
    };
    if (c && k === 'z') e.shiftKey ? this.s.redo() : this.s.undo();
    else if (c && k === 'y') this.s.redo();
    else if (c && k === 'c' && this.s.refs().length) this.s.copy();
    else if (c && k === 'x' && this.s.refs().length) {
      this.s.copy();
      this.s.remove();
    } else if (c && k === 'v') this.s.paste();
    else if (c && k === 'd') this.s.duplicate();
    else if (c && k === 'a') this.s.selectAll();
    else if (k === 'delete' || k === 'backspace') this.s.refs().length && this.s.remove();
    else if (k === 'escape') {
      if (this.drag) this.cancel();
      else if (this.s.tool()) this.s.tool.set(null);
      else if (this.s.refs().length || this.s.band() !== null) this.s.select([]);
      else this.s.enter(null);
    } else if ((k === 'f2' || k === 'enter') && this.s.refs().length === 1 && on.tagName !== 'BUTTON') {
      const o = this.s.selected()[0];
      if (o.kind === 'subreport') this.s.enter(o.report!);
      else if (o.kind === 'box') this.open(this.s.refs()[0]);
      else return;
    } else if (arrows[k] && this.s.refs().length) {
      const n = e.shiftKey ? 5 : e.altKey ? 0.1 : ops.GRID;
      const [x, y] = arrows[k];
      this.s.setItems((o, m) => ops.nudge(m, ops.find(m, [o]), x * n, y * n), 'arrows');
    } else return;
    e.preventDefault();
  }
}
