import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

const script = readFileSync(new URL('../site/visit.js', import.meta.url), 'utf8');

/** What the page sends when it opens, `undefined` for nothing. */
function visit(page: { host?: string; referrer?: string; navigator?: object } = {}) {
  const sent: { url: string; body: string; options: Record<string, unknown> }[] = [];
  const hostname = page.host ?? 'site.example';
  runInNewContext(script, {
    URL,
    document: {
      title: 'Salaries of Mario Rossi.plyt – PrimeLayout',
      referrer: page.referrer ?? '',
      currentScript: { dataset: { umami: 'https://umami.example', website: 'the-id', host: 'site.example' } },
    },
    location: { hostname, pathname: '/designer', search: '?secret', hash: '#secret', href: `https://${hostname}/designer?secret#secret` },
    navigator: { language: 'en-GB', ...page.navigator },
    screen: { width: 1920, height: 1080 },
    fetch: async (url: string, options: { body: string }) => { sent.push({ url, body: options.body, options }); },
  });
  assert.ok(sent.length <= 1);
  return sent[0];
}

test('a visit says which page, from which site, and never the name of a report', () => {
  const v = visit({ referrer: 'https://news.example/thread?user=mario' });
  assert.equal(v.url, 'https://umami.example/api/send');
  assert.deepEqual(JSON.parse(v.body), {
    type: 'event',
    payload: {
      website: 'the-id', hostname: 'site.example', url: '/designer', referrer: 'https://news.example',
      language: 'en-GB', screen: '1920x1080',
    },
  });
  assert.equal(v.options['credentials'], 'omit');
});

test('copies on other addresses, and browsers that ask not to be tracked, are not counted', () => {
  assert.equal(visit({ host: '127.0.0.1' }), undefined);
  assert.equal(visit({ navigator: { doNotTrack: '1' } }), undefined);
  assert.equal(visit({ navigator: { globalPrivacyControl: true } }), undefined);
});
