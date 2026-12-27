import { Component, ElementRef, inject, input, signal } from '@angular/core';

/** A line of a menu: something to do, or a heading over the ones after it. */
export interface Entry {
  label: string;
  run?: () => unknown;
  /** The keys that do the same. */
  keys?: string;
  off?: boolean;
  /** Whether it is ticked, for what can be on or off. */
  on?: boolean;
  /** Set when it is one of several, of which one is on. */
  one?: boolean;
  /** A line above it. */
  apart?: boolean;
}

export interface Menu {
  label: string;
  entries: Entry[];
  /** What to call it, when the label is too short to say. */
  name?: string;
  icon?: string;
}

/** Menus in a row, or a single one: with the mouse, or with the arrows alone. */
@Component({
  selector: 'pl-menus',
  host: { '(document:pointerdown)': 'away($event)', '(window:blur)': 'open.set(null)', '(keydown)': 'key($event)' },
  template: `
    @for (m of menus(); track $index; let i = $index) {
      <div class="menu">
        <button type="button" class="opener" aria-haspopup="menu" [attr.aria-expanded]="open() === i" [attr.aria-label]="m.name ?? m.label"
          [title]="m.name ?? ''" (click)="toggle(i)" (pointerenter)="over(i)">
          @if (m.icon) { <svg viewBox="0 0 20 20" aria-hidden="true"><path [attr.d]="m.icon" /></svg> }<span>{{ m.label }}</span></button>
        @if (open() === i) {
          <div class="popup" role="menu" [attr.aria-label]="m.name ?? m.label">
            @for (e of m.entries; track $index) {
              @if (e.apart) { <hr> }
              @if (e.run) {
                <button type="button" tabindex="-1" [attr.role]="e.on === undefined ? 'menuitem' : e.one ? 'menuitemradio' : 'menuitemcheckbox'"
                  [attr.aria-checked]="e.on ?? null" [disabled]="e.off" (click)="choose(e)" (pointerenter)="point($event)">
                  <i aria-hidden="true">{{ e.on ? '✓' : '' }}</i><span>{{ e.label }}</span>@if (e.keys) { <kbd>{{ e.keys }}</kbd> }</button>
              } @else { <p>{{ e.label }}</p> }
            }
          </div>
        }
      </div>
    }
  `,
})
export class Menus {
  readonly menus = input.required<Menu[]>();
  protected readonly open = signal<number | null>(null);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;

  private openers = () => [...this.host.querySelectorAll<HTMLButtonElement>('.opener')];
  private lines = () => [...this.host.querySelectorAll<HTMLButtonElement>('.popup button:enabled')];

  protected toggle(i: number) {
    this.open.set(this.open() === i ? null : i);
  }

  /** With one open, passing over another opens that. */
  protected over(i: number) {
    if (this.open() !== null) this.show(i);
  }

  protected point(e: Event) {
    (e.currentTarget as HTMLElement).focus({ preventScroll: true });
  }

  protected away(e: Event) {
    if (!this.host.contains(e.target as Node)) this.open.set(null);
  }

  /** The keyboard goes back to the sheet, where arrows move the objects. */
  protected choose(e: Entry) {
    this.open.set(null);
    (document.activeElement as HTMLElement | null)?.blur();
    e.run!();
  }

  private show(i: number, line?: 'first' | 'last') {
    this.open.set(i);
    this.openers()[i].focus();
    if (line) setTimeout(() => this.lines().at(line === 'first' ? 0 : -1)?.focus());
  }

  protected key(e: KeyboardEvent) {
    const openers = this.openers();
    const now = this.open();
    const at = now ?? openers.indexOf(document.activeElement as HTMLButtonElement);
    const lines = this.lines();
    const line = lines.indexOf(document.activeElement as HTMLButtonElement);
    const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (e.key === 'Escape' && now !== null) {
      this.open.set(null);
      openers[now].focus();
    } else if (step && openers.length > 1) {
      const next = (at + step + openers.length) % openers.length;
      if (now === null) openers[next].focus();
      else this.show(next, 'first');
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      const down = e.key === 'ArrowDown';
      if (now === null) this.show(at, down ? 'first' : 'last');
      else lines.at(line < 0 ? (down ? 0 : -1) : (line + (down ? 1 : -1)) % lines.length)?.focus();
    } else if ((e.key === 'Home' || e.key === 'End') && now !== null) {
      lines.at(e.key === 'Home' ? 0 : -1)?.focus();
    } else {
      if (e.key === 'Tab') this.open.set(null);
      return;
    }
    // Not for the sheet as well, where arrows move what is selected.
    e.preventDefault();
    e.stopPropagation();
  }
}
