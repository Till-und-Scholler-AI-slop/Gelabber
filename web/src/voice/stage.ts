// What the stage of a room is made of: which picture is in front, where the
// seats of the room are, and how its pictures and people answer to keys and
// fingers. Where everything goes is stageLayout.ts.

import type { CSSProperties } from "react";

import { pushToTalkTakes } from "./shortcuts.ts";

export type StageKind = "live" | "camera";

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
export const ROOM_SEAT = { min: 60, max: 148, gap: 8 } as const;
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

/** The picture in front, larger than the others: the pinned one, else the
 * first Live of someone else. Null while all are the same size. */
export function frontOf<T extends { id: string; userId: string }>(
  shares: readonly T[],
  cameras: readonly T[],
  { pinned, even, me }: { pinned: string | null; even: boolean; me?: string },
): T | null {
  if (even) return null;
  return (
    [...shares, ...cameras].find((tile) => tile.id === pinned) ??
    shares.find((tile) => tile.userId !== me) ??
    null
  );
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

/** Whether a key gives the stage the whole screen, or takes it back: F.
 * Keys with Strg, Alt or ⌘ stay the shell's, and so does a key
 * push-to-talk holds. Text fields and open dialogs are the caller's to
 * check. */
export function fullscreenKey(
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
  /** Push-to-talk's binding while it is on (shortcuts.ts). */
  pttKey: string | null,
): boolean {
  return (
    event.key.toLowerCase() === "f" &&
    !event.defaultPrevented &&
    !event.isComposing &&
    !event.ctrlKey &&
    !event.metaKey &&
    !event.altKey &&
    !event.shiftKey &&
    !event.repeat &&
    !pushToTalkTakes(pttKey, event)
  );
}

/** Whom the stage shows, and how many it leaves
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
