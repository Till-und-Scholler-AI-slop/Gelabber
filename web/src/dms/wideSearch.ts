// The search across every direct message and group (GEL-137), as a
// conversation's search offers it.

import { useNavigate } from "@tanstack/react-router";

import { personName } from "../components/personName.ts";
import type { MentionMember } from "../messages/mentions.ts";
import type { WideSearch } from "../messages/MessageSearch.tsx";
import { useConversationName } from "./group.ts";
import type { Conversation } from "./types.ts";

/**
 * Hits are named by their conversation, a peer's or a group's name; they
 * can mention `here`, the open conversation's people, and everyone else of
 * the list.
 */
export function useDmsWideSearch(
  dms: readonly Conversation[],
  here: readonly MentionMember[],
): WideSearch {
  const navigate = useNavigate();
  const nameOf = useConversationName();
  const known = new Set(here.map((person) => person.id));
  const others = dms.flatMap((dm) =>
    (dm.kind === "dm" ? [dm.peer] : dm.members).flatMap((person) => {
      if (person.deleted || known.has(person.id)) return [];
      known.add(person.id);
      return [
        { id: person.id, name: person.name, avatar_url: person.avatar_url },
      ];
    }),
  );
  return {
    scope: { in: "dms" },
    place: (message) => {
      const dm = dms.find((row) => row.id === message.channel_id);
      return dm?.kind === "group"
        ? nameOf(dm)
        : `@${personName(dm?.peer ?? message.author)}`;
    },
    open: (message) =>
      void navigate({
        to: "/d/$channelId",
        params: { channelId: message.channel_id },
        search: { m: message.id },
      }),
    members: [...here, ...others],
  };
}
