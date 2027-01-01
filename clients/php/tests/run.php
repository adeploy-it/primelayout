<?php

declare(strict_types=1);

// The tests, without a framework: `clients/test.sh php` runs them.

use PrimeLayout\Client\PrimeLayoutClient;
use PrimeLayout\Client\PrimeLayoutException;

error_reporting(E_ALL);
set_error_handler(static function (int $level, string $message, string $file, int $line): never {
    throw new ErrorException($message, 0, $level, $file, $line);
});
spl_autoload_register(static function (string $class): void {
    require __DIR__ . '/../src/' . substr($class, strlen('PrimeLayout\\Client\\')) . '.php';
});

$api = (string) getenv('PRIMELAYOUT_TEST_API');
$stub = (string) getenv('PRIMELAYOUT_TEST_STUB');
$template = (string) file_get_contents(__DIR__ . '/../../../examples/first.plyt');
$data = ['number' => '7/2026', 'lines' => [['desc' => 'Perché no', 'qty' => 2, 'amount' => 80]]];

function same(mixed $expected, mixed $found): void
{
    if ($expected !== $found) {
        throw new Exception('expected ' . var_export($expected, true) . ', found ' . var_export($found, true));
    }
}

function failure(callable $call): PrimeLayoutException
{
    try {
        $call();
    } catch (PrimeLayoutException $e) {
        return $e;
    }
    throw new Exception('it went well');
}

$echo = static fn (mixed ...$more): array => json_decode(
    (new PrimeLayoutClient(url: "$stub/echo"))->renderHtml('T', ...$more),
    true,
);
$fails = static fn (string $case): PrimeLayoutException => failure(
    static fn () => (new PrimeLayoutClient(url: "$stub/$case"))->renderPdf('T'),
);

$tests = [
    'a PDF from the real API' => static function () use ($api, $template, $data): void {
        same('%PDF-', substr((new PrimeLayoutClient(url: $api))->renderPdf($template, $data), 0, 5));
    },
    'HTML from the real API, accents and all' => static function () use ($api, $template, $data): void {
        $html = (new PrimeLayoutClient(url: "$api/"))->renderHtml($template, $data);
        same(0, stripos($html, '<!doctype html>'));
        same(true, str_contains($html, 'Perché no'));
    },
    'a mistake in the template comes with its line' => static function () use ($api, $template, $data): void {
        $broken = str_replace('size: 18pt', 'size: huge', $template);
        $e = failure(static fn () => (new PrimeLayoutClient(url: $api))->renderPdf($broken, $data));
        same([422, 'template', 13], [$e->status, $e->stage, $e->templateLine]);
        same(1, preg_match('/^line 13: ./', $e->getMessage()));
    },
    'strict lists what a reader would see broken' => static function () use ($api, $template, $data): void {
        $client = new PrimeLayoutClient(url: $api);
        $e = failure(static fn () => $client->renderPdf($template, ['number' => '漢'] + $data, strict: true));
        same(['check', null], [$e->stage, $e->issues[0]['page']]);
        same(true, str_contains($e->issues[0]['message'], 'no glyph'));
    },
    'everything asked for is sent' => static function () use ($echo, $stub): void {
        $sent = $echo(data: ['a' => 1], params: ['year' => 2026], strict: true)['body'];
        ksort($sent);
        same(['data' => ['a' => 1], 'format' => 'html', 'params' => ['year' => 2026], 'strict' => true, 'template' => 'T'], $sent);
        $pdf = json_decode((new PrimeLayoutClient(url: "$stub/echo"))->renderPdf('T', ['a' => 1]), true)['body'];
        ksort($pdf);
        same(['data' => ['a' => 1], 'format' => 'pdf', 'template' => 'T'], $pdf);
    },
    'no data is an object, not a list' => static function () use ($stub): void {
        $sent = (new PrimeLayoutClient(url: "$stub/echo"))->renderHtml('T', []);
        same(true, str_contains($sent, '"data": {}'));
    },
    'it says who it is' => static function () use ($echo): void {
        same('primelayout-client-php/' . PrimeLayoutClient::VERSION, $echo()['headers']['user-agent']);
    },
    'errors carry what the service says' => static function () use ($fails): void {
        $e = $fails('busy');
        same([429, 'limits', 'slow down', 7], [$e->status, $e->stage, $e->getMessage(), $e->retryAfter]);
    },
    'an answer that is not from the service is an error too' => static function () use ($fails): void {
        foreach (['gateway' => 502, 'website' => 200, 'redirect' => 302] as $case => $status) {
            $e = $fails($case);
            same([$status, 'connection'], [$e->status, $e->stage]);
        }
    },
    'no answer: nobody there, or too slow' => static function () use ($stub): void {
        $e = failure(static fn () => (new PrimeLayoutClient(url: 'http://127.0.0.1:1'))->renderPdf('T'));
        same([null, 'connection'], [$e->status, $e->stage]);
        $e = failure(static fn () => (new PrimeLayoutClient(url: "$stub/slow", timeout: 0.2))->renderPdf('T'));
        same([null, 'connection'], [$e->status, $e->stage]);
    },
];

$failed = 0;
foreach ($tests as $name => $test) {
    try {
        $test();
        echo "ok    $name\n";
    } catch (Throwable $e) {
        $failed++;
        echo "FAIL  $name\n      " . $e::class . ": {$e->getMessage()}\n";
    }
}
echo count($tests) - $failed . ' of ' . count($tests) . " passed\n";
exit($failed === 0 ? 0 : 1);
