import { contentNotice } from "../servers/contentWarning.ts";
import { useServerNames } from "../servers/queries.ts";
import type { ServerDetail } from "../servers/types.ts";
import { useReadState, type ReadState } from "./readState.ts";

/** Whether the user still has to confirm the content warning of the server's
 * `listed` channel, a post's forum, or of the server itself (GEL-264), as far
 * as its `detail` and the unread `rows` are known here. Either may be ahead of
 * the other, so one that says so is enough. A channel that neither knows
 * counts as hidden, unless nothing in its server is. */
export function contentHidden(
  serverId: string,
  listed: string,
  detail: ServerDetail | undefined,
  rows: readonly ReadState[] | undefined,
): boolean {
  if (detail && contentNotice(detail, listed)) return true;
  const row = rows?.find((current) => current.channel_id === listed);
  if (row) return row.content_hidden === true;
  // What this device kept of the server may be from before the warning.
  if (detail && !detail.saved)
    return (
      !detail.channels.some((channel) => channel.id === listed) &&
      (detail.channel_notices ?? []).length > 0
    );
  return (
    rows?.some(
      (current) => current.server_id === serverId && current.content_hidden,
    ) ?? true
  );
}

/** Whether previews leave out what is written in a server's channel
 * ({@link contentHidden}); `null` for a direct message. A post goes by its
 * forum (GEL-272). */
export function useContentHidden(
  serverId: string | null,
  channelId: string | null,
): boolean {
  const { data: rows } = useReadState();
  const detail = useServerNames(serverId ?? "", false);
  if (serverId === null || channelId === null) return false;
  return contentHidden(serverId, channelId, detail, rows);
}
