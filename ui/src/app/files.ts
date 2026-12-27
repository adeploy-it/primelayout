import { Component, ElementRef, inject, signal, viewChild } from '@angular/core';

import type { Folder, Session, StudioEngine } from './engine';
import { t } from './i18n';
import { Store } from './store';

/** The studio's own file dialog: its page has no way to the system's. */
@Component({
  selector: 'pl-files',
  template: `
    <dialog #dialog aria-labelledby="files-title">
      <h2 id="files-title">{{ saving() ? t('Salva con nome') : t('Apri') }}</h2>
      <div class="path"><button type="button" class="b" [disabled]="!folder()?.parent" (click)="list(folder()!.parent!)">{{ t('Livello superiore') }}</button>
        <input type="text" [attr.aria-label]="t('Cartella')" [value]="folder()?.dir ?? ''" (change)="list(value($event))"></div>
      <div class="listing">
        @for (f of folder()?.folders; track f.path) { <button type="button" class="line strong" (click)="list(f.path)">{{ f.name }}</button> }
        @for (f of folder()?.files; track f.path) {
          <button type="button" class="line" (click)="saving() ? name.set(f.name) : open(f.path)">{{ f.name }}</button>
        }
        @if (folder() && !folder()!.folders.length && !folder()!.files.length) { <p class="note">{{ t('Nessuna cartella e nessun file .plyt o .json.') }}</p> }
      </div>
      @if (error()) { <p class="bad" role="alert">{{ error() }}</p> }
      @if (saving()) {
        <label class="stack">{{ t('Nome del file') }}<input type="text" [value]="name()" (input)="name.set(value($event))" (keydown.enter)="save()"></label>
        <p class="note">{{ t('I dati si salvano accanto, con lo stesso nome e l’estensione .json.') }}</p>
      }
      <div class="end"><button type="button" class="b" (click)="dialog.close()">{{ t('Annulla') }}</button>
        @if (saving()) { <button type="button" class="main" [disabled]="!name().trim()" (click)="save()">{{ exists() ? t('Sostituisci') : t('Salva') }}</button> }</div>
    </dialog>
  `,
})
export class Files {
  protected readonly t = t;
  private readonly s = inject(Store);
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('dialog');
  protected readonly folder = signal<Folder | null>(null);
  protected readonly saving = signal(false);
  protected readonly name = signal('');
  protected readonly error = signal('');

  protected value = (e: Event) => (e.target as HTMLInputElement).value;

  private ask<T>(path: string, body: unknown) {
    return (this.s.engine as StudioEngine).ask<T>(path, body);
  }

  async show(saving: boolean) {
    this.saving.set(saving);
    this.name.set(this.s.path() ? this.s.name() : t('nuovo.plyt'));
    await this.list();
    this.dialog().nativeElement.showModal();
  }

  protected async list(dir?: string) {
    const r = await this.ask<Folder>('/api/files', { dir });
    this.error.set(r.ok ? '' : r.error);
    if (r.ok) this.folder.set(r);
  }

  protected exists(): boolean {
    const name = this.file().toLowerCase();
    return !!this.folder()?.files.some((f) => f.name.toLowerCase() === name);
  }

  private file(): string {
    const name = this.name().trim();
    return /\.plyt$/i.test(name) ? name : `${name}.plyt`;
  }

  protected async open(path: string) {
    const r = await this.ask<Session>('/api/open', { path });
    if (!r.ok) return this.error.set(r.error);
    if (await this.s.adopt(r)) this.s.say(t('Aperto {path}', { path }));
    this.dialog().nativeElement.close();
  }

  protected async save() {
    const f = this.folder();
    if (!f || !this.name().trim()) return;
    const path = f.dir.endsWith(f.separator) ? f.dir + this.file() : f.dir + f.separator + this.file();
    if (await this.s.save(path)) this.dialog().nativeElement.close();
    else this.error.set(this.s.status());
  }
}
