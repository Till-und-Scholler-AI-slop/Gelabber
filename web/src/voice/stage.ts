// How a room's pictures are laid out. The channel's page gives every
// picture a tile of its own, sized to fill the stage (Raster, fitGrid), or
// one picture the stage over a row of the others and the people (Fokus,
// focusRects). Without pictures the people may sit on seats around a table
// (Raum, roomRects).

import type { CSSProperties } from "react";

import { pushToTalkTakes } from "./shortcuts.ts";

export type StageKind = "live" | "camera";

/** The stage's pictures in their order: a pinned one first, then the
 * Lives, then the cameras. */
export function rasterOrder<T extends { id: string }>(
  shares: readonly T[],
  cameras: readonly T[],
  pinned: string | null,
): T[] {
  const all = [...shares, ...cameras];
  const first = all.find((tile) => tile.id === pinned);
  return first ? [first, ...all.filter((tile) => tile !== first)] : all;
}

/** Tiles in rows and columns, each `width` × `height` pixels. */
export type GridFit = {
  columns: number;
  rows: number;
  width: number;
  height: number;
};

/** A camera is cut to fit its tile, but never narrower than square nor
 * wider than 16:9. */
export const TILE_ASPECT = { min: 1, max: 16 / 9 } as const;

/** How `count` tiles fill a `width` × `height` stage with `gap` between
 * them: of every number of columns, the one whose tiles come out largest.
 * A tile keeps its width to height between `aspect.min` and `aspect.max`,
 * so a lone camera on a tall stage is not a sliver. Null while there is
 * no room to measure. */
export function fitGrid(
  count: number,
  width: number,
  height: number,
  gap: number,
  aspect: { min: number; max: number } = TILE_ASPECT,
): GridFit | null {
  if (count < 1 || !(width > 0) || !(height > 0)) return null;
  let best: GridFit | null = null;
  let bestArea = 0;
  for (let columns = 1; columns <= count; columns++) {
    const rows = Math.ceil(count / columns);
    const cellWidth = (width - gap * (columns - 1)) / columns;
    const cellHeight = (height - gap * (rows - 1)) / rows;
    if (cellWidth <= 0 || cellHeight <= 0) continue;
    const tileWidth = Math.min(cellWidth, cellHeight * aspect.max);
    const tileHeight = Math.min(cellHeight, tileWidth / aspect.min);
    const area = tileWidth * tileHeight;
    // Ties keep the fewer columns.
    if (area > bestArea + 0.5) {
      bestArea = area;
      best = {
        columns,
        rows,
        width: Math.floor(tileWidth),
        height: Math.floor(tileHeight),
      };
    }
  }
  return best;
}

/** A tile's place on the stage, in CSS pixels from its top left corner. */
export type Rect = { x: number; y: number; width: number; height: number };

/** A place on the stage, for the stylesheet. */
export function placeStyle(
  rect: Rect | null | undefined,
): StagePlace | undefined {
  return rect
    ? {
        "--stage-x": `${rect.x}px`,
        "--stage-y": `${rect.y}px`,
        "--stage-w": `${rect.width}px`,
        "--stage-h": `${rect.height}px`,
      }
    : undefined;
}
type StagePlace = CSSProperties &
  Record<`--stage-${"x" | "y" | "w" | "h"}`, string>;

/** The space between tiles on the stage. */
export const STAGE_GAP = 12;

/** Every picture as a tile of fitGrid's size, the grid centred on the
 * stage and a short last row centred under the others. In the order of
 * the pictures; empty while the stage has no size. */
export function rasterRects(
  count: number,
  width: number,
  height: number,
): Rect[] {
  const fit = fitGrid(count, width, height, STAGE_GAP);
  if (!fit) return [];
  const span = (n: number, size: number) => n * size + (n - 1) * STAGE_GAP;
  const top = Math.round((height - span(fit.rows, fit.height)) / 2);
  return Array.from({ length: count }, (_, index) => {
    const row = Math.floor(index / fit.columns);
    const column = index - row * fit.columns;
    const inRow = Math.min(fit.columns, count - row * fit.columns);
    const left = Math.round((width - span(inRow, fit.width)) / 2);
    return {
      x: left + column * (fit.width + STAGE_GAP),
      y: top + row * (fit.height + STAGE_GAP),
      width: fit.width,
      height: fit.height,
    };
  });
}

/** How far from the centre a voice plays at the stage's edge (GEL-194):
 * mild, so that it stays in both ears. */
const PAN_MAX = 0.6;

/** Where the voice of a tile's person plays, from -0.6 (left) to 0.6
 * (right): the middle of the tile on the stage's width. */
