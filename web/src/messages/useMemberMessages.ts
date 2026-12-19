import { useNavigate } from "@tanstack/react-router";

import { useUserId } from "../auth/scope.ts";
import { lastChannelsFor, useLastChannel } from "../servers/lastChannel.ts";
import { chatHash } from "../servers/overview.ts";
import { can } from "../servers/permissions.ts";
import { pickChannel } from "../servers/rows.ts";
import type { Member, ServerDetail } from "../servers/types.ts";
import { putFilter } from "./searchFilters.ts";
import { requestSearch } from "./searchRequest.ts";

/**
 * "Nachrichten von {name}" (GEL-144): opens the search of the whole server
 * for what a member wrote, in the channel last open there, which is the one
 * on screen if there is one. `null` for who does not moderate, and where no
 * channel can show the search. Everyone else can still type the filter.
 */
export function useMemberMessages(
  server: Pick<ServerDetail, "id" | "role" | "permissions" | "channels">,
): ((member: Pick<Member, "username">) => void) | null {
  const navigate = useNavigate();
  const userId = useUserId();
  const last = useLastChannel(
    (s) => lastChannelsFor(s.byUser, userId)[server.id],
  );
  const channel = pickChannel(server, last);
  const moderates =
    can(server, "manage_messages") || can(server, "moderate_members");
  if (!moderates || !channel) return null;
  return (member) => {
    requestSearch(channel.id, putFilter("", "from", member.username));
    void navigate({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: server.id, channelId: channel.id },
      hash: chatHash(channel),
    });
  };
}
