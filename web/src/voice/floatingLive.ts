// The floating view (GEL-147): while the call's page is not on screen, the
// Live the viewer watches stays in view in a corner of the app, and the own
// Live shows there as a preview. Which Live that is, the corner it sits in
// and whether the viewer closed it.
//
// Closing the view hides the picture only: the watch (and its sound) stays
// as it was. The view comes back with the next Live, or once the viewer has
// been on the call's page again.

import { create } from "zustand";

import type { VoiceState } from "./voiceStore.ts";

export type FloatCorner =
  "top-left" | "top-right" | "bottom-left" | "bottom-right";

export const FLOAT_CORNERS: readonly FloatCorner[] = [
  "top-left",
  "top-right",
  "bottom-right",
  "bottom-left",
];

export type FloatingLive = {
  /** Whose Live it is. */
  owner: string;
  /** The viewer's own Live: a preview of what is shared. */
  own: boolean;
  /** Null until the first picture's stream is there. */
  stream: MediaStream | null;
};

type CallPictures = Pick<
  VoiceState,
  "status" | "sharing" | "localScreen" | "sourceSubscriptions" | "remote"
>;

/**
 * The Lives the view can show, in the stage's order (stage.ts `focusOf`):
 * the Lives of others that play here, whoever went live first in front
 * (`order`), then the own Live.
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
  const watched = Object.keys(voice.sourceSubscriptions)
    .filter((id) => id !== me && voice.sourceSubscriptions[id]?.s === true)
    .sort((a, b) => rank(a) - rank(b));
  const lives: FloatingLive[] = watched.map((owner) => ({
    owner,
    own: false,
    stream: voice.remote[owner]?.s ?? null,
  }));
  if (voice.sharing && me)
    lives.push({ owner: me, own: true, stream: voice.localScreen });
  return lives;
}

/** The one in the view: the Live pinned on the stage, else the first. */
export function floatingLiveOf(
  lives: readonly FloatingLive[],
  pinned: string | null,
): FloatingLive | null {
  return lives.find((live) => `${live.owner}-s` === pinned) ?? lives[0] ?? null;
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

/** The next corner clockwise, for the button and the keyboard. */
export function nextCorner(corner: FloatCorner): FloatCorner {
  return FLOAT_CORNERS[
    (FLOAT_CORNERS.indexOf(corner) + 1) % FLOAT_CORNERS.length
  ];
}

const KEY = "gelabber.liveFloat.corner";

function loadCorner(): FloatCorner {
  try {
    const value = localStorage.getItem(KEY);
    return FLOAT_CORNERS.find((corner) => corner === value) ?? "bottom-right";
  } catch {
    return "bottom-right";
  }
}

type FloatState = {
  /** Remembered per browser. */
  corner: FloatCorner;
  /** Whose Live the viewer closed the view on, or null. */
  closed: string | null;
};

export const useFloatingLive = create<FloatState>(() => ({
  corner: loadCorner(),
  closed: null,
}));

export function moveFloatingLive(corner: FloatCorner): void {
  if (useFloatingLive.getState().corner === corner) return;
  useFloatingLive.setState({ corner });
  try {
    localStorage.setItem(KEY, corner);
  } catch {
    /* Storage can be blocked; the view still moves for this tab. */
  }
}

/** "Schließen": the picture goes, the watch stays. */
export function closeFloatingLive(owner: string): void {
  useFloatingLive.setState({ closed: owner });
}

export function reopenFloatingLive(): void {
  if (useFloatingLive.getState().closed !== null)
    useFloatingLive.setState({ closed: null });
}
