# adeploy/primelayout-client

PDF and HTML reports from a template and JSON data, in PHP. It calls the
[PrimeLayout](https://primelayout.adeploy.it)
[API](https://github.com/adeploy-it/primelayout/blob/main/docs/API.md), so
there is no engine to install. It needs PHP 8.2 or newer with `curl`, and
nothing else.

```sh
composer require adeploy/primelayout-client
```

```php
use PrimeLayout\Client\PrimeLayoutClient;

$client = new PrimeLayoutClient();
$template = file_get_contents('invoice.plyt');
$data = ['number' => '7/2026', 'lines' => [['desc' => 'Hosting', 'qty' => 2, 'amount' => 80]]];

file_put_contents('invoice.pdf', $client->renderPdf($template, $data));
$page = $client->renderHtml($template, $data);
```

The template is a text file: draw it in the
[designer](https://primelayout.adeploy.it/designer), or
[write it](https://github.com/adeploy-it/primelayout/blob/main/docs/TEMPLATES.md).

To answer a browser with the PDF:

```php
header('Content-Type: application/pdf');
echo $client->renderPdf($template, $data);
```

## Options

```php
$client = new PrimeLayoutClient(url: 'https://reports.example.com', timeout: 30);
$client->renderPdf($template, $data, params: ['year' => 2026], strict: true);
```

- `url`: your own copy of the service; ours when absent.
- `timeout`: seconds to wait for a report, 60 when absent.
- `params`: the values of the report's `@param`s.
- `strict`: fail if a reader would see problems, such as cut text.

## Errors

When there is no report, the call throws a `PrimeLayoutException`:

```php
use PrimeLayout\Client\PrimeLayoutException;

try {
    $client->renderPdf($template, $data);
} catch (PrimeLayoutException $e) {
    echo "$e->stage {$e->getMessage()}"; // template line 12: …
}
```

`stage` says what went wrong, [as in the API](https://github.com/adeploy-it/primelayout/blob/main/docs/API.md#errors),
or is `connection` when the service did not answer. There are also `status`,
`templateLine`, `issues` (what `strict` found) and `retryAfter`, the seconds to wait when you
have asked too much: our service makes 30 reports a minute for each address.
The client does not try again by itself.

The template and the data travel to the service, which does not keep them:
[privacy](https://github.com/adeploy-it/primelayout/blob/main/docs/API.md#privacy).

## License

[MIT](https://opensource.org/license/mit), in closed products too. The engine behind the service has
[a licence of its own](https://github.com/adeploy-it/primelayout/blob/main/LICENSING.md).
