import { bootstrapApplication } from '@angular/platform-browser';

import { App } from './app/app';
import { Engine, StudioEngine, WebEngine } from './app/engine';

// The same page is served by the studio and published as a site; the site's
// copy says so in its head (see `scripts/site.mjs`).
const web = document.querySelector<HTMLMetaElement>('meta[name=engine]')?.content === 'web';

bootstrapApplication(App, {
  providers: [{ provide: Engine, useClass: web ? WebEngine : StudioEngine }],
}).catch((e) => console.error(e));
