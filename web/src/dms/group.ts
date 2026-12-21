// What a group conversation (GEL-311) is called and who shows for it.
// Every place that names a conversation of the DM list goes through
// `conversationName`, so a group reads the same in the list, its header,
// the quick switcher and a notification.

import { useCallback } from "react";

import { useUserId } from "../auth/scope.ts";
import { translate } from "../i18n/catalog.ts";
import { dms } from "../i18n/catalogs/dms.ts";
import { displayName } from "../people/displayName.ts";
import { useNicknames } from "../people/nicknames.ts";
import type { Conversation, Group, GroupMember } from "./types.ts";

/** Names a group without a name shows before "+n". */
const NAMED_MEMBERS = 3;

/** The members besides `viewer`, by when they joined. */
export function otherMembers(group: Group, viewer: string): GroupMember[] {
  return group.members.filter((member) => member.id !== viewer);
}

/**
 * The group's name, or up to three of the other members' names and "+n"
 * for the rest ("Anna, Ben, Cem +2"). Names are the viewer's nicknames
 * where they gave one (GEL-313).
 */
export function groupName(
  group: Group,
  viewer: string,
  nicknames: ReadonlyMap<string, string> = new Map(),
): string {
  const name = group.name?.trim();
  if (name) return name;
  const others = otherMembers(group, viewer);
  if (others.length === 0) return translate(dms, "group.alone");
  const named = others
    .slice(0, NAMED_MEMBERS)
    .map((member) => displayName(member, nicknames))
    .join(", ");
  const rest = others.length - NAMED_MEMBERS;
  return rest > 0 ? `${named} +${rest}` : named;
}

/** A row of the DM list by its name: the peer's or the group's. */
export function conversationName(
  conversation: Conversation,
  viewer: string,
  nicknames: ReadonlyMap<string, string> = new Map(),
): string {
  return conversation.kind === "group"
    ? groupName(conversation, viewer, nicknames)
    : displayName(conversation.peer, nicknames);
}

/** `conversationName` for the signed-in user, with their nicknames. */
export function useConversationName(): (conversation: Conversation) => string {
  const viewer = useUserId();
  const nicknames = useNicknames();
  return useCallback(
    (conversation: Conversation) =>
      conversationName(conversation, viewer, nicknames),
    [viewer, nicknames],
  );
}
