// Places on the whiteboard: how large a shape is, what the eraser touches,
// and which part of the board the view shows.

import {
  EDGE,
  MAX_POINTS,
  STROKES,
  type Arrow,
  type Note,
  type Shape,
} from "./elements.ts";

export type Point = { x: number; y: number };
export type Box = { x: number; y: number; w: number; h: number };
export type Size = { width: number; height: number };

/** A note's box (§1.1). */
export const NOTE = {
  width: 200,
  left: 14,
  right: 10,
  block: 8,
  line: 20,
  font: 14,
} as const;

/** The height of a note; its text wraps as wide as the font draws it. */
export type NoteHeight = (note: Note) => number;

/** Breaks a note's text into the lines its box shows. */
export function wrapText(
  text: string,
  width: number,
  measure: (text: string) => number,
): string[] {
  return text.split("\n").flatMap((paragraph) => {
    const lines: string[] = [];
    let line = "";
    for (const word of paragraph.split(/(?<= )/)) {
      if (measure((line + word).trimEnd()) <= width) {
        line += word;
        continue;
      }
      if (line) lines.push(line.trimEnd());
      line = "";
      for (const letter of word) {
        if (line && measure((line + letter).trimEnd()) > width) {
          lines.push(line);
          line = "";
        }
        line += letter;
      }
    }
    return [...lines, line.trimEnd()];
  });
}

export const noteHeightOf = (lines: number) =>
  2 * NOTE.block + Math.max(1, lines) * NOTE.line;

/** The ends of an arrow's two head lines. */
export function arrowHead({
  data: { x, y, x2, y2, size },
}: Arrow): [Point, Point] {
  const length = 10 + 2 * STROKES[size];
  const back = Math.atan2(y - y2, x - x2);
  const end = (turn: number) => ({
    x: x2 + length * Math.cos(back + turn),
    y: y2 + length * Math.sin(back + turn),
  });
  return [end(Math.PI / 6), end(-Math.PI / 6)];
}

type Line = readonly [Point, Point];

function edgesOf({ x, y, w, h }: Box): Line[] {
  const a = { x, y };
  const b = { x: x + w, y };
  const c = { x: x + w, y: y + h };
  const d = { x, y: y + h };
  return [
    [a, b],
    [b, c],
    [c, d],
    [d, a],
  ];
}

/** The lines a shape is drawn with; a note has none. */
function linesOf(shape: Exclude<Shape, Note>): Line[] {
  switch (shape.kind) {
    case "pen": {
      const { points } = shape.data;
      const at = (index: number) => ({
        x: points[index]!,
        y: points[index + 1]!,
      });
      if (points.length === 2) return [[at(0), at(0)]];
      const lines: Line[] = [];
      for (let i = 2; i < points.length; i += 2) lines.push([at(i - 2), at(i)]);
      return lines;
    }
    case "rect":
      return edgesOf(shape.data);
    case "arrow": {
      const { x, y, x2, y2 } = shape.data;
      const tip = { x: x2, y: y2 };
      const [left, right] = arrowHead(shape);
      return [
        [{ x, y }, tip],
        [left, tip],
        [right, tip],
      ];
    }
  }
}

/** The box around what is drawn of a shape. */
export function boundsOf(shape: Shape, noteHeight: NoteHeight): Box {
  if (shape.kind === "note")
    return {
      x: shape.data.x,
      y: shape.data.y,
      w: NOTE.width,
      h: noteHeight(shape),
    };
  let [left, top, right, bottom] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const line of linesOf(shape))
    for (const { x, y } of line) {
      left = Math.min(left, x);
      right = Math.max(right, x);
      top = Math.min(top, y);
      bottom = Math.max(bottom, y);
    }
  const half = STROKES[shape.data.size] / 2;
  return {
    x: left - half,
    y: top - half,
    w: right - left + 2 * half,
    h: bottom - top + 2 * half,
  };
}

export function boxAround(boxes: readonly Box[]): Box | null {
  if (boxes.length === 0) return null;
  let [left, top, right, bottom] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const box of boxes) {
    left = Math.min(left, box.x);
    top = Math.min(top, box.y);
    right = Math.max(right, box.x + box.w);
    bottom = Math.max(bottom, box.y + box.h);
  }
  return { x: left, y: top, w: right - left, h: bottom - top };
}

export const boxesMeet = (a: Box, b: Box): boolean =>
  a.x <= b.x + b.w && b.x <= a.x + a.w && a.y <= b.y + b.h && b.y <= a.y + a.h;

export const holds = (box: Box, at: Point): boolean =>
  boxesMeet(box, { ...at, w: 0, h: 0 });

function toLine(at: Point, [a, b]: Line): number {
  const [dx, dy] = [b.x - a.x, b.y - a.y];
  const length = dx * dx + dy * dy;
  const along =
    length === 0
      ? 0
      : clamp(((at.x - a.x) * dx + (at.y - a.y) * dy) / length, 0, 1);
  return Math.hypot(at.x - a.x - along * dx, at.y - a.y - along * dy);
}

