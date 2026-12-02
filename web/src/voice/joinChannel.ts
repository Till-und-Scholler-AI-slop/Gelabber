// Joining a voice channel from wherever it is offered: "Beitreten" and the
// free seats on its page, and its row in the channel list (double click,
// the row's button, its menu).
import { can } from "../servers/permissions.ts";
import type { Server } from "../servers/types.ts";
import { joinVoice } from "./session.ts";

type Membership = Pick<Server, "id" | "role" | "permissions">;

/** Whether the signed-in user may join `server`'s voice channels. */
export function canJoinVoice(server: Membership | undefined): boolean {
  return can(server, "join_voice");
}

/**
 * Joins `channel`, or moves the running call there. Without the permission
 * it does nothing and returns `false`.
 */
export function joinChannel(
  server: Membership,
  channel: { id: string; name: string },
): boolean {
  if (!canJoinVoice(server)) return false;
  joinVoice({
    serverId: server.id,
    channelId: channel.id,
    channelName: channel.name,
  });
  return true;
}
