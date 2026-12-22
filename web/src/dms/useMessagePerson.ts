import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";

import { stampHolds, takeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { findCachedDm, useOpenDm } from "./queries.ts";

/** Opens (or finds) the conversation with someone and goes there. */
export function useMessagePerson() {
  const me = useSession((state) => state.user?.id);
  const client = useQueryClient();
  const navigate = useNavigate();
  const openDm = useOpenDm();
  return (userId: string) => {
    if (!me || userId === me) return;
    const stamp = takeStamp();
    const go = (id: string) => {
      if (!stampHolds(stamp)) return;
      void navigate({ to: "/d/$channelId", params: { channelId: id } });
    };
    const cached = findCachedDm(client, me, userId);
    if (cached) go(cached.id);
    else openDm.mutate(userId, { onSuccess: (dm) => go(dm.id) });
  };
}
