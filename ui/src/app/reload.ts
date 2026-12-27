// While working on the designer, `primelayout-studio --site` serves the page
// and tells it its version; the page then watches for a newer one. Published,
// or in the studio, there is no version and nothing of this runs.

const EVERY_MS = 1000;
/** How long without a key or a click means nobody is in the middle of something. */
const QUIET_MS = 1500;

export const version = globalThis.document?.querySelector<HTMLMetaElement>('meta[name=version]')?.content ?? '';

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

async function ask(): Promise<string> {
  try {
    const r = await fetch('/api/version');
    return r.ok ? await r.text() : '';
  } catch {
    return ''; // The server is being restarted.
  }
}

/**
 * Ends when there is a version other than `now`, the same twice in a row:
 * a build writes many files, and the last one is the one to wait for.
 */
export async function newer(now = version, get = ask, every = EVERY_MS): Promise<void> {
  for (let last = now; ; ) {
    await wait(every);
    const v = await get();
    if (v && v !== now && v === last) return;
    last = v;
  }
}

/** Ends when nothing is being typed, dragged or answered; what was typed in a field counts as entered. */
export async function quiet(busy: () => boolean): Promise<void> {
  let last = Date.now();
  let down = false;
  const touched = (e: Event) => {
    last = Date.now();
    if (e.type === 'pointerdown') down = true;
    if (e.type === 'pointerup' || e.type === 'pointercancel') down = false;
  };
  const events = ['keydown', 'input', 'pointerdown', 'pointerup', 'pointercancel', 'wheel'];
  events.forEach((e) => addEventListener(e, touched, { capture: true, passive: true }));
  while (down || busy() || document.querySelector('dialog[open]') || Date.now() - last < QUIET_MS) await wait(200);
  events.forEach((e) => removeEventListener(e, touched, { capture: true }));
  (document.activeElement as HTMLElement | null)?.blur();
}
