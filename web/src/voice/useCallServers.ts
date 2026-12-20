import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo } from "react";

import { scopeGeneration, useUserId } from "../auth/scope.ts";
import {
  serverKeys,
  useServerDetails,
  useServers,
} from "../servers/queries.ts";
import type { CallServer } from "./activeCalls.ts";
import { EMPTY_LIVE, EMPTY_OCCUPANCY, useVoiceRoster } from "./roster.ts";
import { useVoice } from "./session.ts";

/**
 * The user's servers with a call, read for the names in them (GEL-241):
 * all of them for `"anyone"`, those where a person sits by their id, none
 * for null. Without servers an operator blocked, and those still loading.
 */
export function useCallServers(who: string | null): CallServer[] {
  const { data: servers } = useServers();
  const byServer = useVoiceRoster((s) => s.byServer);
  const live = useVoiceRoster((s) => s.live);
  const ownServer = useVoice((s) =>
    s.status === "joined" ? s.serverId : null,
  );
  const details = useServerDetails(
    (servers ?? [])
      .filter(({ id, blocked }) => {
        if (blocked || who === null) return false;
        const seats = byServer[id] ?? EMPTY_OCCUPANCY;
        return who === "anyone"
          ? id === ownServer || Object.keys(seats).length > 0
          : who in seats;
      })
      .map((server) => server.id),
  );
  const calls = useMemo(
    () =>
      details.map((detail) => ({
        detail,
        seats: byServer[detail.id] ?? EMPTY_OCCUPANCY,
        live: live[detail.id] ?? EMPTY_LIVE,
      })),
    [details, byServer, live],
  );
  useNewChannels(calls);
  return calls;
}

/** No event tells of a channel made in a server that is not open: a call in
 * one the detail does not list reads the detail again, once. */
function useNewChannels(servers: readonly CallServer[]): void {
  const client = useQueryClient();
  const userId = useUserId();
  const unlisted = servers
    .flatMap(({ detail, seats }) => {
      const known = new Set(detail.channels.map((channel) => channel.id));
      return Object.values(seats)
        .filter((seat) => !known.has(seat.channelId))
        .map((seat) => `${detail.id}/${seat.channelId}`);
    })
    .filter((key, index, all) => all.indexOf(key) === index)
    .sort()
    .join(" ");
  useEffect(() => {
    if (!unlisted) return;
    const ids = new Set(unlisted.split(" ").map((key) => key.split("/")[0]!));
    for (const id of ids)
      void client.invalidateQueries({
        queryKey: serverKeys.detail(userId, scopeGeneration(), id),
      });
  }, [client, userId, unlisted]);
}
