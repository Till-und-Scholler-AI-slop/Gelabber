import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";

import { stampHolds, takeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/store.ts";
import { findCachedDm, useOpenDm } from "./queries.ts";

/** Opens (or finds) the conversation with someone and goes there, `leaving`
 * first; a refusal is a toast with the server's reason. Once the component
 * is gone, a conversation still on its way opens nothing. */
export function useMessagePerson(leaving?: () => void): {
  message: (userId: string) => void;
  pending: boolean;
} {
  const me = useSession((state) => state.user?.id);
  const client = useQueryClient();
  const navigate = useNavigate();
  const openDm = useOpenDm();
  const message = (userId: string) => {
    if (!me || userId === me) return;
    const stamp = takeStamp();
    const go = (id: string) => {
      if (!stampHolds(stamp)) return;
      leaving?.();
      void navigate({ to: "/d/$channelId", params: { channelId: id } });
    };
    const cached = findCachedDm(client, me, userId);
    if (cached) go(cached.id);
    else openDm.mutate(userId, { onSuccess: (dm) => go(dm.id) });
  };
  return { message, pending: openDm.isPending };
}
