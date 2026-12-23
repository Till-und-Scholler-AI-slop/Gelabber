// How the ring of the user's own call in a conversation goes (GEL-322): who
// is still being called, who declined, who was called just before and is not
// called again. The server says all of it each time (`cs`), and how long it
// still rings; whoever is `ringing` after that did not answer. Who takes the
// call is in its roster, like everyone in it.

import { create } from "zustand";

import type { AccountFrame } from "../ws/protocol.ts";
import { useVoice } from "./voiceStore.ts";

export type CalledState = "ringing" | "declined" | "limited";

export type CallRing = {
  channelId: string;
  /** Still ringing, by the time the server gave. */
  ringing: boolean;
  people: Readonly<Record<string, CalledState>>;
};

export const useCallRing = create<{ call: CallRing | null }>(() => ({
  call: null,
}));

const STATES: readonly unknown[] = ["ringing", "declined", "limited"];

let over: ReturnType<typeof setTimeout> | undefined;

/** Applies a `cs` frame; a malformed one changes nothing, and one about a
 * call this window is not in says nothing here. */
export function applyCallStatus(
  frame: Extract<AccountFrame, { op: "cs" }>,
): void {
  const { c: channelId, left, people } = frame;
  if (typeof left !== "number" || people === null || typeof people !== "object")
    return;
  const { status, channelId: here } = useVoice.getState();
  if (status !== "joined" || here !== channelId) return;
  clearTimeout(over);
  useCallRing.setState({
    call: {
      channelId,
      ringing: left > 0,
      people: Object.fromEntries(
        Object.entries(people).filter(([, state]) => STATES.includes(state)),
      ) as Record<string, CalledState>,
    },
  });
  if (left > 0)
    over = setTimeout(
      () =>
        useCallRing.setState(({ call }) => ({
          call: call && { ...call, ringing: false },
        })),
      left,
    );
}

/** Forgets the ring once the call it is about is left. */
export function forgetLeftCallRing(): void {
  const { call } = useCallRing.getState();
  const { status, channelId } = useVoice.getState();
  if (!call || (status === "joined" && channelId === call.channelId)) return;
  clearTimeout(over);
  useCallRing.setState({ call: null });
}
