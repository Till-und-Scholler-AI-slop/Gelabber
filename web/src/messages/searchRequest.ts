// A search of a whole server to open a channel with, asked for outside its
// message pane ("Nachrichten von {name}" on a member, GEL-144). The pane
// writes it into its search field, as if it was typed there.
import { create } from "zustand";

import { JUMP_TTL_MS } from "./messageJump.ts";

export const useSearchRequest = create<{
  request: { channelId: string; text: string; at: number } | null;
}>(() => ({ request: null }));

export function requestSearch(channelId: string, text: string): void {
  useSearchRequest.setState({ request: { channelId, text, at: Date.now() } });
}

/** The text asked for in this channel, if any. One no pane took up in time
 * is dropped, as a message jump is. */
export function peekSearchRequest(channelId: string): string | null {
  const { request } = useSearchRequest.getState();
  return request?.channelId === channelId &&
    Date.now() - request.at < JUMP_TTL_MS
    ? request.text
    : null;
}

/** Done with this channel's request: a later visit opens as usual. */
export function clearSearchRequest(channelId: string): void {
  if (useSearchRequest.getState().request?.channelId === channelId)
    useSearchRequest.setState({ request: null });
}
