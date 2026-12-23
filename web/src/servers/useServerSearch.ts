import { useNavigate } from "@tanstack/react-router";

import { postName } from "../forums/postName.ts";
import type { Elsewhere, WideSearch } from "../messages/MessageSearch.tsx";
import { contentNotice } from "./contentWarning.ts";
import { channelTag, chatHash } from "./overview.ts";
import type { ServerDetail } from "./types.ts";

/** The search of a whole server: it names a hit by its channel, or by its post
 * and forum (GEL-272), and opens it there. */
export function useServerSearch(
  server: ServerDetail,
  /** What the search covers otherwise, where that is no channel. */
  here?: string,
): WideSearch & Required<Elsewhere> {
  const navigate = useNavigate();
  const channelOf = (id: string) => server.channels.find((c) => c.id === id);
  return {
    scope: { in: "server", serverId: server.id },
    here,
    place: (message, post) => {
      if (post)
        return postName(channelOf(post.forum_id)?.name ?? "", post.title);
      const of = channelOf(message.channel_id);
      return of ? channelTag(of) : "";
    },
    hidden: (message, post) =>
      contentNotice(server, post?.forum_id ?? message.channel_id) !== null,
    postHiddenIn: (post) =>
      contentNotice(server, post.forum_id) === null
        ? undefined
        : (channelOf(post.forum_id)?.name ?? ""),
    open: (message) =>
      void navigate({
        to: "/s/$serverId/c/$channelId",
        params: { serverId: server.id, channelId: message.channel_id },
        search: { m: message.id },
        hash: chatHash(channelOf(message.channel_id)),
      }),
    openPost: (post) =>
      void navigate({
        to: "/s/$serverId/c/$channelId",
        params: { serverId: server.id, channelId: post.id },
      }),
  };
}
