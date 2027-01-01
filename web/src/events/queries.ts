// A server's events in the query cache (GEL-280): read while its overview is
// open, and again on the server event `{"k":"ev"}`, whenever the account's
// access or the members changed, and after a gap or a (re)connect, which may
// have missed one.

import {
  useMutation,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect } from "react";

import {
  scopeGeneration,
  stampHolds,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import { notifyError } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { servers } from "../i18n/catalogs/servers.ts";
import { useMinute } from "../lib/useMinute.ts";
import { can } from "../servers/permissions.ts";
import { previewing } from "../servers/preview.ts";
import type { ServerDetail } from "../servers/types.ts";
import { getGateway, type Gateway } from "../ws/client.ts";
import { listEvents, setGoing, type ServerEvent } from "./api.ts";
import { voiceChannels } from "./channels.ts";
import { endOf } from "./times.ts";

export const eventsKey = (stamp: ScopeStamp, serverId: string) =>
  ["user", stamp.userId, stamp.generation, "events", serverId] as const;

export function useServerEvents(serverId: string) {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  useEffect(
    () =>
      userId
        ? attachEventsRefresh(
            client,
            { userId, generation },
            serverId,
            getGateway(),
          )
        : undefined,
    [client, userId, generation, serverId],
  );
  return useQuery({
    queryKey: eventsKey({ userId, generation }, serverId),
    queryFn: ({ signal }) => listEvents(serverId, signal),
    enabled: userId.length > 0,
    refetchOnMount: "always",
    retry: false,
  });
}

export function attachEventsRefresh(
  client: QueryClient,
  stamp: ScopeStamp,
  serverId: string,
  gateway: Pick<Gateway, "onEvent" | "onGap" | "onCaughtUp" | "onResync">,
): () => void {
  const refresh = () =>
    void client.invalidateQueries({ queryKey: eventsKey(stamp, serverId) });
  const off = [
    gateway.onEvent((event) => {
      // Every change of the server but a member's profile (`m`): roles and
      // channels decide who sees an event.
      if (event.s !== serverId || event.c || event.t !== "e") return;
      if ((event.d as { k?: unknown } | null)?.k !== "m") refresh();
    }),
    gateway.onGap((gap) => {
      if (gap.s === serverId && !gap.c) refresh();
    }),
    gateway.onCaughtUp(refresh),
    gateway.onResync(refresh),
  ];
  return () => {
    for (const stop of off) stop();
  };
}

/** Marks the account as going or not, shown at once. */
export function useSetGoing(serverId: string) {
  const client = useQueryClient();
  const userId = useUserId();
  const stamp = { userId, generation: scopeGeneration() };
  const queryKey = eventsKey(stamp, serverId);
  const patch = (id: string, change: (event: ServerEvent) => ServerEvent) =>
    client.setQueryData<ServerEvent[]>(queryKey, (events) =>
      events?.map((event) => (event.id === id ? change(event) : event)),
    );
  return useMutation({
    mutationFn: ({ id, going }: { id: string; going: boolean }) =>
      setGoing(id, going),
    onMutate: ({ id, going }) => {
      void client.cancelQueries({ queryKey });
      patch(id, (event) => ({
        ...event,
        going,
        going_count: event.going_count + Number(going) - Number(event.going),
      }));
    },
    onSuccess: (event) => {
      if (stampHolds(stamp)) patch(event.id, () => event);
    },
    onError: (error) => {
      if (!stampHolds(stamp)) return;
      void client.invalidateQueries({ queryKey });
      notifyError(error, translate(servers, "events.goingNotSaved"));
    },
    retry: false,
  });
}

/** Whether the overview offers to plan an event: nobody planned one, and the
 * reader may. With one planned, the list has the button. */
export function useMayPlanEvent(server: ServerDetail): boolean {
  const { data } = useServerEvents(server.id);
  const now = useMinute(Boolean(data?.length), data?.map(endOf));
  return (
    data !== undefined &&
    can(server, "manage_channels") &&
    !previewing(server.id) &&
    voiceChannels(server).length > 0 &&
    !data.some((event) => endOf(event) > now.getTime())
  );
}