export function panFor(
  rect: Pick<Rect, "x" | "width">,
  stageWidth: number,
): number {
  if (!(stageWidth > 0)) return 0;
  const middle = ((rect.x + rect.width / 2) / stageWidth) * 2 - 1;
  const pan = Math.min(1, Math.max(-1, middle)) * PAN_MAX;
  // Whole hundredths; `+ 0` turns -0 into 0.
  return Math.round(pan * 100) / 100 + 0;
}

/** A call without pictures puts its people on the stage, each in a tile of
 * rasterRects' size: the avatar a third of the tile's height, between 36
 * and 96 pixels; below 180 pixels high a smaller name and no status line.
 * A phone gives way to the cards when a tile would come out smaller than
 * 72 pixels either way. */
export const PERSON_TILE = {
  avatarMin: 36,
  avatarMax: 96,
  avatarShare: 0.34,
  smallBelow: 180,
  phoneFloor: 72,
} as const;

/** How a person's tile on the people stage looks at this height. */
export function personTile(height: number): { avatar: number; small: boolean } {
  return {
    avatar: Math.max(
      PERSON_TILE.avatarMin,
      Math.min(
        PERSON_TILE.avatarMax,
        Math.round(height * PERSON_TILE.avatarShare),
      ),
    ),
    small: height < PERSON_TILE.smallBelow,
  };
}

/** Whether a phone keeps the people stage for these tiles, or shows the
 * cards instead. True while nothing is measured yet. */
export function peopleStageFits(rects: readonly Rect[]): boolean {
  const first = rects[0];
  return (
    !first ||
    (first.width >= PERSON_TILE.phoneFloor &&
      first.height >= PERSON_TILE.phoneFloor)
  );
}

/** Raum (GEL-205): twelve seats around the table, and behind them a second
 * row of twelve. The server gives everyone their seat. */
export const ROOM_ROW = 12;
export const ROOM_SEATS = 2 * ROOM_ROW;

/** Who sits where, by seat; null for a free one. The second row is there
 * when the first is too small for everyone, or someone sits in it. Null
 * where the room cannot show everyone: more people than seats, or someone
 * without one. */
export function roomSeats(
  people: readonly { id: string; seat: number | undefined }[],
): (string | null)[] | null {
  if (people.length === 0) return null;
  const last = Math.max(people.length - 1, ...people.map((p) => p.seat ?? 0));
  if (last >= ROOM_SEATS) return null;
  const seats = Array<string | null>(
    last < ROOM_ROW ? ROOM_ROW : ROOM_SEATS,
  ).fill(null);
  for (const { id, seat } of people) {
    if (seat === undefined || seats[seat] !== null) return null;
    seats[seat] = id;
  }
  return seats;
}

/** A seat of the room is at most `max` pixels either way. Smaller than
 * `min` the names do not fit any more, and the seats become a list. */
export const ROOM_SEAT = { min: 84, max: 148, gap: 8 } as const;
/** How much the ends of a row come forward around the table, of a seat. */
const ROOM_BOW = 0.16;

/** Where the `seats` (one row or two) and the table are, both rows
 * numbered clockwise from the top centre. Null when the stage is too
 * small for them. */
export function roomRects(
  seats: number,
  width: number,
  height: number,
): { table: Rect; seats: Rect[] } | null {
  const { min, max, gap } = ROOM_SEAT;
  const rows = seats > ROOM_ROW ? 5 : 3;
  const w = Math.min(max, Math.floor((width - 6 * gap) / 7));
  const h = Math.min(max, Math.floor((height - (rows - 1) * gap) / rows));
  if (w < min || h < min) return null;
  const left = Math.round((width - 7 * w - 6 * gap) / 2);
  const top = Math.round((height - rows * h - (rows - 1) * gap) / 2);
  const middle = (rows - 1) / 2;
  const bow = Math.round(h * ROOM_BOW);
  /** `reach`: how far from the centre the row's ends are. */
  const at = (column: number, row: number, reach: number): Rect => ({
    x: left + Math.round(column * (w + gap)),
    y:
      top +
      row * (h + gap) +
      Math.round(Math.sign(middle - row) * bow * ((column - 3) / reach) ** 2),
    width: w,
    height: h,
  });
  const inner = [
    ...[3, 4, 5].map((column) => at(column, middle - 1, 2)),
    at(6, middle, 3),
    ...[5, 4, 3, 2, 1].map((column) => at(column, middle + 1, 2)),
    at(0, middle, 3),
    ...[1, 2].map((column) => at(column, middle - 1, 2)),
  ];
  const outer = [
    ...[3.5, 4.5, 5.5].map((column) => at(column, 0, 2.5)),
    ...[5.5, 4.5, 3.5, 2.5, 1.5, 0.5].map((column) => at(column, 4, 2.5)),
    ...[0.5, 1.5, 2.5].map((column) => at(column, 0, 2.5)),
  ];
  const ends = Math.round(w / 4);
  return {
    table: {
      x: left + w + gap + ends,
      y: top + middle * (h + gap) + bow,
      width: 5 * w + 4 * gap - 2 * ends,
      height: h - 2 * bow,
    },
    seats: rows > 3 ? [...inner, ...outer] : inner,
  };
}

