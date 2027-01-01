const SERVICE = 'https://api.primelayout.adeploy.it';
const VERSION = '0.1.0';

export interface ClientOptions {
  /** The address of the service, when it is one of your own. */
  url?: string | undefined;
  /** Seconds to wait for a report; 60 when absent. */
  timeout?: number | undefined;
}

export interface RenderOptions {
  /** The values of the report's `@param`s, by name. */
  params?: Record<string, unknown> | undefined;
  /** Fail when the report has problems a reader would see, such as cut text. */
  strict?: boolean | undefined;
  /** To give up early: the call then fails with the signal's own reason. */
  signal?: AbortSignal | undefined;
}

/** A problem that `strict` found in the finished report. */
export interface Issue {
  /** The page it is on; `null` when it is not about one. */
  page: number | null;
  message: string;
}

interface Details {
  status?: number | undefined;
  line?: number | undefined;
  issues?: Issue[] | undefined;
  retryAfter?: number | undefined;
  cause?: unknown;
}

/** Why there is no report. */
export class PrimeLayoutError extends Error {
  override readonly name = 'PrimeLayoutError';
  /**
   * What went wrong: `template`, `params`, `layout`, `limits` and so on, as
   * in the API's guide, or `connection` when the service did not answer.
   */
  readonly stage: string;
  /** The HTTP status, if there was an answer. */
  readonly status: number | undefined;
  /** The line of the template, when the problem is on one. */
  readonly line: number | undefined;
  /** What `strict` found. */
  readonly issues: Issue[];
  /** Seconds to wait before trying again, when the service says so. */
  readonly retryAfter: number | undefined;

  constructor(stage: string, message: string, details: Details = {}) {
    super(message, 'cause' in details ? { cause: details.cause } : {});
    this.stage = stage;
    this.status = details.status;
    this.line = details.line;
    this.issues = details.issues ?? [];
    this.retryAfter = details.retryAfter;
  }
}

/** Makes reports through the PrimeLayout API. */
export class PrimeLayoutClient {
  readonly #address: string;
  readonly #headers: Record<string, string>;
  readonly #timeout: number;

  constructor(options: ClientOptions = {}) {
    this.#address = `${(options.url ?? SERVICE).replace(/\/+$/, '')}/v1/render`;
    this.#timeout = options.timeout ?? 60;
    this.#headers = { 'Content-Type': 'application/json' };
    // A browser says who it is by itself, and would ask the service for
    // permission to say anything else.
    if (!('document' in globalThis || 'WorkerGlobalScope' in globalThis)) {
      this.#headers['User-Agent'] = `primelayout-client-js/${VERSION}`;
    }
  }

  /**
   * The report as a PDF.
   *
   * @param template the text of a `.plyt` file
   * @param data the data, anything `JSON.stringify` takes
   * @throws {PrimeLayoutError}
   */
  renderPdf(template: string, data?: unknown, options: RenderOptions = {}): Promise<Uint8Array<ArrayBuffer>> {
    return this.#render('pdf', 'application/pdf', template, data, options);
  }

  /** The same report as a web page, whole in one text. */
  async renderHtml(template: string, data?: unknown, options: RenderOptions = {}): Promise<string> {
    return new TextDecoder().decode(await this.#render('html', 'text/html', template, data, options));
  }

  async #render(
    format: string,
    type: string,
    template: string,
    data: unknown,
    { params, strict, signal }: RenderOptions,
  ): Promise<Uint8Array<ArrayBuffer>> {
    const body = JSON.stringify({ template, data, params, format, strict });
    const late = AbortSignal.timeout(this.#timeout * 1000);
    let answer: Response;
    let bytes: Uint8Array<ArrayBuffer>;
    try {
      answer = await fetch(this.#address, {
        method: 'POST',
        headers: this.#headers,
        body,
        signal: signal ? AbortSignal.any([signal, late]) : late,
      });
      bytes = new Uint8Array(await answer.arrayBuffer());
    } catch (cause) {
      signal?.throwIfAborted();
      const message = late.aborted
        ? `no report after ${this.#timeout} seconds`
        : `cannot reach ${this.#address}`;
      throw new PrimeLayoutError('connection', message, { cause });
    }
    if (answer.ok && answer.headers.get('Content-Type')?.startsWith(type)) return bytes;
    throw refusal(answer, new TextDecoder().decode(bytes));
  }
}

function refusal(answer: Response, text: string): PrimeLayoutError {
  const { status } = answer;
  const wait = Number.parseInt(answer.headers.get('Retry-After') ?? '', 10);
  const retryAfter = Number.isNaN(wait) ? undefined : wait;
  try {
    const { stage, message, line, issues } = JSON.parse(text).error;
    if (typeof stage === 'string' && typeof message === 'string') {
      return new PrimeLayoutError(stage, line ? `line ${line}: ${message}` : message, { status, line, issues, retryAfter });
    }
  } catch {
    // Not the service's: a proxy's page, or another site.
  }
  return new PrimeLayoutError('connection', `unexpected answer, with status ${status}`, { status, retryAfter });
}
