// The floating view (GEL-147): while the call's page is not on screen, the
// Live the viewer watches stays in view in a corner of the app. Which Live
// that is, the corner and size it has, and whether the viewer hid it.
//
// Hiding the view hides the picture only: the watch (and its sound) stays
// as it was. It lasts for that Live: the view comes back when it ended and
// another plays, or when the viewer shows it again (the call bar's Live
// sound). The voice settings turn the view off altogether (`liveFloat`).
// The viewer's own Live does not float: the call bar says it runs.

import { create } from "zustand";

import { readStored, writeStored } from "../lib/storage.ts";
import type { VoiceState } from "./voiceStore.ts";

export type FloatCorner =
  "top-left" | "top-right" | "bottom-left" | "bottom-right";

export const FLOAT_CORNERS: readonly FloatCorner[] = [
  "top-left",
  "top-right",
  "bottom-left",
  "bottom-right",
];

/** How wide the viewer may drag the view; the room it has caps it too. */
export const FLOAT_WIDTH = { min: 240, max: 640 } as const;

/** The corner one step from `corner` in the direction of an arrow key. */
export function cornerTowards(corner: FloatCorner, key: string): FloatCorner {
  const [vertical, horizontal] = corner.split("-") as [
    "top" | "bottom",
    "left" | "right",
  ];
  return `${key === "ArrowUp" ? "top" : key === "ArrowDown" ? "bottom" : vertical}-${key === "ArrowLeft" ? "left" : key === "ArrowRight" ? "right" : horizontal}`;
}

export type FloatingLive = {
  /** Whose Live it is. */
  owner: string;
  /** Null until the first picture's stream is there. */
  stream: MediaStream | null;
};

type CallPictures = Pick<
  VoiceState,
  "status" | "sourceSubscriptions" | "remote"
>;

/**
 * The Lives the view can show, in the stage's order (stage.ts `focusOf`):
 * the Lives of others that play here, whoever went live first in front
 * (`order`).
 */
export function floatingLives(
  voice: CallPictures,
  me: string | undefined,
  order: readonly string[],
): FloatingLive[] {
  if (voice.status !== "joined") return [];
  const rank = (id: string) => {
    const at = order.indexOf(id);
    return at === -1 ? order.length : at;
  };
  return Object.keys(voice.sourceSubscriptions)
    .filter((id) => id !== me && voice.sourceSubscriptions[id]?.s === true)
    .sort((a, b) => rank(a) - rank(b))
    .map((owner) => ({ owner, stream: voice.remote[owner]?.s ?? null }));
}

/** The one in the view: the one the viewer stepped to in the view, else
 * the Live pinned on the stage, else the first. */
export function floatingLiveOf(
  lives: readonly FloatingLive[],
  pinned: string | null,
  chosen: string | null = null,
): FloatingLive | null {
  return (
    lives.find((live) => live.owner === chosen) ??
    lives.find((live) => `${live.owner}-s` === pinned) ??
    lives[0] ??
    null
  );
}

/** The Live `step` places from `current` in `lives`, round the end. */
export function steppedLive(
  lives: readonly FloatingLive[],
  current: string,
  step: 1 | -1,
): string | null {
  if (lives.length === 0) return null;
  const at = lives.findIndex((live) => live.owner === current);
  return lives[(at + step + lives.length) % lives.length]!.owner;
}

/** The corner of `bounds` a view dropped with its centre at `x`/`y` snaps
 * to. */
export function nearestCorner(
  x: number,
  y: number,
  bounds: { left: number; top: number; width: number; height: number },
): FloatCorner {
  const vertical = y < bounds.top + bounds.height / 2 ? "top" : "bottom";
  const horizontal = x < bounds.left + bounds.width / 2 ? "left" : "right";
  return `${vertical}-${horizontal}`;
}

const CORNER_KEY = "gelabber.liveFloat.corner";
const WIDTH_KEY = "gelabber.liveFloat.width";
/** Top right: over older messages, beside the header's Live pill. */
export const DEFAULT_CORNER: FloatCorner = "top-right";

function load<T extends string>(
  key: string,
  values: readonly T[],
  fallback: T,
): T {
  const value = readStored(key);
  return values.find((candidate) => candidate === value) ?? fallback;
}

const clampWidth = (width: number) =>
  Math.round(Math.min(FLOAT_WIDTH.max, Math.max(FLOAT_WIDTH.min, width)));

function loadWidth(): number | null {
  const width = Number(readStored(WIDTH_KEY) ?? NaN);
  return Number.isFinite(width) ? clampWidth(width) : null;
}

type FloatState = {
  /** Remembered per browser. */
  corner: FloatCorner;
  /** Remembered per browser; null is the default (floating.css). */
  width: number | null;
  /** Whose Live the viewer hid the view on, or null. */
  hidden: string | null;
  /** The Live the viewer stepped to in the view, or null. */
  chosen: string | null;
};

export const useFloatingLive = create<FloatState>(() => ({
  corner: load(CORNER_KEY, FLOAT_CORNERS, DEFAULT_CORNER),
  width: loadWidth(),
  hidden: null,
  chosen: null,
}));

export function moveFloatingLive(corner: FloatCorner): void {
  if (useFloatingLive.getState().corner === corner) return;
  useFloatingLive.setState({ corner });
  writeStored(CORNER_KEY, corner);
}

export function resizeFloatingLive(width: number): void {
  const next = clampWidth(width);
  if (useFloatingLive.getState().width === next) return;
  useFloatingLive.setState({ width: next });
  writeStored(WIDTH_KEY, String(next));
}

/** "Ausblenden": the picture goes for this Live, the watch stays. */
export function hideFloatingLive(owner: string): void {
  useFloatingLive.setState({ hidden: owner });
}

/** "Bild einblenden", or the hidden Live ended. */
export function showFloatingLive(): void {
  if (useFloatingLive.getState().hidden !== null)
    useFloatingLive.setState({ hidden: null });
}

export function chooseFloatingLive(owner: string | null): void {
  useFloatingLive.setState({ chosen: owner });
}
