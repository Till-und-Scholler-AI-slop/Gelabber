// Content warnings (GEL-264): a channel marked as Spoiler or 18+, and an 18+
// server. A notice stands before their content until the user confirmed it,
// once per channel and once per server, on every device. "I am 18 or older" is
// what the user says of themselves; nothing checks it.

import type { ContentWarning, ServerDetail } from "./types.ts";

/** Whether the server keeps content warnings: a v0.31 one sends none, and
 * would drop what the dialogs send (remove in v0.33). */
export const knowsWarnings = (server: Pick<ServerDetail, "adult">) =>
  server.adult !== undefined;

/** A notice the user still has to confirm. */
export type ContentNotice =
  | { of: "server"; warning: "adult" }
  | { of: "channel"; channelId: string; warning: ContentWarning };

type Marked = Pick<ServerDetail, "adult" | "adult_notice"> &
  Partial<Pick<ServerDetail, "channels" | "channel_notices">>;

/** The notice before the server's content, or before that of one of its
 * channels: the server's own comes first. */
export function contentNotice(
  server: Marked,
  channelId?: string,
): ContentNotice | null {
  if (server.adult && server.adult_notice)
    return { of: "server", warning: "adult" };
  if (!channelId || !server.channel_notices?.includes(channelId)) return null;
  const warning = server.channels?.find(
    (channel) => channel.id === channelId,
  )?.content_warning;
  return warning ? { of: "channel", channelId, warning } : null;
}
