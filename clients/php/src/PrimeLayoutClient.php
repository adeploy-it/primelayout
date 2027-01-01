<?php

declare(strict_types=1);

namespace PrimeLayout\Client;

/** Makes reports through the PrimeLayout API. */
final class PrimeLayoutClient
{
    public const VERSION = '0.1.0';

    private readonly string $address;

    /**
     * @param string $url The address of the service, when it is one of your own.
     * @param float $timeout Seconds to wait for a report.
     */
    public function __construct(
        string $url = 'https://api.primelayout.adeploy.it',
        private readonly float $timeout = 60,
    ) {
        $this->address = rtrim($url, '/') . '/v1/render';
    }

    /**
     * The report as a PDF.
     *
     * @param string $template The text of a `.plyt` file.
     * @param mixed $data The data, anything `json_encode` takes.
     * @param array<string, mixed> $params The values of the report's `@param`s, by name.
     * @param bool $strict Fail when the report has problems a reader would see, such as cut text.
     *
     * @throws PrimeLayoutException
     * @throws \JsonException when the data cannot be JSON
     */
    public function renderPdf(string $template, mixed $data = [], array $params = [], bool $strict = false): string
    {
        return $this->render('pdf', 'application/pdf', $template, $data, $params, $strict);
    }

    /**
     * The same report as a web page, whole in one text.
     *
     * @param array<string, mixed> $params
     *
     * @throws PrimeLayoutException
     * @throws \JsonException when the data cannot be JSON
     */
    public function renderHtml(string $template, mixed $data = [], array $params = [], bool $strict = false): string
    {
        return $this->render('html', 'text/html', $template, $data, $params, $strict);
    }

    /** @param array<string, mixed> $params */
    private function render(
        string $format,
        string $type,
        string $template,
        mixed $data,
        array $params,
        bool $strict,
    ): string {
        // An empty array would become a list.
        $request = ['template' => $template, 'data' => $data === [] ? new \stdClass() : $data, 'format' => $format];
        if ($params !== []) {
            $request['params'] = $params;
        }
        if ($strict) {
            $request['strict'] = true;
        }

        $retryAfter = null;
        $curl = curl_init($this->address);
        curl_setopt_array($curl, [
            CURLOPT_POSTFIELDS => json_encode($request, JSON_THROW_ON_ERROR),
            CURLOPT_HTTPHEADER => ['Content-Type: application/json', 'Expect:'],
            CURLOPT_USERAGENT => 'primelayout-client-php/' . self::VERSION,
            CURLOPT_RETURNTRANSFER => true,
            CURLOPT_TIMEOUT_MS => (int) ($this->timeout * 1000),
            CURLOPT_NOSIGNAL => true,
            CURLOPT_HEADERFUNCTION => static function ($curl, string $header) use (&$retryAfter): int {
                if (preg_match('/^retry-after:\s*(\d+)\s*$/i', $header, $found) === 1) {
                    $retryAfter = (int) $found[1];
                }
                return strlen($header);
            },
        ]);
        $body = curl_exec($curl);
        if (!is_string($body)) {
            throw new PrimeLayoutException('connection', "no answer from $this->address: " . curl_error($curl));
        }
        $status = curl_getinfo($curl, CURLINFO_RESPONSE_CODE);
        if ($status === 200 && str_starts_with((string) curl_getinfo($curl, CURLINFO_CONTENT_TYPE), $type)) {
            return $body;
        }
        throw self::refusal($status, $body, $retryAfter);
    }

    private static function refusal(int $status, string $body, ?int $retryAfter): PrimeLayoutException
    {
        $answer = json_decode($body, true);
        $error = is_array($answer) ? $answer['error'] ?? null : null;
        if (!is_array($error) || !is_string($error['stage'] ?? null) || !is_string($error['message'] ?? null)) {
            // Not the service's: a proxy's page, or another site.
            $error = ['stage' => 'connection', 'message' => "unexpected answer, with status $status"];
        }
        $line = $error['line'] ?? null;
        return new PrimeLayoutException(
            $error['stage'],
            $line === null ? $error['message'] : "line $line: {$error['message']}",
            $status,
            $line,
            $error['issues'] ?? [],
            $retryAfter,
        );
    }
}
