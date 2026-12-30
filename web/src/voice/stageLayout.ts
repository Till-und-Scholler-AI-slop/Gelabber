// Where everything of a room is on its stage. Everyone has one place: a
// circle, or in its stead their camera. Without a picture in front the
// places share the stage; with one (a Live, a camera made large, the
// whiteboard) that takes the most of it, other Lives stand beside it and the
// places in a row under it. What does not fit goes on below: the stage then
// is higher than its window and scrolls.

import { fitGrid, type Rect } from "./stage.ts";

export type PlaceKind = "person" | "picture";

/** The space between two places. */
export const STAGE_GAP = 12;
const WIDE = 16 / 9;
/** A circle and its name; in larger cells people would drift apart. */
const PERSON = { width: 176, height: 168, minWidth: 96, minHeight: 104 };
/** Below this a camera shows nobody. */
const PICTURE = { minWidth: 128 };
/** "+" after the last person, a smaller circle. */
export const PLUS = 44;
/** Under a circle its name, and around it the ring of who speaks. */
const NAME = 34;
const CIRCLE = { min: 40, max: 128 };
/** From here on other Lives stand beside the one in front. */
const BESIDE = 640;
const BOARD_MIN = 260;
const ROW = { min: 84, max: 128, share: 0.22 };

export type StageLayout = {
  front: Rect | null;
  /** The other Lives. */
  side: Rect[];
  /** The own Live while it is not in front. */
  preview: Rect | null;
  places: Rect[];
  plus: Rect | null;
  /** Of everything on it; more than the stage's own means it scrolls. */
  height: number;
};

export type StageContent = {
  /** `board` fills its part of the stage, a picture keeps 16:9. */
  front: "picture" | "board" | null;
  side: number;
  preview: boolean;
  places: readonly PlaceKind[];
  plus: boolean;
};

/** How large the circle of a person is in their place. */
export function circleIn(place: Pick<Rect, "width" | "height">): number {
  return Math.max(
    CIRCLE.min,
    Math.min(CIRCLE.max, place.width - 14, place.height - NAME),
  );
}

type Cells = { places: Rect[]; plus: Rect | null; height: number };

const NO_CELLS: Cells = { places: [], plus: null, height: 0 };

const shift = (rect: Rect, x: number, y: number): Rect => ({
  ...rect,
  x: rect.x + x,
  y: rect.y + y,
});

function plusBeside(last: Rect, left: number): Rect {
  return {
    x: left,
    // Level with the middle of the circle beside it.
    y: Math.round(last.y + (last.height - NAME - PLUS) / 2),
    width: PLUS,
    height: PLUS,
  };
}

/** The columns that give people the largest circles, of those the one with
 * the fewest rows. */
function fitPeople(count: number, width: number, height: number) {
  let best: { columns: number; width: number; height: number } | null = null;
  for (let columns = count; columns >= 1; columns--) {
    const rows = Math.ceil(count / columns);
    const cell = {
      columns,
      width: Math.floor((width - STAGE_GAP * (columns - 1)) / columns),
      height: Math.floor((height - STAGE_GAP * (rows - 1)) / rows),
    };
    if (cell.width > 0 && cell.height > 0)
      if (!best || circleIn(cell) > circleIn(best)) best = cell;
  }
  return best;
}

/** The places in rows of equal cells, centred on `width` x `height`. */
function grid(
  kinds: readonly PlaceKind[],
  width: number,
  height: number,
  plus: boolean,
): Cells {
  const count = kinds.length;
  if (count === 0) return NO_CELLS;
  const pictures = kinds.includes("picture");
  const minWidth = pictures ? PICTURE.minWidth : PERSON.minWidth;
  const fit = pictures
    ? fitGrid(count, width, height, STAGE_GAP, { min: 1, max: WIDE })
    : fitPeople(count, width - (plus ? PLUS + STAGE_GAP : 0), height);
  let cell: { columns: number; width: number; height: number };
  if (fit && fit.width >= minWidth && fit.height >= PERSON.minHeight)
    cell = {
      columns: fit.columns,
      width: pictures ? fit.width : Math.min(fit.width, PERSON.width),
      height: pictures ? fit.height : Math.min(fit.height, PERSON.height),
    };
  else {
    const columns = Math.min(
      count,
      Math.max(1, Math.floor((width + STAGE_GAP) / (minWidth + STAGE_GAP))),
    );
    const space = Math.floor((width - STAGE_GAP * (columns - 1)) / columns);
    const own = Math.min(space, pictures ? 280 : PERSON.width);
    cell = {
      columns,
      width: own,
      height: pictures
        ? Math.max(PERSON.minHeight, Math.round(own / WIDE))
        : PERSON.minHeight + 12,
    };
  }
  const rows = Math.ceil(count / cell.columns);
  const total = rows * cell.height + (rows - 1) * STAGE_GAP;
  const top = Math.max(0, Math.round((height - total) / 2));
  const places = kinds.map((_, index) => {
    const row = Math.floor(index / cell.columns);
    const inRow = Math.min(cell.columns, count - row * cell.columns);
    const span = inRow * cell.width + (inRow - 1) * STAGE_GAP;
    return {
      x:
        Math.round((width - span) / 2) +
        (index - row * cell.columns) * (cell.width + STAGE_GAP),
      y: top + row * (cell.height + STAGE_GAP),
      width: cell.width,
      height: cell.height,
    };
  });
  const last = places.at(-1)!;
  const after = last.x + last.width + STAGE_GAP;
  if (plus && after + PLUS > width) {
    // No room at the end of the row: everyone moves up for it.
    const room = PLUS + STAGE_GAP;
    if (width - room < minWidth) return { places, plus: null, height: total };
    const narrower = grid(kinds, width - room, height, false);
    const end = narrower.places.at(-1)!;
    return {
      ...narrower,
      plus: plusBeside(end, end.x + end.width + STAGE_GAP),
    };
  }
  return {
    places,
    plus: plus ? plusBeside(last, after) : null,
    height: Math.max(total, top + total),
  };
}