/** The avatar on a seat this high. */
export function seatAvatar(height: number): number {
  return Math.max(36, Math.min(64, Math.round(height * 0.42)));
}

/** The picture that fills the stage in Fokus: the pinned one, else the
 * first Live of someone else, else the own Live, else someone else's
 * camera, else the own. */
export function focusOf<
  T extends { id: string; kind: StageKind; userId: string },
>(
  shares: readonly T[],
  cameras: readonly T[],
  pinned: string | null,
  me: string | undefined,
): T | null {
  return (
    [...shares, ...cameras].find((tile) => tile.id === pinned) ??
    shares.find((tile) => tile.userId !== me) ??
    shares[0] ??
    cameras.find((tile) => tile.userId !== me) ??
    cameras[0] ??
    null
  );
}

/** Fokus's row under the picture: 96 pixels high, its tiles 16:9. */
export const STRIP_HEIGHT = 96;
export const STRIP_TILE = 171;
export const STRIP_GAP = 10;

/** Fokus: the largest 16:9 picture the stage holds above a row of
 * `stripCount` small tiles, both centred. The row's tiles narrow when
 * there are more than fit. Null while the stage has no size. */
export function focusRects(
  stripCount: number,
  width: number,
  height: number,
): { focus: Rect; strip: Rect[] } | null {
  const strip = stripCount > 0 ? STRIP_HEIGHT + STAGE_GAP : 0;
  const fit = fitGrid(1, width, height - strip, 0, {
    min: 16 / 9,
    max: 16 / 9,
  });
  if (!fit) return null;
  const tile = Math.max(
    0,
    Math.min(
      STRIP_TILE,
      Math.floor((width - STRIP_GAP * (stripCount - 1)) / stripCount),
    ),
  );
  const row = stripCount * tile + (stripCount - 1) * STRIP_GAP;
  const left = Math.round((width - row) / 2);
  return {
    focus: {
      x: Math.round((width - fit.width) / 2),
      y: Math.round((height - strip - fit.height) / 2),
      width: fit.width,
      height: fit.height,
    },
    strip: Array.from({ length: stripCount }, (_, index) => ({
      x: left + index * (tile + STRIP_GAP),
      y: height - STRIP_HEIGHT,
      width: tile,
      height: STRIP_HEIGHT,
    })),
  };
}

/** Kino's small pictures: a camera or Live 160x90, a person 90x90, in a
 * row in the bottom right corner over the picture. */
export const KINO_THUMB = {
  picture: 160,
  person: 90,
  height: 90,
  gap: 8,
  right: 16,
  bottom: 24,
} as const;

/** Kino: the largest 16:9 picture the stage holds, and the others as
 * small pictures over its bottom right corner, smaller when they would
 * not fit in a row. Null while the stage has no size. */
export function kinoRects(
  thumbs: readonly ("picture" | "person")[],
  width: number,
  height: number,
): { focus: Rect; strip: Rect[] } | null {
  const fit = fitGrid(1, width, height, 0, { min: 16 / 9, max: 16 / 9 });
  if (!fit) return null;
  const widths = thumbs.map((kind) => KINO_THUMB[kind]);
  const row =
    widths.reduce((sum, size) => sum + size, 0) +
    KINO_THUMB.gap * (widths.length - 1);
  const scale = row > 0 ? Math.min(1, (width - 2 * KINO_THUMB.right) / row) : 1;
  let x = width - KINO_THUMB.right - row * scale;
  const thumbHeight = Math.floor(KINO_THUMB.height * scale);
  return {
    focus: {
      x: Math.round((width - fit.width) / 2),
      y: Math.round((height - fit.height) / 2),
      width: fit.width,
      height: fit.height,
    },
    strip: widths.map((size) => {
      const rect = {
        x: Math.round(x),
        y: height - KINO_THUMB.bottom - thumbHeight,
        width: Math.floor(size * scale),
        height: thumbHeight,
      };
      x += (size + KINO_THUMB.gap) * scale;
      return rect;
    }),
  };
}

/** A dialog has the keys; the workspace's drawers are dialogs too, but
 * open beside the page, not over it. */
export function modalOpen(doc?: Document): boolean {
  try {
    return (doc ?? document).querySelector("dialog:modal") !== null;
  } catch {
    return false;
  }
}

/** A key typed into a field is text, not a shortcut. */
export function typingIn(target: EventTarget | null): boolean {
  if (typeof HTMLElement === "undefined" || !(target instanceof HTMLElement))
    return false;
  return (
    target.isContentEditable ||
    target instanceof HTMLTextAreaElement ||
    target instanceof HTMLSelectElement ||
    (target instanceof HTMLInputElement &&
      !["checkbox", "radio", "range", "button", "submit"].includes(target.type))
  );
}

