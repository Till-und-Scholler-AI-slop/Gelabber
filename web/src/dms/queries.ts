// TanStack Query layer for 1:1 DMs.
//
// Feel rule: opening an already-known DM is a cache hit and navigates in
// the same frame. The first open waits on POST /api/dms (idempotent);
// the list is prefetched with the workspace so that path is rare.
//
// Keys include the signed-in user. A response that belongs to someone else
// is ignored, so logout → login cannot show the previous account's DMs.

import {
  useMutation,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";

import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  useUserId,
} from "../auth/scope.ts";
import { notifyError } from "../components/toasts.ts";
import type { Message } from "../messages/types.ts";
import type { ProfileChange } from "../profile/changes.ts";
import * as remote from "./api.ts";
import { lastMessageOf } from "./preview.ts";
import type { DirectMessage } from "./types.ts";
import { translate } from "../i18n/catalog.ts";
import { dms } from "../i18n/catalogs/dms.ts";

export const dmKeys = {
  all: (userId: string, generation: number) =>
    ["user", userId, generation, "dms"] as const,
  list: (userId: string, generation: number) =>
    ["user", userId, generation, "dms", "list"] as const,
  detail: (userId: string, generation: number, id: string) =>
    ["user", userId, generation, "dms", "detail", id] as const,
};

const STALE_MS = 60_000;

export function useDms() {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: dmKeys.list(userId, generation),
    queryFn: ({ signal }) => remote.listDms(signal),
    enabled: userId.length > 0,
    staleTime: STALE_MS,
  });
}

export function useDm(id: string | undefined, enabled = true) {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    queryKey: dmKeys.detail(userId, generation, id ?? ""),
    queryFn: ({ signal }) => remote.getDm(id ?? "", signal),
    enabled: userId.length > 0 && id !== undefined && enabled,
    staleTime: STALE_MS,
    // A sent message request counts down and ends unannounced (#563).
    refetchInterval: (query) =>
      query.state.data?.request && !query.state.data.request.incoming
        ? 15_000
        : false,
    retry: (count, error) =>
      count < 2 &&
      !(
        error instanceof Error &&
        "code" in error &&
        (error.code === "not_found" || error.code === "forbidden")
      ),
  });
}

export function prefetchDms(client: QueryClient, userId: string): void {
  const generation = scopeGeneration();
  void client.prefetchQuery({
    queryKey: dmKeys.list(userId, generation),
    queryFn: ({ signal }) => remote.listDms(signal),
    staleTime: STALE_MS,
  });
}

function remember(
  client: QueryClient,
  userId: string,
  generation: number,
  dm: DirectMessage,
): void {
  client.setQueryData<DirectMessage>(
    dmKeys.detail(userId, generation, dm.id),
    dm,
  );
  client.setQueryData<DirectMessage[]>(
    dmKeys.list(userId, generation),
    (current) => {
      if (!current) return [dm];
      if (current.some((row) => row.id === dm.id)) {
        return current.map((row) => (row.id === dm.id ? dm : row));
      }
      return [dm, ...current];
    },
  );
}

/**
 * A message the server took into the user's own message request counts
 * against it (#563): what may still go drops at once, not with the next
 * poll, and the detail and the list are fetched again to confirm it (a
 * fetch that landed before the answer may hold the new count already). Only
 * for a send the server answered; one that failed was not counted.
 */
export function countRequestSend(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  channelId: string,
): void {
  // Undefined unless `dm` is this channel's outgoing request.
  const less = (dm: DirectMessage | undefined): DirectMessage | undefined =>
    dm?.id === channelId && dm.request && !dm.request.incoming
      ? {
          ...dm,
          request: {
            ...dm.request,
            remaining: Math.max(0, dm.request.remaining - 1),
          },
        }
      : undefined;
  const detail = dmKeys.detail(stamp.userId, stamp.generation, channelId);
  const list = dmKeys.list(stamp.userId, stamp.generation);
  const shown = less(client.getQueryData<DirectMessage>(detail));
  const rows = client.getQueryData<DirectMessage[]>(list);
  const listed = rows?.some((dm) => less(dm) !== undefined) ?? false;
  if (shown) client.setQueryData<DirectMessage>(detail, shown);
  if (rows && listed)
    client.setQueryData<DirectMessage[]>(
      list,
      rows.map((dm) => less(dm) ?? dm),
    );
  if (shown) void client.invalidateQueries({ queryKey: detail, exact: true });
  if (listed) void client.invalidateQueries({ queryKey: list, exact: true });
}

/** The DM with `profile`'s person, in the list and opened, shows their
 * name and picture (GEL-278). */
