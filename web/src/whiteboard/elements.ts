// What stands on a server's whiteboard (GEL-284, docs/native/ui-whiteboard.md
// §1), and the check of it where the server's answers and frames come in.

import { count, filled, record, text, type Fields } from "../api/shapes.ts";

export const COLORS = [
  "text",
  "accent",
  "red",
  "amber",
  "green",
  "blue",
  "violet",
] as const;
export type BoardColor = (typeof COLORS)[number];

/** The strokes, in board units. */
export const STROKES = { s: 2, m: 5, l: 12 } as const;
export type StrokeSize = keyof typeof STROKES;
export const SIZES = ["s", "m", "l"] as const satisfies readonly StrokeSize[];

/** No coordinate is further from 0. */
export const EDGE = 100_000;
/** The most points of one `pen`. */
export const MAX_POINTS = 1000;
/** The most characters of a note. */
export const MAX_TEXT = 500;

export type Pen = {
  kind: "pen";
  data: {
    color: BoardColor;
    size: StrokeSize;
    /** `x0, y0, x1, y1, …` */
    points: readonly number[];
  };
};
export type Note = {
  kind: "note";
  data: { color: BoardColor; x: number; y: number; text: string };
};
export type Rect = {
  kind: "rect";
  data: {
    color: BoardColor;
    size: StrokeSize;
    x: number;
    y: number;
    w: number;
    h: number;
  };
};
export type Arrow = {
  kind: "arrow";
  data: {
    color: BoardColor;
    size: StrokeSize;
    x: number;
    y: number;
    x2: number;
    y2: number;
  };
};
export type Shape = Pen | Note | Rect | Arrow;

export type BoardElement = {
  id: string;
  author_id: string;
  z: number;
  revision: number;
  /** `null`: a kind or value this client does not know. It is not drawn, but
   * takes its place on the board. */
  shape: Shape | null;
};

const place = (value: unknown): value is number =>
  Number.isInteger(value) && Math.abs(value as number) <= EDGE;
const color = (value: unknown): value is BoardColor =>
  (COLORS as readonly unknown[]).includes(value);
const size = (value: unknown): value is StrokeSize =>
  (SIZES as readonly unknown[]).includes(value);

export function parseShape(kind: unknown, data: unknown): Shape | null {
  if (!record(data) || !color(data.color)) return null;
  if (kind === "note") {
    const { x, y, text: words } = data;
    return place(x) && place(y) && filled(words)
      ? { kind, data: { color: data.color, x, y, text: words } }
      : null;
  }
  if (!size(data.size)) return null;
  const look = { color: data.color, size: data.size };
  if (kind === "pen") {
    const { points } = data;
    return Array.isArray(points) &&
      points.length >= 2 &&
      points.length % 2 === 0 &&
      points.every(place)
      ? { kind, data: { ...look, points } }
      : null;
  }
  if (kind === "rect") {
    const { x, y, w, h } = data;
    return place(x) && place(y) && count(w) && count(h) && w >= 1 && h >= 1
      ? { kind, data: { ...look, x, y, w, h } }
      : null;
  }
  if (kind === "arrow") {
    const { x, y, x2, y2 } = data;
    return place(x) && place(y) && place(x2) && place(y2)
      ? { kind, data: { ...look, x, y, x2, y2 } }
      : null;
  }
  return null;
}

/** `null` for what is no element at all. */
export function parseElement(value: unknown): BoardElement | null {
  if (
    !record(value) ||
    !filled(value.id) ||
    !text(value.author_id) ||
    !count(value.z) ||
    !count(value.revision)
  )
    return null;
  return {
    id: value.id,
    author_id: value.author_id,
    z: value.z,
    revision: value.revision,
    shape: parseShape(value.kind, value.data),
  };
}

/** One answer of `GET /servers/{id}/whiteboard?since=`. */
export type BoardPage = {
  revision: number;
  floor: number;
  more: boolean;
  limit: number;
  elements: BoardElement[];
  removed: { id: string; revision: number }[];
};

export function parsePage(value: unknown): BoardPage | null {
  if (
    !record(value) ||
    !count(value.revision) ||
    !count(value.floor) ||
    !count(value.limit) ||
    !Array.isArray(value.elements) ||
    !Array.isArray(value.removed)
  )
    return null;
  return {
    revision: value.revision,
    floor: value.floor,
    more: value.more === true,
    limit: value.limit,
    elements: value.elements
      .map(parseElement)
      .filter((element) => element !== null),
    removed: value.removed.filter(
      (row): row is { id: string; revision: number } =>
        record(row) && filled(row.id) && count(row.revision),
    ),
  };
}

/** What a `wb` frame says of the board: that it is open, or its change `n`. */
export type BoardNews =
  | { n: number; on: true }
  | { n: number; set: BoardElement }
  | { n: number; del: string }
  | { n: number; reset: true };

export function parseNews(frame: Fields): BoardNews | null {
  const { n } = frame;
  if (!count(n)) return null;
  if (frame.on === true) return { n, on: true };
  if (frame.reset === true) return { n, reset: true };
  if (filled(frame.del)) return { n, del: frame.del };
  const set = parseElement(frame.set);
  return set && { n, set };
}

/** A note's text as the server takes it: no control characters but line
 * breaks, nothing around it, at most `MAX_TEXT` characters. */
export function noteText(typed: string): string {
  const plain = typed
    .replace(/\r\n?/g, "\n")
    .replace(/\t/g, " ")
    .replace(/[^\P{Cc}\n]/gu, "");
  return [...plain.trim()].slice(0, MAX_TEXT).join("").trimEnd();
}
