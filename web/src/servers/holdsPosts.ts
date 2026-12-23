import type { ChannelKind } from "./types.ts";

/** Whether a channel holds posts instead of messages: a forum (GEL-272), or a
 * media channel, which shows them as a gallery (GEL-276). */
export const holdsPosts = (kind: ChannelKind): boolean =>
  kind === "forum" || kind === "media";
