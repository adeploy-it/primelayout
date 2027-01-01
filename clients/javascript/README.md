# primelayout-client

PDF and HTML reports from a template and JSON data, in JavaScript and
TypeScript. It calls the [PrimeLayout](https://primelayout.adeploy.it)
[API](https://github.com/adeploy-it/primelayout/blob/main/docs/API.md), so
there is no engine to install. It has no dependencies, and runs on Node.js
20.19 or newer and in browsers.

```sh
npm install primelayout-client
```

```js
import { readFile, writeFile } from 'node:fs/promises';
import { PrimeLayoutClient } from 'primelayout-client';

const client = new PrimeLayoutClient();
const template = await readFile('invoice.plyt', 'utf8');
const data = { number: '7/2026', lines: [{ desc: 'Hosting', qty: 2, amount: 80 }] };

await writeFile('invoice.pdf', await client.renderPdf(template, data));
const page = await client.renderHtml(template, data);
```

The template is a text file: draw it in the
[designer](https://primelayout.adeploy.it/designer), or
[write it](https://github.com/adeploy-it/primelayout/blob/main/docs/TEMPLATES.md).

In a browser, `renderPdf` gives the bytes to show or download:

```js
const pdf = new Blob([await client.renderPdf(template, data)], { type: 'application/pdf' });
window.open(URL.createObjectURL(pdf));
```

## Options

```js
const client = new PrimeLayoutClient({ url: 'https://reports.example.com', timeout: 30 });
await client.renderPdf(template, data, { params: { year: 2026 }, strict: true, signal });
```

- `url`: your own copy of the service; ours when absent.
- `timeout`: seconds to wait for a report, 60 when absent.
- `params`: the values of the report's `@param`s.
- `strict`: fail if a reader would see problems, such as cut text.
- `signal`: an `AbortSignal`, to give up early.

## Errors

When there is no report, the call fails with a `PrimeLayoutError`:

```js
import { PrimeLayoutError } from 'primelayout-client';

try {
  await client.renderPdf(template, data);
} catch (e) {
  if (!(e instanceof PrimeLayoutError)) throw e;
  console.error(e.stage, e.message); // template line 12: …
}
```

`stage` says what went wrong, [as in the API](https://github.com/adeploy-it/primelayout/blob/main/docs/API.md#errors),
or is `connection` when the service did not answer. There are also `status`,
`line`, `issues` (what `strict` found) and `retryAfter`, the seconds to wait when you
have asked too much: our service makes 30 reports a minute for each address.
The client does not try again by itself.

The template and the data travel to the service, which does not keep them:
[privacy](https://github.com/adeploy-it/primelayout/blob/main/docs/API.md#privacy).

## License

[MIT](https://opensource.org/license/mit), in closed products too. The engine behind the service has
[a licence of its own](https://github.com/adeploy-it/primelayout/blob/main/LICENSING.md).