export function applyPeerProfile(
  client: QueryClient,
  userId: string,
  generation: number,
  profile: ProfileChange,
): void {
  const theirs = (dm: DirectMessage) => dm.peer.id === profile.user_id;
  const patched = (dm: DirectMessage): DirectMessage => ({
    ...dm,
    peer: { ...dm.peer, name: profile.name, avatar_url: profile.avatar_url },
  });
  const list = dmKeys.list(userId, generation);
  const rows = client.getQueryData<DirectMessage[]>(list);
  if (rows?.some(theirs))
    client.setQueryData<DirectMessage[]>(
      list,
      rows.map((dm) => (theirs(dm) ? patched(dm) : dm)),
    );
  for (const query of client
    .getQueryCache()
    .findAll({ queryKey: [...dmKeys.all(userId, generation), "detail"] })) {
    const dm = query.state.data as DirectMessage | undefined;
    if (dm && theirs(dm)) client.setQueryData(query.queryKey, patched(dm));
  }
}

/**
 * A message `channelId` got, as this viewer received it (GEL-279): its row
 * in the list shows it and moves to the top, as the server orders the list
 * by the last message. One older than the row's last message changes
 * nothing.
 */
export function applyDmMessageCreated(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
  message: Message,
): void {
  const list = dmKeys.list(userId, generation);
  const rows = client.getQueryData<DirectMessage[]>(list);
  const row = rows?.find((dm) => dm.id === channelId);
  if (!rows || !row) return;
  const last = row.last_message;
  if (
    last &&
    last.id !== message.id &&
    Date.parse(last.created_at) > Date.parse(message.created_at)
  )
    return;
  client.setQueryData<DirectMessage[]>(list, [
    { ...row, last_message: lastMessageOf(message) },
    ...rows.filter((dm) => dm !== row),
  ]);
}

/** An edit of the row's last message shows in the list (GEL-279). */
export function applyDmMessageEdited(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
  message: Message,
): void {
  const list = dmKeys.list(userId, generation);
  const rows = client.getQueryData<DirectMessage[]>(list);
  const row = rows?.find((dm) => dm.id === channelId);
  const last = row?.last_message;
  if (!rows || !last || last.id !== message.id) return;
  const { excerpt, kind } = lastMessageOf(message);
  client.setQueryData<DirectMessage[]>(
    list,
    rows.map((dm) =>
      dm === row ? { ...dm, last_message: { ...last, excerpt, kind } } : dm,
    ),
  );
}

/** The row's last message was deleted: only the server knows the one
 *  before it, so the list is read again (GEL-279). */
export function applyDmMessageDeleted(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
  messageId: string,
): void {
  const list = dmKeys.list(userId, generation);
  const row = client
    .getQueryData<DirectMessage[]>(list)
    ?.find((dm) => dm.id === channelId);
  if (row?.last_message?.id === messageId)
    void client.invalidateQueries({ queryKey: list, exact: true });
}

export function findCachedDm(
  client: QueryClient,
  userId: string,
  peerId: string,
): DirectMessage | undefined {
  const list = client.getQueryData<DirectMessage[]>(
    dmKeys.list(userId, scopeGeneration()),
  );
  return list?.find((dm) => dm.peer.id === peerId);
}

/**
 * Commit an opened DM only while `stamp` is still the signed-in user.
 * A late POST from the previous account must not fill the next cache.
 */
export function cacheOpenedDm(
  client: QueryClient,
  stamp: { userId?: string; generation?: number } | undefined,
  dm: DirectMessage,
): void {
  if (!stampHolds(stamp)) return;
  remember(client, stamp.userId, stamp.generation, dm);
}

export function useOpenDm() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (userId: string) => remote.openDm(userId),
    onMutate: () => takeStamp(),
    onSuccess: (dm, _userId, stamp) => cacheOpenedDm(client, stamp, dm),
    onError: (error, _userId, stamp) => {
      if (!stampHolds(stamp)) return;
      notifyError(error, translate(dms, "open.failed"));
    },
  });
}

/**
 * Drop a DM the caller can no longer see. `keepDetail` leaves the (failed)
 * detail query alone while a page still observes it — removing it would
 * refetch and 404 again.
 */
export function forgetDm(
  client: QueryClient,
  userId: string,
  id: string,
  options: { keepDetail?: boolean } = {},
): void {
  const generation = scopeGeneration();
  if (!options.keepDetail) {
    client.removeQueries({ queryKey: dmKeys.detail(userId, generation, id) });
  }
  client.setQueryData<DirectMessage[]>(
    dmKeys.list(userId, generation),
    (current) => current?.filter((dm) => dm.id !== id),
  );
}
