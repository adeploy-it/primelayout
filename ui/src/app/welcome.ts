import { Component, ElementRef, computed, inject, signal, viewChild } from '@angular/core';

import { t } from './i18n';
import { Store } from './store';

/** The reports the site ships, in `site/examples`: a file name, a title, what it shows. */
export const EXAMPLES = (): [string, string, string][] => [
  ['invoice', t('Fattura'), t('Righe, IVA e totali calcolati')],
  ['sales', t('Vendite con gruppi'), t('Totali di gruppo, progressivi e riporti')],
  ['dashboard', t('Cruscotto con grafici'), t('Sei grafici in una pagina')],
  ['crosstab', t('Tabelle incrociate'), t('Righe e colonne prese dai dati')],
  ['catalog', t('Catalogo con immagini'), t('Fotografie, codici a barre e QR')],
  ['customers', t('Clienti con sottoreport'), t('Una scheda per cliente, con i suoi ordini')],
];

/** What someone who opens the site for the first time sees: what it is, and where to start. */
@Component({
  selector: 'pl-welcome',
  template: `
    <dialog #dialog class="welcome" aria-labelledby="welcome-title">
      <h2 id="welcome-title">{{ t('Disegna report di stampa dai tuoi dati') }} <span class="beta">beta</span></h2>
      <p>{{ t('Trascina i campi sul foglio, aggiungi gruppi, totali e grafici, poi esporta in PDF o HTML. È gratuito e non serve registrarsi: report e dati restano nel tuo browser.') }}</p>
      <h3>{{ t('Parti da un modello') }}</h3>
      <div class="cards">
        @for (x of examples(); track x[0]) {
          <button type="button" (click)="example(x[0], x[1])"><img [src]="'examples/' + x[0] + '.png'" alt="" width="240" height="150"><strong>{{ x[1] }}</strong><small>{{ x[2] }}</small></button>
        }
      </div>
      <h3>{{ t('Oppure parti dai tuoi dati') }}</h3>
      <p>{{ t('Un file JSON: un elenco di record, o un oggetto che ne contiene.') }} <a href="guide.html#data" target="_blank">{{ t('Come deve essere fatto') }}</a></p>
      @if (error()) { <p class="bad" role="alert">{{ error() }}</p> }
      <div class="end">
        <a href="guide.html" target="_blank">{{ t('Guida') }}</a><a href="privacy.html" target="_blank">{{ t('Privacy') }}</a><span class="gap"></span>
        <input #file type="file" hidden accept=".json" (change)="picked(file)">
        <button type="button" class="b" (click)="blank()">{{ t('Foglio vuoto') }}</button>
        <button type="button" class="main" (click)="file.click()">{{ t('Scegli il file JSON…') }}</button>
      </div>
    </dialog>
  `,
})
export class Welcome {
  protected readonly t = t;
  private readonly s = inject(Store);
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('dialog');
  protected readonly examples = computed(EXAMPLES);
  protected readonly error = signal('');

  show() {
    this.error.set('');
    this.dialog().nativeElement.showModal();
  }

  protected async example(name: string, title: string) {
    if (!this.s.sure()) return;
    if (await this.s.example(name, title)) this.close();
    else this.error.set(this.s.status());
  }

  protected async blank() {
    if (!this.s.sure()) return;
    await this.s.create();
    this.close();
  }

  protected async picked(input: HTMLInputElement) {
    const file = input.files?.[0];
    input.value = '';
    if (!file || !this.s.sure()) return;
    const json = await file.text();
    try {
      JSON.parse(json);
    } catch (e) {
      return this.error.set(t('{name} non è un JSON valido: {error}', { name: file.name, error: (e as Error).message }));
    }
    await this.s.create(json);
    this.close();
  }

  private close() {
    this.dialog().nativeElement.close();
  }
}
