// The members a mention can name (GEL-1054). A very large server shows its
// channel before its member list is there; until then the server says who the
// names in a draft can mean.
import { useQuery } from "@tanstack/react-query";
import { useCallback, useMemo, useState } from "react";

import { scopeGeneration, useUserId } from "../auth/scope.ts";
import {
  mentionMembers,
  textsAfterAt,
  type MentionMembers,
} from "../messages/mentions.ts";
import { namedMembers } from "./api.ts";
import { serverKeys } from "./keys.ts";
import type { ServerDetail } from "./types.ts";

export function useMentionMembers(server: ServerDetail): {
  members: MentionMembers;
  lookUp: (text: string) => void;
} {
  const userId = useUserId();
  const partial = server.members_left_out === true;
  const overdue = server.members_overdue === true;
  const [asked, setAsked] = useState<{ id: string; text: string } | null>(null);
  const text = asked?.id === server.id ? asked.text : null;
  const { data, isError } = useQuery({
    queryKey: serverKeys.named(
      userId,
      scopeGeneration(),
      server.id,
      text ?? "",
    ),
    queryFn: ({ signal }) =>
      namedMembers(server.id, textsAfterAt(text ?? ""), signal),
    enabled: partial && text !== null,
    retry: 1,
    staleTime: Infinity,
    gcTime: 0,
  });
  const members = useMemo(() => {
    if (!partial) return mentionMembers(server.members);
    const known = new Set(server.members.map((member) => member.user_id));
    const found = data?.members.filter(({ user_id }) => !known.has(user_id));
    return mentionMembers([...server.members, ...(found ?? [])], {
      overdue,
      named:
        text !== null && (data || isError)
          ? { text, memberCount: data?.member_count ?? null }
          : undefined,
    });
  }, [server.members, partial, overdue, text, data, isError]);
  const lookUp = useCallback(
    (text: string) => setAsked({ id: server.id, text }),
    [server.id],
  );
  return { members, lookUp };
}
