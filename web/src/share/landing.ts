// A share on its way into the conversation it was given to (GEL-348). The
// composer there takes it: it knows the draft, the limits and what may be
// sent.

import { create } from "zustand";

import { dropShare, type Share } from "./store.ts";

type Landing = {
  given: (Share & { userId: string; channelId: string }) | null;
  /** A shared text too long for one message, until it is answered whether
   * it becomes a file. Nobody has it on the clipboard, so typing on or
   * looking elsewhere must not lose it. */
  long: { userId: string; channelId: string; text: string } | null;
};

export const useLanding = create<Landing>(() => ({ given: null, long: null }));

/** `channelId` was picked for the share. */
export const giveShare = (share: Share, userId: string, channelId: string) =>
  useLanding.setState({ given: { ...share, userId, channelId } });

/** The share for this conversation's composer, once: the device forgets it. */
export function takeShare(userId: string, channelId: string): Share | null {
  const { given } = useLanding.getState();
  if (given?.userId !== userId || given.channelId !== channelId) return null;
  useLanding.setState({ given: null });
  void dropShare(given);
  return given;
}

export const holdLongText = (long: Landing["long"]) =>
  useLanding.setState({ long });

/** The account changed. */
export const clearLanding = () =>
  useLanding.setState({ given: null, long: null });