/** What a key does to Kino: K turns it on and off, Esc leaves it. Keys
 * with Strg, Alt or ⌘ stay the shell's (Strg+K is the quick switcher),
 * and so does a key push-to-talk holds. Text fields and open dialogs are
 * the caller's to check. */
export function kinoKey(
  event: Pick<
    KeyboardEvent,
    | "key"
    | "code"
    | "ctrlKey"
    | "metaKey"
    | "altKey"
    | "shiftKey"
    | "repeat"
    | "defaultPrevented"
  > & { isComposing?: boolean },
  kino: boolean,
  /** Push-to-talk's binding while it is on (shortcuts.ts). */
  pttKey: string | null,
): "toggle" | "leave" | null {
  if (
    event.defaultPrevented ||
    event.isComposing ||
    event.ctrlKey ||
    event.metaKey ||
    event.altKey ||
    event.shiftKey
  )
    return null;
  if (event.key === "Escape") return kino ? "leave" : null;
  if (event.repeat || pushToTalkTakes(pttKey, event)) return null;
  return event.key.toLowerCase() === "k" ? "toggle" : null;
}

/** The people the stage shows without a camera tile, and how many it leaves
 * out (GEL-180): everyone, or with `onlyWithPicture` those whose Live is on
 * the stage. */
export function stagePeople<T>(
  withoutCamera: readonly T[],
  hasPicture: (person: T) => boolean,
  onlyWithPicture: boolean,
): { shown: T[]; hidden: number } {
  const shown = onlyWithPicture
    ? withoutCamera.filter(hasPicture)
    : [...withoutCamera];
  return { shown, hidden: withoutCamera.length - shown.length };
}

/** M and Space mute while a picture or the stage has the whole screen. Space
 * still presses a focused button; M only gives way to typing. */
export function fullscreenMutes(
  event: Pick<
    KeyboardEvent,
    "key" | "ctrlKey" | "metaKey" | "altKey" | "target" | "defaultPrevented"
  >,
): boolean {
  if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey)
    return false;
  const key = event.key.toLowerCase();
  if (key !== "m" && key !== " ") return false;
  return !(event.target as Element).closest(
    key === " "
      ? "input, select, textarea, button, a"
      : "select, textarea, input:not([type='range'])",
  );
}

/** How a tile gets the whole screen: the element itself where the page may
 * go fullscreen, the video's own player on an iPhone, the large view
 * otherwise. */
export function fullscreenRoute(
  fullscreenEnabled: boolean | undefined,
  video: { webkitEnterFullscreen?: unknown } | null,
): "element" | "video" | "viewer" {
  if (fullscreenEnabled) return "element";
  if (typeof video?.webkitEnterFullscreen === "function") return "video";
  return "viewer";
}

/** No picture yet: nothing for a moment, then a spinner, then the news
 * that none arrives. */
export const FRAME_LOADING_MS = 300;
export const FRAME_STALLED_MS = 8_000;
/** Overlaid controls hide after this long without a pointer or key. */
export const CONTROLS_IDLE_MS = 3_000;
/** A press this long on a participant opens their menu. */
export const LONG_PRESS_MS = 500;
/** A finger that moves this far scrolls instead of pressing. */
const LONG_PRESS_SLOP = 10;

/** Press-and-hold on a touch screen, where no contextmenu event can be
 * relied on (iOS Safari fires none). Mouse presses are left alone. */
export function createLongPress(
  onLongPress: () => void,
  timers: {
    set: (run: () => void, ms: number) => unknown;
    clear: (handle: unknown) => void;
  } = {
    set: (run, ms) => setTimeout(run, ms),
    clear: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
  },
) {
  let timer: unknown = null;
  let origin: { x: number; y: number } | null = null;
  let fired = false;
  const cancel = () => {
    if (timer !== null) timers.clear(timer);
    timer = null;
    origin = null;
  };
  return {
    down(event: { pointerType: string; clientX: number; clientY: number }) {
      cancel();
      fired = false;
      if (event.pointerType === "mouse") return;
      origin = { x: event.clientX, y: event.clientY };
      timer = timers.set(() => {
        timer = null;
        fired = true;
        onLongPress();
      }, LONG_PRESS_MS);
    },
    move(event: { clientX: number; clientY: number }) {
      if (
        origin &&
        Math.hypot(event.clientX - origin.x, event.clientY - origin.y) >
          LONG_PRESS_SLOP
      )
        cancel();
    },
    up: cancel,
    /** Whether the click that ends this press already did its work. */
    consumeClick(): boolean {
      const was = fired;
      fired = false;
      return was;
    },
  };
}
