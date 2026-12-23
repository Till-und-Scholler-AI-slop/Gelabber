import { useNavigate } from "@tanstack/react-router";

import { postName } from "../forums/postName.ts";
import type { PostPlace } from "../forums/types.ts";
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
  // Someone wrote a post's title: it waits for the forum's content notice too.
  const postHidden = (post: Pick<PostPlace, "forum_id">) =>
    contentNotice(server, post.forum_id) !== null;
  return {
    scope: { in: "server", serverId: server.id },
    here,
    place: (message, post) => {
      if (post)
        return postName(
          channelOf(post.forum_id)?.name ?? "",
          postHidden(post) ? "" : post.title,
        );
      const of = channelOf(message.channel_id);
      return of ? channelTag(of) : "";
    },
    hidden: (message, post) =>
      contentNotice(server, post?.forum_id ?? message.channel_id) !== null,
    postHidden,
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