/** The places in a row of one height, more rows under it when they do not
 * fit. */
function row(
  kinds: readonly PlaceKind[],
  width: number,
  height: number,
  plus: boolean,
): Cells {
  if (kinds.length === 0) return NO_CELLS;
  const widths = kinds.map((kind) =>
    kind === "picture"
      ? Math.min(width, Math.max(PICTURE.minWidth, Math.round(height * WIDE)))
      : Math.max(80, height - NAME + 16),
  );
  if (plus) widths.push(PLUS);
  const lines: { from: number; to: number; width: number }[] = [];
  widths.forEach((size, index) => {
    const line = lines.at(-1);
    if (line && line.width + STAGE_GAP + size <= width) {
      line.to = index;
      line.width += STAGE_GAP + size;
    } else lines.push({ from: index, to: index, width: size });
  });
  const rects = lines.flatMap((line, at) => {
    let x = Math.round((width - line.width) / 2);
    return widths.slice(line.from, line.to + 1).map((size) => {
      const rect = {
        x,
        y: at * (height + STAGE_GAP),
        width: size,
        height,
      };
      x += size + STAGE_GAP;
      return rect;
    });
  });
  const end = plus ? rects.pop()! : null;
  return {
    places: rects,
    plus: end ? plusBeside(end, end.x) : null,
    height: lines.length * height + (lines.length - 1) * STAGE_GAP,
  };
}

export function stageLayout(
  content: StageContent,
  width: number,
  height: number,
): StageLayout | null {
  if (!(width > 0) || !(height > 0)) return null;
  const { places, plus } = content;
  if (!content.front) {
    const high = content.preview
      ? Math.round(Math.min(112, height * 0.32, width / 2 / WIDE))
      : 0;
    const top = high > 0 ? high + STAGE_GAP : 0;
    const cells = grid(places, width, height - top, plus);
    return {
      front: null,
      side: [],
      preview:
        high > 0
          ? {
              x: width - Math.round(high * WIDE),
              y: 0,
              width: Math.round(high * WIDE),
              height: high,
            }
          : null,
      places: cells.places.map((rect) => shift(rect, 0, top)),
      plus: cells.plus && shift(cells.plus, 0, top),
      height: Math.max(height, top + cells.height),
    };
  }

  const more = content.side + (content.preview ? 1 : 0);
  const beside = width >= BESIDE && more > 0;
  const sideWidth = beside ? Math.min(200, Math.round(width * 0.22)) : 0;
  // On a narrow stage they lead the row instead.
  const kinds: PlaceKind[] = beside
    ? [...places]
    : [...Array<PlaceKind>(more).fill("picture"), ...places];
  const rowHeight =
    kinds.length > 0
      ? Math.round(Math.max(ROW.min, Math.min(ROW.max, height * ROW.share)))
      : 0;
  const under = rowHeight > 0 ? rowHeight + STAGE_GAP : 0;
  const room = width - (beside ? sideWidth + STAGE_GAP : 0);
  const board = content.front === "board";
  // A board too low to draw on takes the window; the people are below it.
  const free =
    board && height - under < BOARD_MIN ? height : Math.max(96, height - under);
  const frontHeight = board ? free : Math.floor(Math.min(free, room / WIDE));
  const frontWidth = board
    ? room
    : Math.min(room, Math.round(frontHeight * WIDE));
  const rest = height - frontHeight - STAGE_GAP;
  // A tall stage has room for more than a row under the picture.
  const tall = rest >= 1.7 * rowHeight;
  const cells = tall
    ? grid(kinds, width, rest, plus)
    : row(kinds, width, rowHeight, plus);
  const total = tall
    ? Math.max(height, frontHeight + STAGE_GAP + cells.height)
    : frontHeight + (kinds.length > 0 ? STAGE_GAP + cells.height : 0);
  const top = tall ? 0 : Math.max(0, Math.round((height - total) / 2));
  const span = frontWidth + (beside ? STAGE_GAP + sideWidth : 0);
  const left = Math.round((width - span) / 2);
  const placed = cells.places.map((rect) =>
    shift(rect, 0, top + frontHeight + STAGE_GAP),
  );
  const sideHeight = beside
    ? Math.floor(
        Math.min(
          sideWidth / WIDE,
          (frontHeight - (more - 1) * STAGE_GAP) / more,
        ),
      )
    : 0;
  const others = beside
    ? Array.from({ length: more }, (_, index) => ({
        x: left + frontWidth + STAGE_GAP,
        y: top + index * (sideHeight + STAGE_GAP),
        width: Math.round(sideHeight * WIDE),
        height: sideHeight,
      }))
    : placed.splice(0, more);
  return {
    front: { x: left, y: top, width: frontWidth, height: frontHeight },
    side: others.slice(0, content.side),
    preview: content.preview ? (others[content.side] ?? null) : null,
    places: placed,
    plus: cells.plus && shift(cells.plus, 0, top + frontHeight + STAGE_GAP),
    height: Math.max(height, top + total),
  };
}
