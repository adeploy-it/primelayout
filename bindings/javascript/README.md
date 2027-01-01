# PrimeLayout for JavaScript and TypeScript

Make PDF and HTML reports from a template and JSON data, in Node and in the
browser. The engine runs inside your program: it works offline, and your data goes
nowhere. Templates are text files, drawn with the
[designer](https://primelayout.adeploy.it/designer) or
[written by hand](https://github.com/adeploy-it/primelayout/blob/main/docs/TEMPLATES.md).

```js
import { readFile, writeFile } from 'node:fs/promises';
import { renderPdf } from 'primelayout';

const template = await readFile('invoice.plyt', 'utf8');
const pdf = await renderPdf(template, {
  number: '7/2026',
  lines: [{ desc: 'Hosting', qty: 2, amount: 80 }],
});
await writeFile('invoice.pdf', pdf);
```

`renderHtml` takes the same and gives the same pages as HTML. Node 18 or
newer; no dependencies, and nothing to compile.

[All the options, fonts and errors](https://github.com/adeploy-it/primelayout/blob/main/docs/LIBRARIES.md).

## License

The [GNU AGPL, version 3](https://github.com/adeploy-it/primelayout/blob/main/LICENSE):
if you give others a program with PrimeLayout inside, they must get the source
of the whole program. For closed products there is a
[commercial license](https://github.com/adeploy-it/primelayout/blob/main/LICENSING.md).
The reports you make are yours.
