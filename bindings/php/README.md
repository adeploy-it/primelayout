# PrimeLayout for PHP

Make PDF and HTML reports from a template and JSON data, on your own server.
The engine runs inside your program: it works offline, and your data goes
nowhere. Templates are text files, drawn with the
[designer](https://primelayout.adeploy.it/designer) or
[written by hand](https://github.com/adeploy-it/primelayout/blob/main/docs/TEMPLATES.md).

```php
use PrimeLayout\Report;

$template = file_get_contents('invoice.plyt');
$pdf = Report::renderPdf($template, [
    'number' => '7/2026',
    'lines' => [['desc' => 'Hosting', 'qty' => 2, 'amount' => 80]],
]);
file_put_contents('invoice.pdf', $pdf);
```

`Report::renderHtml` takes the same and gives the same pages as HTML. PHP 8.1
or newer, on Windows (x64), macOS and any Linux. The package carries a small
program that makes the reports, so there is no extension to install, but
`proc_open` must be allowed: some shared hosts turn it off.

[All the options, fonts and errors](https://github.com/adeploy-it/primelayout/blob/main/docs/LIBRARIES.md).

## License

The [GNU AGPL, version 3](https://github.com/adeploy-it/primelayout/blob/main/LICENSE):
if you give others a program with PrimeLayout inside, they must get the source
of the whole program. For closed products there is a
[commercial license](https://github.com/adeploy-it/primelayout/blob/main/LICENSING.md).
The reports you make are yours.
