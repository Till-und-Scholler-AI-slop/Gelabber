// The own emoji of the server whose messages are shown (GEL-349), for their
// text, their reactions, the picker and the fields that write there.
import { createContext, useContext } from "react";

import type { ServerEmoji } from "../servers/types.ts";

/** None in a direct message, and where the server is not known: each shows
 * as `:name:` there. */
export const NO_SERVER_EMOJI: readonly ServerEmoji[] = [];

export const ServerEmojiContext =
  createContext<readonly ServerEmoji[]>(NO_SERVER_EMOJI);

export function useServerEmoji(): readonly ServerEmoji[] {
  return useContext(ServerEmojiContext);
}
