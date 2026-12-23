// Where a call runs, as the stage, the call bar and the floating view read
// it: a server, or a direct message or group (GEL-322). A conversation has
// no server of its own; its call names the conversation as both, on the
// gateway and in the roster. `conversationPlace` gives it a server's shape,
// with one voice channel, the conversation itself, and rights that let
// everyone do everything in the call and moderate nobody.

import { useMemo } from "react";

import { useSession } from "../auth/session.ts";
import type { User } from "../auth/types.ts";
import { personName } from "../components/personName.ts";
import { conversationName } from "../dms/group.ts";
import { useDm, useDms } from "../dms/queries.ts";
import type { Conversation, DmPeer, GroupMember } from "../dms/types.ts";
import { isDmTopic } from "../messages/notify.ts";
import { useNicknames } from "../people/nicknames.ts";
import { useRawServer } from "../servers/queries.ts";
import type { Member, ServerDetail } from "../servers/types.ts";

function placeMember(
  person: DmPeer | GroupMember | User,
  joinedAt: string,
): Member {
  return {
    user_id: person.id,
    name: personName(person),
    username: "username" in person ? person.username : "",
    avatar_url: person.avatar_url,
    status_text: null,
    status_emoji: null,
    accent_color: person.accent_color ?? null,
    avatar_decoration: person.avatar_decoration ?? null,
    name_font: person.name_font ?? null,
    name_color: person.name_color ?? null,
    tag: person.tag ?? null,
    joined_at: joinedAt,
    role: "member",
    role_ids: [],
    deactivated: false,
    bot: false,
    nickname: null,
    server_avatar_url: null,
  };
}

/** `conversation` as the place of its call, for `me`. */
export function conversationPlace(
  conversation: Conversation,
  me: User,
  nicknames: ReadonlyMap<string, string>,
): ServerDetail {
  const { id, created_at } = conversation;
  const name = conversationName(conversation, me.id, nicknames);
  const others =
    conversation.kind === "group"
      ? conversation.members.filter((member) => member.id !== me.id)
      : [conversation.peer];
  return {
    id,
    name,
    icon_url:
      conversation.kind === "group" ? null : conversation.peer.avatar_url,
    owner_id: "",
    created_at,
    role: "member",
    permissions: ["join_voice", "speak", "camera", "go_live", "voice_activity"],
    member_permissions: [],
    blocked: false,
    timeout_until: null,
    waiting_until: null,
    joins_pause: null,
    default_notify_level: "all",
    afk_channel_id: null,
    afk_timeout_s: 0,
    system_channel_id: null,
    banner_url: null,
    description: "",
    role_choice: false,
    join_approval: false,
    join_request_prompt: null,
    join_message_required: false,
    needs_rules: false,
    rail_folder: null,
    stats_since: "2026-12-21T00:00:00Z",
    adult: false,
    adult_notice: false,
    accent: null,
    whiteboard: true,
    webhooks: true,
    categories: [],
    channels: [
      {
        id,
        server_id: id,
        category_id: null,
        name,
        kind: "voice",
        created_at,
        limited: false,
        role_ids: [],
        user_limit: null,
        audio_quality: "standard",
        topic: null,
        content_warning: null,
      },
    ],
    members: [me, ...others].map((person) => placeMember(person, created_at)),
    roles: [],
    emoji: [],
    welcome: null,
    directory_join_mode: null,
    channel_notices: [],
    forums: true,
    rules: null,
  };
}

/** The place of `conversation`'s call; undefined while signed out. */
export function useConversationPlace(
  conversation: Conversation | undefined,
): ServerDetail | undefined {
  const me = useSession((state) => state.user);
  const nicknames = useNicknames();
  return useMemo(
    () =>
      conversation && me
        ? conversationPlace(conversation, me, nicknames)
        : undefined,
    [conversation, me, nicknames],
  );
}

/** A conversation by its id. A closed direct message is not in the list, so
 * it is read on its own. */
function useConversation(id: string | undefined): Conversation | undefined {
  const { data: dms } = useDms();
  const listed = id ? dms?.find((dm) => dm.id === id) : undefined;
  const { data: read } = useDm(id, dms !== undefined && !listed);
  return listed ?? (id ? read : undefined);
}

/**
 * The place of the running call in `channelId` of `serverId`; a server as
 * the API sent it, never through a role preview (GEL-110).
 */
export function useCallPlace(
  serverId: string | null | undefined,
  channelId: string | null | undefined,
): ServerDetail | undefined {
  const conversationId =
    serverId && channelId && isDmTopic(serverId, channelId)
      ? channelId
      : undefined;
  const { data: server } = useRawServer(
    conversationId ? undefined : (serverId ?? undefined),
  );
  const place = useConversationPlace(useConversation(conversationId));
  return conversationId ? place : server;
}
