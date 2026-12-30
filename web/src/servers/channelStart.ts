// What the start of a server channel shows under "Anfang des Kanals."
// (GEL-103): whom a limited channel is for, and the next step.

import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { can } from "./permissions.ts";
import { accessNames, peopleCount } from "./roles.ts";
import type { Channel, ServerDetail } from "./types.ts";

export type ChannelStart = {
  /** "Dieser Kanal ist für …", or "… nur für den Inhaber." where neither a
   * role nor a single member is left; `null` for a channel open to
   * everyone. */
  audience: string | null;
  /** "Kanal bearbeiten": the user manages channels. */
  edit: boolean;
  /** "Leute einladen": the channel has no messages, nobody but the user is
   * in the server, and the user may invite. */
  invite: boolean;
};

export function channelStart(
  server: Pick<
    ServerDetail,
    "role" | "permissions" | "members" | "members_left_out" | "roles"
  >,
  channel: Pick<Channel, "limited" | "role_ids" | "member_ids">,
  empty: boolean,
): ChannelStart {
  return {
    audience: server.members_left_out ? null : audienceOf(server, channel),
    edit: can(server, "manage_channels"),
    invite:
      empty &&
      !server.members_left_out &&
      peopleCount(server) === 1 &&
      can(server, "create_invites"),
  };
}

function audienceOf(
  server: Pick<ServerDetail, "members" | "roles">,
  channel: Pick<Channel, "limited" | "role_ids" | "member_ids">,
): string | null {
  if (!channel.limited) return null;
  const names = accessNames(
    { roles: channel.role_ids, members: channel.member_ids ?? [] },
    server,
  );
  return names === null
    ? translate(chat, "start.ownerOnly")
    : translate(chat, "start.for", { summary: names });
}
