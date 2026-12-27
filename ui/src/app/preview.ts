import { Component, computed, inject } from '@angular/core';
import { DomSanitizer } from '@angular/platform-browser';

import { t } from './i18n';
import { Store } from './store';
import type { Param } from './types';

/** The pages as they print, drawn by the engine itself. */
@Component({
  selector: 'pl-preview',
  template: `
    <div class="bar" role="toolbar" [attr.aria-label]="t('Anteprima')">
      <button type="button" class="b" [disabled]="s.page() <= 1" (click)="go(1)">{{ t('Prima') }}</button>
      <button type="button" class="b" [disabled]="s.page() <= 1" (click)="go(s.page() - 1)">{{ t('Indietro') }}</button>
      <label>{{ t('Pagina') }} <input type="number" min="1" [max]="pages()" [value]="s.page()" (change)="typed($event)"> {{ t('di {pages}', { pages: pages() }) }}</label>
      <button type="button" class="b" [disabled]="s.page() >= pages()" (click)="go(s.page() + 1)">{{ t('Avanti') }}</button>
      <button type="button" class="b" [disabled]="s.page() >= pages()" (click)="go(pages())">{{ t('Ultima') }}</button>
    </div>
    @if (s.root().params.length) {
      <form class="bar asks" [attr.aria-label]="t('Parametri')" (submit)="$event.preventDefault()">
        @for (p of s.root().params; track p.name) {
          <label>{{ p.label ?? p.name }}
            @if (p.type === 'yesno') {
              <select #pick (change)="give(p.name, pick.value)">
                @for (o of answers(p); track o[0]) { <option [value]="o[0]" [selected]="o[0] === (s.params()[p.name] ?? '')">{{ o[1] }}</option> }
              </select>
            } @else {
              <input #box [type]="p.type" step="any" [placeholder]="p.default ?? t('tutti')" [title]="p.default ? t('Se lo lasci vuoto vale {value}', { value: p.default }) : ''"
                [value]="s.params()[p.name] ?? ''" (input)="give(p.name, box.value)">
            }</label>
        }
        <button type="button" class="link" [disabled]="!given()" (click)="s.params.set({})">{{ t('Svuota') }}</button>
      </form>
    }
    @if (s.failure(); as f) {
      <p class="banner" role="alert">{{ t('L’anteprima è ferma all’ultima versione valida.') }} {{ s.problems()[0].message }}</p>
    }
    <div class="split">
      @if (marks().length) {
        <nav class="index" [attr.aria-label]="t('Vai al gruppo')">
          <h2>{{ t('Gruppi') }}</h2>
          @for (g of marks(); track $index) {
            <button type="button" class="line" [class.strong]="g.level === 0" [class.on]="g.page === s.page()" [style.padding-left.px]="6 + g.level * 12"
              (click)="go(g.page)">{{ g.label }}<small>{{ g.page }}</small></button>
          }
        </nav>
      }
      <div class="pages" tabindex="0" role="region" [attr.aria-label]="t('Pagina')" [style.--zoom]="s.zoom() / 3.78" [innerHTML]="svg()"></div>
    </div>
  `,
})
export class Preview {
  protected readonly t = t;
  protected readonly s = inject(Store);
  private readonly clean = inject(DomSanitizer);
  protected readonly marks = computed(() => this.s.result()?.marks ?? []);
  protected readonly given = computed(() => Object.values(this.s.params()).some(Boolean));
  protected readonly pages = computed(() => this.s.result()?.pages ?? 1);

  /** Trusted because the engine wrote it, escaping every text it was given. */
  protected readonly svg = computed(() => {
    const r = this.s.result();
    return this.clean.bypassSecurityTrustHtml(r?.svgs[this.s.page() - r.first] ?? '');
  });

  protected answers(p: Param): [string, string][] {
    const usual = p.default === null ? t('non indicato') : p.default === 'true' ? t('sì (predefinito)') : t('no (predefinito)');
    return [['', usual], ['true', t('sì')], ['false', t('no')]];
  }

  protected give(name: string, value: string) {
    this.s.params.update((all) => ({ ...all, [name]: value }));
    this.s.page.set(1);
  }

  protected go(page: number) {
    this.s.page.set(Math.max(1, Math.min(this.pages(), page)));
  }

  protected typed(e: Event) {
    const input = e.target as HTMLInputElement;
    if (input.valueAsNumber) this.go(Math.round(input.valueAsNumber));
    input.value = String(this.s.page());
  }
}
