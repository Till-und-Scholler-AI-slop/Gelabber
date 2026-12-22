// The account's own order of its servers on the rail (GEL-189). The server
// list comes in that order; a change on any of the account's devices arrives
// as the account frame `so`, which reads the list again.

import {
  mutationOptions,
  useMutation,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect } from "react";

import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import { notifyError } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { getGateway } from "../ws/client.ts";
import type { AccountFrame } from "../ws/protocol.ts";
import { putServerOrder } from "./api.ts";
import { serverKeys } from "./queries.ts";
import type { Server } from "./types.ts";

/** Whether the server keeps an order: a v0.30 server does not
 * (remove in v0.32). */
export function canOrder(servers: readonly Server[]): boolean {
  return servers.some((server) => server.rail_position !== undefined);
}

/** `ids` with the one at `from` moved to `to`. */
export function moved(
  ids: readonly string[],
  from: number,
  to: number,
): string[] {
  const id = ids[from];
  if (id === undefined) return [...ids];
  const rest = ids.filter((_, index) => index !== from);
  return [...rest.slice(0, to), id, ...rest.slice(to)];
}

/** The servers as `ids` lists them; one it leaves out follows after them,
 * as the server keeps it. */
function inOrder(servers: readonly Server[], ids: readonly string[]): Server[] {
  const place = new Map(ids.map((id, index) => [id, index]));
  const at = (server: Server) => place.get(server.id) ?? ids.length;
  return [...servers].sort((a, b) => at(a) - at(b));
}

const orderKey = (userId: string) => ["servers", "order", userId];

/** The ids of the newest move that is still being written. */
const newestOrder = (client: QueryClient, userId: string) =>
  client
    .getMutationCache()
    .findAll({ mutationKey: orderKey(userId), status: "pending" })
    .at(-1)?.state.variables as string[] | undefined;

const listKey = (stamp: ScopeStamp) =>
  serverKeys.list(stamp.userId, stamp.generation);

const readList = (client: QueryClient, stamp: ScopeStamp) =>
  void client.invalidateQueries({ queryKey: listKey(stamp), exact: true });

/**
 * Puts the servers in the order of the ids, shown at once. Moves in a row
 * are written one after another, and one that a later move has overtaken is
 * not written: the later one lists every server too. The list is read again
 * after the last.
 */
export function orderServersOptions(client: QueryClient, userId: string) {
  const mutationKey = orderKey(userId);
  const last = () => client.isMutating({ mutationKey }) <= 1;
  return mutationOptions({
    mutationKey,
    scope: { id: mutationKey.join("/") },
    mutationFn: async (ids: string[]) => {
      const newest = newestOrder(client, userId);
      if (newest === undefined || newest === ids) await putServerOrder(ids);
    },
    onMutate: async (ids) => {
      const stamp = takeStamp();
      if (!stamp) return undefined;
      const queryKey = listKey(stamp);
      // A read under way holds the order from before.
      await client.cancelQueries({ queryKey, exact: true });
      const before = client.getQueryData<Server[]>(queryKey);
      if (before) client.setQueryData(queryKey, inOrder(before, ids));
      return { ...stamp, before: before?.map((server) => server.id) };
    },
    onError: (error, _ids, ctx) => {
      if (!stampHolds(ctx)) return;
      const { before } = ctx;
      if (before && last())
        client.setQueryData<Server[]>(
          listKey(ctx),
          (servers) => servers && inOrder(servers, before),
        );
      notifyError(error, translate(shell, "rail.orderNotSaved"));
    },
    onSettled: (_data, _error, _ids, ctx) => {
      if (stampHolds(ctx) && last()) readList(client, ctx);
    },
  });
}

export function useOrderServers() {
  const client = useQueryClient();
  const userId = useUserId();
  const { mutate } = useMutation(orderServersOptions(client, userId));
  return {
    order: mutate,
    /** The ids of `servers` with the moves the page does not show yet: a
     * held key is faster than the page. */
    current: (servers: readonly Server[]): string[] =>
      inOrder(servers, newestOrder(client, userId) ?? []).map(({ id }) => id),
  };
}

/** What `so` changes in the cache; other frames pass by. While own moves
 * are being written the list waits: it is read after the last. */
export function applyOrderFrame(
  client: QueryClient,
  stamp: ScopeStamp,
  frame: AccountFrame,
): void {
  if (
    frame.op === "so" &&
    client.isMutating({ mutationKey: orderKey(stamp.userId) }) === 0
  )
    readList(client, stamp);
}

/** Mounted once in the app shell. */
export function useServerOrderBridge(): void {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  useEffect(() => {
    if (!userId) return;
    const stamp = { userId, generation };
    return getGateway().onAccount((frame) =>
      applyOrderFrame(client, stamp, frame),
    );
  }, [client, userId, generation]);
}
