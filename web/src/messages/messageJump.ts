// A message to open a channel at, asked for before its page is there
// (the overview's "Geteilt", GEL-69). The channel's message pane opens in
// that message's context, as a search hit does, and then clears it.
import { create } from "zustand";

export type MessageJump = { channelId: string; messageId: string };

/** A request no message pane took up by then is dropped: a later visit to
 *  the channel, maybe by another account, opens as usual. */
export const JUMP_TTL_MS = 10_000;

export const useMessageJump = create<{
  jump: (MessageJump & { at: number }) | null;
}>(() => ({
  jump: null,
}));

export function requestMessageJump(jump: MessageJump): void {
  useMessageJump.setState({ jump: { ...jump, at: Date.now() } });
}

/** The message asked for in this channel, if any. */
export function peekMessageJump(channelId: string): string | null {
  const { jump } = useMessageJump.getState();
  return jump?.channelId === channelId && Date.now() - jump.at < JUMP_TTL_MS
    ? jump.messageId
    : null;
}

/** Done with this channel's request: a later visit opens as usual. */
export function clearMessageJump(channelId: string): void {
  if (useMessageJump.getState().jump?.channelId === channelId)
    useMessageJump.setState({ jump: null });
}

/** A row and how far below the top of the view its top edge stands, in px
 * (negative when it starts above the view). */
export type Anchor = { id: string; offset: number };

/** Where the reader was before a jump (GEL-314): the list at its newest
 * message, a row of the list, or a row of a context view, which framed
 * `target`. */
export type Place =
  | { at: "latest" }
  | ({ at: "list" } & Anchor)
  | ({ at: "context"; target: string } & Anchor);

/** Places kept to go back to; the oldest go first. */
export const BACK_DEPTH = 50;

export function pushPlace(
  stack: readonly Place[],
  place: Place,
): readonly Place[] {
  return [...stack, place].slice(-BACK_DEPTH);
}

/** Where "Zurück zur vorherigen Stelle" goes, with what stays to go back to. */
export function popPlace(
  stack: readonly Place[],
): { place: Place; rest: readonly Place[] } | null {
  const place = stack.at(-1);
  return place ? { place, rest: stack.slice(0, -1) } : null;
}

/** How a place is shown again: the list when it has the row loaded (or the
 * place is its end), else a context view around the row. */
export function restoreOf(
  place: Place,
  listed: (id: string) => boolean,
):
  | { show: "latest" }
  | ({ show: "list" } & Anchor)
  | ({ show: "context"; target: string } & Anchor) {
  if (place.at === "latest") return { show: "latest" };
  const anchor = { id: place.id, offset: place.offset };
  if (listed(place.id)) return { show: "list", ...anchor };
  return {
    show: "context",
    target: place.at === "context" ? place.target : place.id,
    ...anchor,
  };
}
