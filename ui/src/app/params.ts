import { Component, ElementRef, effect, inject, viewChild } from '@angular/core';

import { t } from './i18n';
import * as ops from './ops';
import { Store } from './store';
import type { Param } from './types';

const TYPES = (): [Param['type'], string][] => [['text', t('Testo')], ['number', t('Numero')], ['date', t('Data')], ['yesno', t('Sì o no')]];

/** What the report asks for when it is run. */
@Component({
  selector: 'pl-params',
  template: `
    <dialog #dialog aria-labelledby="params-title" (close)="closed()">
      <h2 id="params-title">{{ s.open() === null ? t('Parametri del report') : t('Parametri del sottoreport {name}', { name: s.open() }) }}</h2>
      <p class="note">{{ s.open() === null ? t('Si chiedono in Anteprima, prima di stampare.') : t('Li riceve dal report, dove il sottoreport è disegnato.') }} {{ t('Nelle formule si leggono come param.nome, per esempio nel filtro delle righe.') }}</p>
      @for (p of s.model().params; track $index; let i = $index) {
        <div class="entry" role="group" [attr.aria-label]="t('Parametro {name}', { name: p.name })">
          <label class="stack">{{ t('Nome') }}<input #name type="text" [value]="p.name" (change)="rename(p, name)"></label>
          <label class="stack">{{ t('Domanda') }}<input #label type="text" [value]="p.label ?? ''" [placeholder]="p.name" (change)="set(i, { label: label.value.trim() || null })"></label>
          <label class="stack">{{ t('Tipo') }}
            <select #type (change)="retype(i, type.value)">
              @for (o of types(); track o[0]) { <option [value]="o[0]" [selected]="o[0] === p.type">{{ o[1] }}</option> }
            </select></label>
          <label class="stack">{{ t('Se lasciato vuoto') }}
            @if (p.type === 'yesno') {
              <select #yes (change)="set(i, { default: yes.value || null })">
                @for (o of answers(); track o[0]) { <option [value]="o[0]" [selected]="o[0] === (p.default ?? '')">{{ o[1] }}</option> }
              </select>
            } @else {
              <input #usual [type]="p.type" step="any" [value]="p.default ?? ''" (change)="set(i, { default: usual.value.trim() || null })">
            }</label>
          <button type="button" class="b" [attr.aria-label]="t('Elimina {name}', { name: p.name })" (click)="remove(i)">{{ t('Elimina') }}</button>
        </div>
      } @empty { <p>{{ t('Nessun parametro.') }}</p> }
      <div class="end">
        <button type="button" class="b" (click)="add()">{{ t('Aggiungi parametro') }}</button>
        <button type="button" class="main" (click)="dialog.close()">{{ t('Fatto') }}</button></div>
    </dialog>
  `,
})
export class Params {
  protected readonly t = t;
  protected readonly s = inject(Store);
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('dialog');
  protected readonly types = TYPES;
  protected readonly answers = () => [['', t('non indicato')], ['true', t('sì')], ['false', t('no')]];

  constructor() {
    effect(() => {
      const open = this.s.dialog() === 'params';
      const d = this.dialog().nativeElement;
      if (open && !d.open) d.showModal();
      else if (!open && d.open) d.close();
    });
  }

  protected closed() {
    if (this.s.dialog() === 'params') this.s.dialog.set(null);
  }

  protected add() {
    this.s.change(ops.addParam);
  }

  protected set(i: number, to: Partial<Param>) {
    this.s.change((m) => Object.assign(m.params[i], to));
  }

  /** A default of the old type would not read as one of the new. */
  protected retype(i: number, type: string) {
    this.set(i, { type: type as Param['type'], default: null });
    const { name } = this.s.model().params[i];
    if (this.s.open() === null) this.s.params.update((all) => ({ ...all, [name]: '' }));
  }

  protected rename(p: Param, input: HTMLInputElement) {
    const same = ops.asName(input.value) === p.name;
    // Tried on a copy first: a name that is taken is not a step to undo.
    const good = same || ops.renameParam(structuredClone(this.s.model()), p.name, input.value);
    if (good && !same) this.s.change((m) => ops.renameParam(m, p.name, input.value));
    input.value = good ? ops.asName(input.value) : p.name;
  }

  protected remove(i: number) {
    this.s.change((m) => ops.removeParam(m, i));
  }
}
