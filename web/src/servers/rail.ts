// The account's own arrangement of its servers on the rail: their order
// (GEL-189) and folders (GEL-192). The server list carries it; a change on
// any of the account's devices arrives as the account frame `so`, which reads
// the list again.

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
import { putRail } from "./api.ts";
import { serverKeys } from "./queries.ts";
import { arranged, layoutOf, type RailLayout } from "./railLayout.ts";
import type { Server } from "./types.ts";

/** Whether the server keeps an arrangement: a v0.30 server does not
 * (remove in v0.32). */
export function canArrange(servers: readonly Server[]): boolean {
  return servers.some((server) => server.rail_folder !== undefined);
}

const railKey = (userId: string) => ["servers", "rail", userId];

/** The newest layout that is still being written. */
const newestLayout = (client: QueryClient, userId: string) =>
  client
    .getMutationCache()
    .findAll({ mutationKey: railKey(userId), status: "pending" })
    .at(-1)?.state.variables as RailLayout | undefined;

const listKey = (stamp: ScopeStamp) =>
  serverKeys.list(stamp.userId, stamp.generation);

const readList = (client: QueryClient, stamp: ScopeStamp) =>
  void client.invalidateQueries({ queryKey: listKey(stamp), exact: true });

/**
 * Arranges the servers, shown at once. Changes in a row are written one
 * after another, and one that a later change has overtaken is not written:
 * the later one lists every server too. The list is read again after the
 * last.
 */
export function arrangeRailOptions(client: QueryClient, userId: string) {
  const mutationKey = railKey(userId);
  const last = () => client.isMutating({ mutationKey }) <= 1;
  return mutationOptions({
    mutationKey,
    scope: { id: mutationKey.join("/") },
    mutationFn: async (layout: RailLayout) => {
      const newest = newestLayout(client, userId);
      if (newest === undefined || newest === layout) await putRail(layout);
    },
    onMutate: async (layout) => {
      const stamp = takeStamp();
      if (!stamp) return undefined;
      const queryKey = listKey(stamp);
      // A read under way holds the layout from before.
      await client.cancelQueries({ queryKey, exact: true });
      const before = client.getQueryData<Server[]>(queryKey);
      if (before) client.setQueryData(queryKey, arranged(before, layout));
      return { ...stamp, before: before && layoutOf(before) };
    },
    onError: (error, _layout, ctx) => {
      if (!stampHolds(ctx)) return;
      const { before } = ctx;
      if (before && last())
        client.setQueryData<Server[]>(
          listKey(ctx),
          (servers) => servers && arranged(servers, before),
        );
      notifyError(error, translate(shell, "rail.notSaved"));
    },
    onSettled: (_data, _error, _layout, ctx) => {
      if (stampHolds(ctx) && last()) readList(client, ctx);
    },
  });
}

export function useArrangeRail() {
  const client = useQueryClient();
  const userId = useUserId();
  const { mutate } = useMutation(arrangeRailOptions(client, userId));
  return {
    arrange: mutate,
    /** The layout of `servers` with the changes the page does not show yet:
     * a held key is faster than the page. */
    current: (servers: readonly Server[]): RailLayout => {
      const newest = newestLayout(client, userId);
      return layoutOf(newest ? arranged(servers, newest) : servers);
    },
  };
}

/** What `so` changes in the cache; other frames pass by. While own changes
 * are being written the list waits: it is read after the last. */
export function applyRailFrame(
  client: QueryClient,
  stamp: ScopeStamp,
  frame: AccountFrame,
): void {
  if (
    frame.op === "so" &&
    client.isMutating({ mutationKey: railKey(stamp.userId) }) === 0
  )
    readList(client, stamp);
}

/** Mounted once in the app shell. */
export function useRailBridge(): void {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  useEffect(() => {
    if (!userId) return;
    const stamp = { userId, generation };
    return getGateway().onAccount((frame) =>
      applyRailFrame(client, stamp, frame),
    );
  }, [client, userId, generation]);
}
