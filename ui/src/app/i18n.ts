// The designer's own texts in more than one language. A text is asked for by
// its Italian wording, and a language is a catalogue from that to its own:
// to add one, write its file and list it here.

import { signal } from '@angular/core';

import { en } from './en.ts';

export interface Language {
  code: string;
  /** As who speaks it writes it. */
  name: string;
  /** How numbers print in a report started in it. */
  locale: string;
  /** `null` for the language the texts are written in. */
  texts: Record<string, string> | null;
}

export const LANGUAGES: Language[] = [
  { code: 'it', name: 'Italiano', locale: 'it-IT', texts: null },
  { code: 'en', name: 'English', locale: 'en-GB', texts: en },
];

const COOKIE = 'primelayout-lang';
const YEAR = 365 * 24 * 60 * 60;

const byCode = (code: string | undefined) => LANGUAGES.find((l) => l.code === code);

/** The languages a page offers: all, or those it names, like `en`. */
export function offer(only: string | undefined): Language[] {
  const some = LANGUAGES.filter((l) => only?.split(' ').includes(l.code));
  return some.length ? some : LANGUAGES;
}

/** The language chosen before, or the first of the browser's that there is. */
export function pickLang(cookies: string, wanted: readonly string[], among = LANGUAGES): string {
  const chosen = new RegExp(`(?:^|;\\s*)${COOKIE}=(\\w+)`).exec(cookies)?.[1];
  const known = [chosen, ...wanted.map((w) => w.split('-')[0].toLowerCase())].find((c) => among.some((l) => l.code === c));
  return known ?? 'en';
}

// Tests have no page, and read the texts as they are written.
const page = typeof document === 'undefined' ? null : document;
/** What there is to choose from; the published site says so in its head (see `scripts/site.mjs`). */
export const offered = offer(page?.querySelector<HTMLMetaElement>('meta[name=languages]')?.content);
const current = signal(page ? pickLang(page.cookie, navigator.languages, offered) : 'it');
if (page) page.documentElement.lang = current();

/** The language on screen; what reads it follows a change at once. */
export const lang = current.asReadonly();
export const language = () => byCode(lang())!;

/**
 * Change language. A cookie remembers it, and not the browser's storage,
 * because the studio may listen on another port each time.
 */
export function setLang(code: string) {
  if (!byCode(code)) return;
  current.set(code);
  if (!page) return;
  page.documentElement.lang = code;
  page.cookie = `${COOKIE}=${code}; max-age=${YEAR}; path=/; SameSite=Strict`;
}

let forced: Language | null = null;

/**
 * A text of the designer, given in Italian, with what goes at each `{name}`.
 * After a `##`, which does not show, comes what tells it from another that is
 * the same in Italian and not elsewhere.
 */
export function t(text: string, values?: Record<string, unknown>): string {
  const own = (forced ?? language()).texts?.[text] ?? text.split('##')[0];
  return values ? own.replace(/\{(\w+)\}/g, (hole, k) => (k in values ? String(values[k]) : hole)) : own;
}

/** Whether a text is what `f` gives in any language: one may have changed it since. */
export function isAny(text: string | null | undefined, f: () => string | null | undefined): boolean {
  try {
    return LANGUAGES.some((l) => {
      forced = l;
      return f() === text;
    });
  } finally {
    forced = null;
  }
}
