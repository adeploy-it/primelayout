<?php

declare(strict_types=1);

namespace PrimeLayout\Client;

/** Why there is no report. */
final class PrimeLayoutException extends \RuntimeException
{
    /**
     * @param string $stage What went wrong: `template`, `params`, `layout`, `limits` and so on,
     *     as in the API's guide, or `connection` when the service did not answer.
     * @param ?int $status The HTTP status, if there was an answer.
     * @param ?int $templateLine The line of the template, when the problem is on one.
     * @param list<array{page: ?int, message: string}> $issues What `strict` found.
     * @param ?int $retryAfter Seconds to wait before trying again, when the service says so.
     */
    public function __construct(
        public readonly string $stage,
        string $message,
        public readonly ?int $status = null,
        public readonly ?int $templateLine = null,
        public readonly array $issues = [],
        public readonly ?int $retryAfter = null,
    ) {
        parent::__construct($message);
    }
}
