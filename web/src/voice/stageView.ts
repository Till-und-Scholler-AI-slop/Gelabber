// What the user chose for the stage of the call: a picture pinned to the
// front, everything the same size, the room with its table, the whiteboard.
// The choices last for the call, also when its page is left and opened
// again, and end with it.

import { create } from "zustand";

import { useVoice } from "./voiceStore.ts";

type StageChoices = {
  /** `serverId/channelId` of the call the choices belong to. */
  call: string | null;
  /** No picture in front. */
  even: boolean;
  /** The people around a table while nobody shows a picture (GEL-205). */
  room: boolean;
  /** The server's whiteboard in front. */
  board: boolean;
  pinned: string | null;
};

const NONE: StageChoices = {
  call: null,
  even: false,
  room: false,
  board: false,
  pinned: null,
};

export const useStageChoices = create<StageChoices>(() => NONE);

/** This call's choices, or none yet. */
export function choicesFor(state: StageChoices, call: string): StageChoices {
  return state.call === call ? state : NONE;
}

function choose(call: string, next: Partial<StageChoices>): void {
  useStageChoices.setState((state) => ({
    ...choicesFor(state, call),
    call,
    ...next,
  }));
}

/** Everything the same size, or again one picture in front. */
export const chooseEven = (call: string, even: boolean): void =>
  choose(call, even ? { even, board: false, pinned: null } : { even });

export const chooseRoom = (call: string, room: boolean): void =>
  choose(call, { room });

export const chooseBoard = (call: string, board: boolean): void =>
  choose(call, board ? { board, even: false } : { board });

/** Pins a picture to the front; null leaves that to the Lives. */
export const pinPicture = (call: string, id: string | null): void =>
  choose(
    call,
    id === null ? { pinned: null } : { pinned: id, even: false, board: false },
  );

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
