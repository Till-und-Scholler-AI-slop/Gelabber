// Where each voice of the call plays between left and right ("Räumlicher
// Klang", GEL-194): the place of its person's tile on the stage. The open
// stage says where everyone is. While it is closed they keep their last
// place, and whoever joins meanwhile plays from the centre.

import { create } from "zustand";

import { useVoice } from "./voiceStore.ts";

/** -0.6 (left) to 0.6 (right) by user (`panFor`); absent is the centre. */
type VoicePlaces = Readonly<Record<string, number>>;

export const useVoicePlaces = create<{ pans: VoicePlaces }>(() => ({
  pans: {},
}));

/** The open stage's places, for the call's `others`. A single other person
 * has no one to be told apart from and plays from the centre. */
export function placeVoices(others: readonly string[], pans: VoicePlaces) {
  const next: Record<string, number> = {};
  if (others.length > 1)
    for (const id of others) if (pans[id]) next[id] = pans[id];
  const current = useVoicePlaces.getState().pans;
  const people = Object.keys(next);
  if (
    people.length !== Object.keys(current).length ||
    people.some((id) => next[id] !== current[id])
  )
    useVoicePlaces.setState({ pans: next });
}

/** Someone left, whatever page is open: `others` are still in the call. */
export function keepVoicePlaces(others: readonly string[]): void {
  placeVoices(others, useVoicePlaces.getState().pans);
}

// A call that ends takes its places along.
useVoice.subscribe((state, previous) => {
  if (
    previous.status === "joined" &&
    (state.status !== "joined" ||
      state.serverId !== previous.serverId ||
      state.channelId !== previous.channelId)
  )
    keepVoicePlaces([]);
});
