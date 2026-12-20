// The channel stage's choices for the call: the view picked by hand and
// the pinned picture. They last for the call, also when its page is left
// and opened again, and end with it.

import { create } from "zustand";

import { FocusIcon, GridIcon, RoomIcon } from "../components/Icons.tsx";
import { useVoice } from "./voiceStore.ts";

/** How the stage shows its pictures. */
export type PictureView = "raster" | "fokus";
/** Without pictures the choice is between Raster and Raum (GEL-205). */
export type StageView = PictureView | "raum";

/** The views with their names and icons, as the header offers them. */
export const STAGE_VIEWS = {
  raster: { label: "room.viewGrid", Icon: GridIcon },
  fokus: { label: "room.viewFocus", Icon: FocusIcon },
  raum: { label: "room.viewRoom", Icon: RoomIcon },
} as const satisfies Record<
  StageView,
  { label: string; Icon: typeof GridIcon }
>;

type StageChoices = {
  /** `serverId/channelId` of the call the choices belong to. */
  call: string | null;
  /** Picked by hand; null follows the Lives (stageViewFor). */
  view: PictureView | null;
  /** Raum was picked for the time without pictures (GEL-205). It outlasts
   * the pictures in between. */
  room: boolean;
  pinned: string | null;
};

const NONE: StageChoices = {
  call: null,
  view: null,
  room: false,
  pinned: null,
};

export const useStageChoices = create<StageChoices>(() => NONE);

/** This call's choices, or none yet. */
export function choicesFor(state: StageChoices, call: string): StageChoices {
  return state.call === call ? state : NONE;
}

export function chooseView(call: string, view: PictureView): void {
  useStageChoices.setState((state) => ({
    ...choicesFor(state, call),
    call,
    view,
  }));
}

/** Raum or Raster while nobody shows a picture. */
export function chooseRoom(call: string, room: boolean): void {
  useStageChoices.setState((state) => ({
    ...choicesFor(state, call),
    call,
    room,
  }));
}

/** Pins a picture to the front, which is the Fokus view; null unpins. */
export function pinPicture(call: string, id: string | null): void {
  useStageChoices.setState((state) => {
    const current = choicesFor(state, call);
    return {
      ...current,
      call,
      pinned: id,
      view: id === null ? current.view : "fokus",
    };
  });
}

/** Fokus while someone else is live, unless a view was picked by hand. */
export function stageViewFor(
  picked: PictureView | null,
  othersLive: boolean,
): PictureView {
  return picked ?? (othersLive ? "fokus" : "raster");
}

// A call that ends takes its choices along.
useVoice.subscribe((state, previous) => {
  if (
    previous.status === "joined" &&
    (state.status !== "joined" ||
      state.serverId !== previous.serverId ||
      state.channelId !== previous.channelId)
  )
    useStageChoices.setState(NONE, true);
});
