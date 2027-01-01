export interface ReportOptions {
  /** The values of the report's `@param`s, by name. */
  params?: Record<string, unknown>;
  /** Throw, instead of making a report with problems a reader would see. */
  strict?: boolean;
  /**
   * Font files (.ttf, .otf), for the families the template names. A family
   * that is not here is set in Inter.
   */
  fonts?: (ArrayBuffer | ArrayBufferView)[];
}

export interface Issue {
  /** Its page; `null` when it is of the whole report. */
  page: number | null;
  message: string;
}

/** The report cannot be made as it is. */
export class ReportError extends Error {
  /** Where: `request`, `template`, `params`, `fonts`, `layout`, `draw`, `check` or `internal`. */
  readonly stage: string;
  /** The line of the template, when the problem is on one. */
  readonly line?: number;
  /** With `strict`, the problems found. */
  readonly issues: Issue[];
}

/** `template` is the text of a `.plyt` file; `data`, anything `JSON.stringify` takes. */
export function renderPdf(template: string, data?: unknown, options?: ReportOptions): Promise<Uint8Array<ArrayBuffer>>;

/** One page of HTML that holds every page of the report. */
export function renderHtml(template: string, data?: unknown, options?: ReportOptions): Promise<string>;

/**
 * Get the engine ready before the first report, which otherwise does it.
 * `source` is the package's `primelayout.wasm`, where it cannot be found by
 * itself: its bytes, its `Response`, or the compiled module.
 */
export function load(
  source: BufferSource | Response | WebAssembly.Module | Promise<BufferSource | Response | WebAssembly.Module>,
): Promise<void>;
