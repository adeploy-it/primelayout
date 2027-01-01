<?php

declare(strict_types=1);

namespace PrimeLayout;

/** The report cannot be made as it is. */
final class ReportException extends \RuntimeException
{
    /**
     * @param string $stage where: `request`, `template`, `params`, `fonts`,
     *     `layout`, `draw`, `check` or `internal`
     * @param ?int $templateLine the line of the template, when the problem is on one
     * @param list<array{page: ?int, message: string}> $issues with `strict`, the problems found
     */
    public function __construct(
        string $message,
        public readonly string $stage = 'internal',
        public readonly ?int $templateLine = null,
        public readonly array $issues = [],
    ) {
        parent::__construct($templateLine === null ? $message : "line $templateLine: $message");
    }
}
