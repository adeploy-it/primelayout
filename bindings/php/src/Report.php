<?php

declare(strict_types=1);

namespace PrimeLayout;

/**
 * Reports, made on this machine by the program in `engine/`. It is started
 * for each report, so PHP needs no extension, only `proc_open`.
 */
final class Report
{
    /**
     * The report as a PDF.
     *
     * @param string $template the text of a `.plyt` file
     * @param mixed $data anything `json_encode` takes
     * @param array<string, mixed> $params the values of the report's `@param`s
     * @param bool $strict throw, instead of making a report with problems a reader would see
     * @param list<string> $fonts the contents of font files, for the families
     *     the template names; one that is not here is set in Inter
     *
     * @throws ReportException
     */
    public static function renderPdf(
        string $template,
        mixed $data = [],
        array $params = [],
        bool $strict = false,
        array $fonts = [],
    ): string {
        return self::render('pdf', $template, $data, $params, $strict, $fonts);
    }

    /**
     * The report as one page of HTML that holds all of its pages. The
     * arguments are those of `renderPdf`.
     *
     * @param array<string, mixed> $params
     * @param list<string> $fonts
     *
     * @throws ReportException
     */
    public static function renderHtml(
        string $template,
        mixed $data = [],
        array $params = [],
        bool $strict = false,
        array $fonts = [],
    ): string {
        return self::render('html', $template, $data, $params, $strict, $fonts);
    }

    /**
     * @param array<string, mixed> $params
     * @param list<string> $fonts
     */
    private static function render(
        string $format,
        string $template,
        mixed $data,
        array $params,
        bool $strict,
        array $fonts,
    ): string {
        $request = json_encode([
            'template' => $template,
            // Nothing is an empty object here, not a list.
            'data' => $data === [] || $data === null ? new \stdClass() : $data,
            'params' => (object) $params,
            'strict' => $strict,
            'format' => $format,
        ], JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES);

        $message = '';
        foreach ([$request, ...$fonts] as $part) {
            $message .= pack('V', strlen($part)) . $part;
        }
        $answer = self::call($message);
        $body = substr($answer, 1);
        if ($answer[0] === 'E') {
            $error = json_decode($body, true, flags: JSON_THROW_ON_ERROR)['error'];
            throw new ReportException(
                $error['message'],
                $error['stage'],
                $error['line'] ?? null,
                $error['issues'] ?? [],
            );
        }
        return $body;
    }

    /** The bytes are described in crates/primelayout-engine/src/lib.rs. */
    private static function call(string $message): string
    {
        $null = PHP_OS_FAMILY === 'Windows' ? 'NUL' : '/dev/null';
        $program = proc_open(
            [self::program()],
            [['pipe', 'r'], ['pipe', 'w'], ['file', $null, 'w']],
            $pipes,
            options: ['bypass_shell' => true],
        );
        if ($program === false) {
            throw new ReportException('the engine does not start: is proc_open allowed here?');
        }
        // It reads everything before it writes, so neither waits for the other.
        for ($sent = 0; $sent < strlen($message); $sent += $n) {
            $n = @fwrite($pipes[0], substr($message, $sent, 1 << 20));
            if ($n === false || $n === 0) {
                break;
            }
        }
        fclose($pipes[0]);
        $answer = stream_get_contents($pipes[1]);
        fclose($pipes[1]);
        $status = proc_close($program);
        if ($status !== 0 || $answer === false || $answer === '') {
            throw new ReportException("the engine stopped halfway (exit code $status)");
        }
        return $answer;
    }

    private static function program(): string
    {
        $system = match (PHP_OS_FAMILY) {
            'Windows' => 'win',
            'Darwin' => 'osx',
            'Linux' => 'linux',
            default => PHP_OS_FAMILY,
        };
        $arch = match (strtolower(php_uname('m'))) {
            'x86_64', 'amd64' => 'x64',
            'aarch64', 'arm64' => 'arm64',
            default => php_uname('m'),
        };
        $suffix = $system === 'win' ? '.exe' : '';
        $program = dirname(__DIR__) . "/engine/$system-$arch/primelayout-render$suffix";
        if (!is_file($program)) {
            throw new ReportException("this package has no engine for $system-$arch");
        }
        // Some ways of unpacking forget that it is a program.
        if (!is_executable($program) && !@chmod($program, 0o755)) {
            throw new ReportException("$program cannot be run: make it executable");
        }
        return $program;
    }
}
