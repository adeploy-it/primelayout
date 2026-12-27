// The template as `crates/primelayout-design/src/model.rs` writes it.

export type BandKind =
  | 'report-header' | 'page-header' | 'group-header' | 'detail' | 'group-footer' | 'report-footer' | 'page-footer';
export type Align = 'left' | 'center' | 'right';
export type FaceStyle = 'regular' | 'bold' | 'italic' | 'bold-italic';

/** `text`, `row`, `rule` and `space` flow; the others are placed. */
export type ItemKind = 'text' | 'row' | 'rule' | 'space' | 'box' | 'line' | 'rect' | 'image' | 'barcode' | 'chart' | 'crosstab'
  | 'subreport';
export type Symbology = 'code128' | 'code39' | 'ean13' | 'ean8' | 'qr';

export type ChartKind = 'column' | 'bar' | 'line' | 'area' | 'pie' | 'donut';

/** What a chart measures: `sum(row.amount) | money`, and what to call it. */
export interface Measure {
  of: string;
  name: string;
  /** In a crosstab: print it as a percentage of this total. */
  share?: 'row' | 'column' | 'all' | null;
  comments: string[];
}

/** What makes the rows of a crosstab, or its columns, at one level. */
export interface Axis {
  by: string;
  /** What puts them in order, instead of `by`: `sum(row.amount)`. */
  orderBy: string | null;
  order: 'asc' | 'desc' | 'unsorted';
  first: string | null;
  /** An expression, as `total` is: what to call those past `first`, put together. */
  others: string | null;
  /** What to call the line that totals them all, or `null` for none. */
  total: string | null;
  name: string;
  comments: string[];
}

export interface Cell {
  w: number;
  style: string | null;
  align: Align | null;
  content: string;
  comments: string[];
}

/** One interface for every kind: panels edit several objects at once. */
export interface Item {
  kind: ItemKind;
  when: string | null;
  comments: string[];
  x?: number;
  y?: number;
  w?: number;
  h?: number;
  x2?: number;
  y2?: number;
  style?: string | null;
  font?: string | null;
  size?: number | null;
  color?: string | null;
  fill?: string | null;
  align?: Align | null;
  valign?: 'top' | 'middle' | 'bottom';
  stroke?: number;
  grow?: boolean;
  content?: string;
  /** The `@image` shown, unless `content` brings the picture. */
  src?: string | null;
  /** Fill the box, whatever the proportions; of a crosstab, across. */
  stretch?: boolean;
  /** An expression: what the picture shows, for who cannot see it. */
  alt?: string | null;
  type?: Symbology | ChartKind;
  /** Whether the value is written under the bars. */
  caption?: boolean;
  header?: boolean;
  cells?: Cell[];
  /** Of a chart: the records it is of, or `null` for those of its section. */
  source?: string | null;
  /** What makes a column, a point or a slice. */
  by?: string;
  series?: string | null;
  values?: Measure[];
  order?: 'asc' | 'desc' | null;
  first?: string | null;
  /** An expression: what to call those past `first`, put together. */
  others?: string | null;
  stacked?: boolean;
  percent?: boolean;
  labels?: boolean;
  legend?: 'none' | 'top' | 'right' | 'bottom' | null;
  colors?: string[];
  /** Of a crosstab, outermost first. */
  rows?: Axis[];
  columns?: Axis[];
  /** The least a column of values is wide. */
  cell?: number | null;
  /** The styles of its headers and totals. */
  head?: string | null;
  totals?: string | null;
  grid?: 'none' | 'rows' | 'all';
  /** Of a subreport: which one, the document it sees (`null` for the report's), and its parameters. */
  report?: string;
  data?: string | null;
  params?: Given[];
  headFill?: string | null;
  totalFill?: string | null;
}

export interface Band {
  kind: BandKind;
  /** The group a group section is for. */
  group: string | null;
  source: string | null;
  over: string | null;
  /** `null` for a flowing section. */
  h: number | null;
  fill: string | null;
  when: string | null;
  comments: string[];
  items: Item[];
}

/** What a parameter of a subreport comes to where it prints. */
export interface Given {
  name: string;
  of: string;
  comments: string[];
}

/** A report to have inside the others, with the template's fonts, styles and images. */
export interface Report {
  name: string;
  params: Param[];
  data: DataSet[];
  bands: Band[];
  comments: string[];
}

/** A value the report asks for when it is run. */
export interface Param {
  name: string;
  type: 'text' | 'number' | 'date' | 'yesno';
  label: string | null;
  default: string | null;
  comments: string[];
}

export interface Group {
  name: string;
  by: string;
  order: 'asc' | 'desc' | 'unsorted';
  /** What the groups go by, instead of their key: `sum(row.amount)`. */
  orderBy: string | null;
  /** How many to keep: a number, or an expression. */
  first: string | null;
  together: boolean;
  repeat: boolean;
  newPage: boolean;
}

export interface SortKey {
  by: string;
  desc: boolean;
}

/** A list of the data, filtered, sorted and grouped. */
export interface DataSet {
  name: string;
  source: string;
  where: string | null;
  groups: Group[];
  sort: SortKey[];
  comments: string[];
}

/** A picture kept in the template, in base64. */
export interface Image {
  name: string;
  data: string;
  comments: string[];
}

export interface Font {
  id: string;
  families: string[];
  style: FaceStyle;
  file: string | null;
  comments: string[];
}

export interface Style {
  name: string;
  font: string;
  size: number;
  color: string;
  leading: number;
  align: Align;
  role: string;
  comments: string[];
}

export interface Page {
  w: number;
  h: number;
  keyword: string | null;
  top: number;
  right: number;
  bottom: number;
  left: number;
  comments: string[];
}

export interface Model {
  version: string;
  leading: string[];
  meta: [string, string][];
  metaComments: string[];
  fonts: Font[];
  styles: Style[];
  page: Page;
  params: Param[];
  data: DataSet[];
  images: Image[];
  reports: Report[];
  bands: Band[];
  trailing: string[];
  /** On a subreport being worked on (`ops.enter`): its name, and the bands around it. */
  inside?: string;
  outer?: Band[];
}

/** An item by position: band, then item. */
export interface Ref {
  b: number;
  i: number;
}

export interface Field {
  path: string;
  label: string;
  type: 'text' | 'number' | 'date' | 'bool' | 'image';
  /** Whether a number has decimals somewhere, and so reads as an amount. */
  decimals: boolean;
  /** The list whose rows carry it, or `null` for a field of the document. */
  list: string | null;
}
