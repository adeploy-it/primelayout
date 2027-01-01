<?php

declare(strict_types=1);

use PrimeLayout\Report;
use PrimeLayout\ReportException;

[, $root, $at] = $argv;
require "$at/vendor/autoload.php";

function check(bool $holds, string $what): void
{
    if (!$holds) {
        throw new Exception("wrong: $what");
    }
}

function refused(string $stage, mixed ...$arguments): ReportException
{
    try {
        Report::renderPdf(...$arguments);
    } catch (ReportException $e) {
        check($e->stage === $stage, "$stage, not {$e->stage}");
        return $e;
    }
    throw new Exception("no error: $stage");
}

foreach (glob("$root/ui/site/examples/*.plyt") as $file) {
    $name = basename($file, '.plyt');
    $template = file_get_contents($file);
    $data = json_decode(file_get_contents(dirname($file) . "/$name.json"), true);
    file_put_contents("$at/reports/$name.pdf", Report::renderPdf($template, $data));
    file_put_contents("$at/reports/$name.html", Report::renderHtml($template, $data));
}

$first = file_get_contents("$root/examples/first.plyt");
$data = ['number' => 'è/€/😀', 'lines' => []];
check(str_starts_with(Report::renderPdf($first, $data), '%PDF-'), 'a PDF');
check(str_contains(Report::renderHtml($first, $data), 'è/€'), 'the data in the page');

$error = refused('template', "#primelayout 0.2\n\n@nonsense\n");
check($error->templateLine === 3 && str_starts_with($error->getMessage(), 'line 3: '), $error->getMessage());
refused('params', $first, $data, params: ['nobody' => 1]);
refused('fonts', $first, $data, fonts: ['text']);
check(refused('check', $first, $data, strict: true)->issues[0]['message'] !== '', 'the problems found');

$inter = file_get_contents("$root/ui/site/fonts/Inter-Regular.otf");
check(Report::renderPdf($first, $data, fonts: [$inter]) === Report::renderPdf($first, $data), 'the font given');
