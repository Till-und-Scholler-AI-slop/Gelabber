import { useMemo, type ReactNode } from "react";

import { useUserId } from "../auth/scope.ts";
import { MentionContext } from "../components/mentionContext.ts";
import { ServerEmojiContext } from "../components/serverEmojiContext.ts";
import { channelOptions } from "../messages/channelLinks.ts";
import { mentionMembers, mentionRoles } from "../messages/mentions.ts";
import { can } from "../servers/permissions.ts";
import { membersWhoSee } from "../servers/roles.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";

/** Whom and what the texts of a forum name, and a new post can. */
export function ForumNames({
  server,
  forum,
  children,
}: {
  server: ServerDetail;
  forum: Channel;
  children: ReactNode;
}) {
  const me = useUserId();
  const names = useMemo(
    () => ({
      members: mentionMembers(server.members),
      mentionable: mentionMembers(membersWhoSee(server, forum)),
      roles: mentionRoles(server),
      channels: channelOptions(server),
      me,
      keywords: can(server, "mention_everyone"),
    }),
    [server, forum, me],
  );
  return (
    <MentionContext.Provider value={names}>
      <ServerEmojiContext.Provider value={server.emoji}>
        {children}
      </ServerEmojiContext.Provider>
    </MentionContext.Provider>
  );
}