const side = (a: Point, b: Point, at: Point) =>
  Math.sign((b.x - a.x) * (at.y - a.y) - (b.y - a.y) * (at.x - a.x));

function between(one: Line, other: Line): number {
  const [a, b] = one;
  const [c, d] = other;
  if (side(a, b, c) * side(a, b, d) < 0 && side(c, d, a) * side(c, d, b) < 0)
    return 0;
  return Math.min(
    toLine(a, other),
    toLine(b, other),
    toLine(c, one),
    toLine(d, one),
  );
}

/** Whether the eraser, `radius` wide to every side, touches what is drawn of
 * a shape in `box` (`boundsOf`) on its way from `from` to `to`. */
export function touches(
  shape: Shape,
  box: Box,
  from: Point,
  to: Point,
  radius: number,
): boolean {
  const way = {
    x: Math.min(from.x, to.x) - radius,
    y: Math.min(from.y, to.y) - radius,
    w: Math.abs(to.x - from.x) + 2 * radius,
    h: Math.abs(to.y - from.y) + 2 * radius,
  };
  if (!boxesMeet(way, box)) return false;
  if (shape.kind === "note") {
    if (holds(box, from) || holds(box, to)) return true;
    return edgesOf(box).some((line) => between(line, [from, to]) <= radius);
  }
  const reach = radius + STROKES[shape.data.size] / 2;
  return linesOf(shape).some((line) => between(line, [from, to]) <= reach);
}

/** A stroke as the elements it is kept in: each goes on from the last point
 * of the one before. */
export function splitStroke(points: readonly number[]): number[][] {
  const parts: number[][] = [];
  const most = 2 * MAX_POINTS;
  let from = 0;
  do {
    parts.push(points.slice(from, from + most));
    from += most - 2;
  } while (from + 2 < points.length);
  return parts;
}

export const clamp = (value: number, min: number, max: number) =>
  Math.min(max, Math.max(min, value));

/** A place as the server takes it. */
export const onBoard = ({ x, y }: Point): Point => ({
  x: clamp(Math.round(x), -EDGE, EDGE),
  y: clamp(Math.round(y), -EDGE, EDGE),
});

/** A note moved, as far as the board goes. */
export const moved = ({ kind, data }: Note, by: Point): Note => ({
  kind,
  data: { ...data, ...onBoard({ x: data.x + by.x, y: data.y + by.y }) },
});

/** `x`, `y`: the board's place in the view's top left corner. */
export type View = { x: number; y: number; scale: number };

export const MIN_SCALE = 0.25;
export const MAX_SCALE = 4;
const SCALE_STEP = 0.25;
/** What "show all" leaves free around everything, in CSS px. */
const MARGIN = 48;

export const toBoard = (view: View, at: Point): Point => ({
  x: view.x + at.x / view.scale,
  y: view.y + at.y / view.scale,
});

export const toView = (view: View, at: Point): Point => ({
  x: (at.x - view.x) * view.scale,
  y: (at.y - view.y) * view.scale,
});

/** Zooms and brings the place of the board that was at `from` to `to`, both
 * in the view: the same for the wheel, two for a pinch or a drag. */
export function zoomTo(
  view: View,
  scale: number,
  from: Point,
  to: Point = from,
): View {
  const place = toBoard(view, from);
  const next = clamp(scale, MIN_SCALE, MAX_SCALE);
  return {
    x: clamp(place.x - to.x / next, -EDGE, EDGE),
    y: clamp(place.y - to.y / next, -EDGE, EDGE),
    scale: next,
  };
}

export const panBy = (view: View, dx: number, dy: number): View =>
  zoomTo(view, view.scale, { x: 0, y: 0 }, { x: dx, y: dy });

/** The next quarter over (`1`) or under (`-1`) the scale. */
export function scaleStep(scale: number, way: 1 | -1): number {
  const steps = scale / SCALE_STEP;
  const next =
    way === 1 ? Math.floor(steps + 1e-6) + 1 : Math.ceil(steps - 1e-6) - 1;
  return clamp(next * SCALE_STEP, MIN_SCALE, MAX_SCALE);
}

/** The view with everything in it, at most at 100 %; an empty board with
 * 0, 0 in its middle. */
export function showAll(everything: Box | null, size: Size): View {
  const { x, y, w, h } = everything ?? { x: 0, y: 0, w: 0, h: 0 };
  const scale = clamp(
    Math.min(
      (size.width - 2 * MARGIN) / Math.max(1, w),
      (size.height - 2 * MARGIN) / Math.max(1, h),
    ),
    MIN_SCALE,
    1,
  );
  return {
    x: x + w / 2 - size.width / scale / 2,
    y: y + h / 2 - size.height / scale / 2,
    scale,
  };
}

/** The view moved just as far that `box` is in it. */
export function reveal(view: View, box: Box, size: Size): View {
  const shift = (from: number, length: number, start: number, room: number) =>
    from < start
      ? from
      : from + length > start + room
        ? Math.min(from, from + length - room)
        : start;
  return {
    ...view,
    x: shift(box.x, box.w, view.x, size.width / view.scale),
    y: shift(box.y, box.h, view.y, size.height / view.scale),
  };
}
