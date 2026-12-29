// TanStack Query layer for direct messages, 1:1 and groups.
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
import { useEffect, useRef } from "react";

import {
  scopeGeneration,
  stampHolds,
  takeStamp,
  useUserId,
} from "../auth/scope.ts";
import { confirmWithUndo } from "../components/confirmedActions.ts";
import { notifyError } from "../components/toasts.ts";
import type { Message } from "../messages/types.ts";
import { isSavedCopy } from "../saved/copy.ts";
import type { ProfileChange } from "../profile/changes.ts";
import * as remote from "./api.ts";
import { lastMessageOf } from "./preview.ts";
import type { Conversation, DirectMessage } from "./types.ts";
import { translate } from "../i18n/catalog.ts";
import { dms } from "../i18n/catalogs/dms.ts";
import { shell } from "../i18n/catalogs/shell.ts";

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
    refetchInterval: (query) => {
      const dm = query.state.data;
      return dm?.kind === "dm" && dm.request && !dm.request.incoming
        ? 15_000
        : false;
    },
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

/** A conversation: the list's or the opened one where there is one, else
 * read now. */
export function ensureDm(
  client: QueryClient,
  stamp: { userId: string; generation: number },
  id: string,
): Promise<Conversation> {
  const listed = client
    .getQueryData<Conversation[]>(dmKeys.list(stamp.userId, stamp.generation))
    ?.find((dm) => dm.id === id);
  if (listed) return Promise.resolve(listed);
  return client.ensureQueryData({
    queryKey: dmKeys.detail(stamp.userId, stamp.generation, id),
    queryFn: ({ signal }) => remote.getDm(id, signal),
    staleTime: STALE_MS,
  });
}

/**
 * The DM list in the server's order (GEL-282): pinned ones first, the most
 * recently pinned first, then the newest message first (the conversation's
 * own start where it has none), then by id. Every client-side change to
 * the list's order goes through here.
 */
function inListOrder(rows: readonly Conversation[]): Conversation[] {
  const pinned = (dm: Conversation) =>
    dm.pinned_at ? Date.parse(dm.pinned_at) : -Infinity;
  const latest = (dm: Conversation) =>
    Date.parse(dm.last_message?.created_at ?? dm.created_at);
  // Two unpinned ones give NaN, which falls through like 0.
  return [...rows].sort(
    (a, b) =>
      pinned(b) - pinned(a) ||
      latest(b) - latest(a) ||
      (a.id < b.id ? -1 : a.id > b.id ? 1 : 0),
  );
}

/** `dm` as the server answered it, opened, in its place in the list; one
 *  the viewer has closed leaves the list (GEL-282). */
function remember(
  client: QueryClient,
  userId: string,
  generation: number,
  dm: Conversation,
): void {
  client.setQueryData<Conversation>(
    dmKeys.detail(userId, generation, dm.id),
    dm,
  );
  client.setQueryData<Conversation[]>(
    dmKeys.list(userId, generation),
    (current) => {
      const others = current?.filter((row) => row.id !== dm.id);
      if (dm.kind === "dm" && dm.closed_at) return others;
      return inListOrder([...(others ?? []), dm]);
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
  const less = (dm: Conversation | undefined): Conversation | undefined =>
    dm?.kind === "dm" &&
    dm.id === channelId &&
    dm.request &&
    !dm.request.incoming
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
  const shown = less(client.getQueryData<Conversation>(detail));
  const rows = client.getQueryData<Conversation[]>(list);
  const listed = rows?.some((dm) => less(dm) !== undefined) ?? false;
  if (shown) client.setQueryData<Conversation>(detail, shown);
  if (rows && listed)
    client.setQueryData<Conversation[]>(
      list,
      rows.map((dm) => less(dm) ?? dm),
    );
  if (shown) void client.invalidateQueries({ queryKey: detail, exact: true });
  if (listed) void client.invalidateQueries({ queryKey: list, exact: true });
}

/** The DM with `profile`'s person, in the list and opened, shows their
 * name and picture (GEL-278), and in a 1:1 DM they are not blocked in
 * their status (GEL-111), gone once it ended. */
export function applyPeerProfile(
  client: QueryClient,
  userId: string,
  generation: number,
  profile: ProfileChange,
): void {
  const theirs = (dm: Conversation) =>
    dm.kind === "dm"
      ? dm.peer.id === profile.user_id
      : dm.members.some((member) => member.id === profile.user_id);
  const named = <T extends { id: string }>(person: T): T =>
    person.id === profile.user_id
      ? {
          ...person,
          name: profile.name,
          avatar_url: profile.avatar_url,
          name_font: profile.name_font,
          name_color: profile.name_color,
          avatar_decoration: profile.avatar_decoration,
          accent_color: profile.accent_color,
          tag: profile.tag,
        }
      : person;
  const patched = (dm: Conversation): Conversation =>
    dm.kind === "dm"
      ? {
          ...dm,
          peer: dm.blocked
            ? { ...named(dm.peer), tag: null }
            : {
                ...named(dm.peer),
                status_text: profile.status_text ?? undefined,
                status_emoji: profile.status_emoji,
              },
        }
      : { ...dm, members: dm.members.map(named) };
  const list = dmKeys.list(userId, generation);
  const rows = client.getQueryData<Conversation[]>(list);
  if (rows?.some(theirs))
    client.setQueryData<Conversation[]>(
      list,
      rows.map((dm) => (theirs(dm) ? patched(dm) : dm)),
    );
  for (const query of client
    .getQueryCache()
    .findAll({ queryKey: [...dmKeys.all(userId, generation), "detail"] })) {
    const dm = query.state.data as Conversation | undefined;
    if (dm && theirs(dm)) client.setQueryData(query.queryKey, patched(dm));
  }
}

/** Puts `change`, from an event, into the list: at once, and again into the
 *  answer of a read already on its way, which the server may have written
 *  before (GEL-746). */
function patchList(
  client: QueryClient,
  list: readonly unknown[],
  change: (rows: Conversation[]) => Conversation[] | undefined,
): void {
  const query = client
    .getQueryCache()
    .find<Conversation[]>({ queryKey: list, exact: true });
  if (!query) return;
  const apply = () => {
    const changed = query.state.data && change(query.state.data);
    if (changed) client.setQueryData<Conversation[]>(list, changed);
  };
  apply();
  if (query.state.fetchStatus !== "idle")
    query.promise?.then(apply, () => undefined);
}

/**
 * A message `channelId` got, as this viewer received it (GEL-279): its row
 * in the list shows it and moves up to where the server would put it, the
 * top or, unpinned, below the pinned ones (GEL-282). One older than the
 * row's last message changes nothing.
 */
export function applyDmMessageCreated(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
  message: Message,
): void {
  patchList(client, dmKeys.list(userId, generation), (rows) => {
    const row = rows.find((dm) => dm.id === channelId);
    if (!row) return undefined;
    const last = row.last_message;
    if (
      last &&
      last.id !== message.id &&
      Date.parse(last.created_at) > Date.parse(message.created_at)
    )
      return undefined;
    return inListOrder(
      rows.map((dm) =>
        dm === row ? { ...row, last_message: lastMessageOf(message) } : dm,
      ),
    );
  });
}

/** An edit of the row's last message shows in the list (GEL-279). */
export function applyDmMessageEdited(
  client: QueryClient,
  userId: string,
  generation: number,
  channelId: string,
  message: Message,
): void {
  patchList(client, dmKeys.list(userId, generation), (rows) => {
    const row = rows.find((dm) => dm.id === channelId);
    const last = row?.last_message;
    if (!last || last.id !== message.id) return undefined;
    const { excerpt, kind } = lastMessageOf(message);
    return rows.map((dm) =>
      dm === row ? { ...dm, last_message: { ...last, excerpt, kind } } : dm,
    );
  });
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
    .getQueryData<Conversation[]>(list)
    ?.find((dm) => dm.id === channelId);
  if (row?.last_message?.id === messageId)
    void client.invalidateQueries({ queryKey: list, exact: true });
}

export function findCachedDm(
  client: QueryClient,
  userId: string,
  peerId: string,
): DirectMessage | undefined {
  const list = client.getQueryData<Conversation[]>(
    dmKeys.list(userId, scopeGeneration()),
  );
  return list?.find(
    (dm): dm is DirectMessage => dm.kind === "dm" && dm.peer.id === peerId,
  );
}

/**
 * Commit an opened DM only while `stamp` is still the signed-in user.
 * A late POST from the previous account must not fill the next cache.
 */
export function cacheOpenedDm(
  client: QueryClient,
  stamp: { userId?: string; generation?: number } | undefined,
  dm: Conversation,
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
 * Opened while closed, from a link or a search hit, a DM is back in the
 * list (GEL-282): `dm` is the one on screen, as the server last said. One
 * closed elsewhere while it is on screen stays closed.
 */
export function useReopenClosedDm(dm: Conversation | undefined): void {
  const reopen = useOpenDm().mutate;
  const seen = useRef<string | null>(null);
  useEffect(() => {
    if (!dm || seen.current === dm.id) return;
    seen.current = dm.id;
    if (dm.kind === "dm" && dm.closed_at) reopen(dm.peer.id);
  }, [dm, reopen]);
}

/** Pins a DM to the top of the list or lets it go back among the others
 *  (GEL-282); the list shows the server's answer. */
export function usePinDm() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, pin }: { id: string; pin: boolean }) =>
      pin ? remote.pinDm(id) : remote.unpinDm(id),
    onMutate: () => takeStamp(),
    onSuccess: (dm, _change, stamp) => cacheOpenedDm(client, stamp, dm),
    onError: (error, _change, stamp) => {
      if (!stampHolds(stamp)) return;
      notifyError(error, translate(shell, "rowMenu.notSaved"));
    },
  });
}

/**
 * Closes a DM (GEL-282): its row leaves the list at once and comes back if
 * the server refuses. Then "Unterhaltung geschlossen" with "Rückgängig",
 * which opens it again in its place, pinned if it was. Resolves once the
 * row is gone.
 */
export function useCloseDm() {
  const client = useQueryClient();
  return async (dm: DirectMessage): Promise<void> => {
    const stamp = takeStamp();
    if (!stamp) return;
    const list = dmKeys.list(stamp.userId, stamp.generation);
    const detail = dmKeys.detail(stamp.userId, stamp.generation, dm.id);
    // A list read still on its way would bring the row back.
    await client.cancelQueries({ queryKey: list, exact: true });
    if (!stampHolds(stamp)) return;
    // That read may have been the one to replace what this device kept.
    const before = client.getQueryState(list);
    const readSavedList = () => {
      if (before && isSavedCopy(before))
        void client.invalidateQueries({ queryKey: list, exact: true });
    };
    const shown = client.getQueryData<DirectMessage>(detail);
    client.setQueryData<Conversation[]>(list, (rows) =>
      rows?.filter((row) => row.id !== dm.id),
    );
    // Opened again from a link or a search hit, it is reopened.
    if (shown)
      client.setQueryData<DirectMessage>(detail, {
        ...shown,
        closed_at: new Date().toISOString(),
      });
    void remote.closeDm(dm.id).then(
      () => {
        if (!stampHolds(stamp)) return;
        readSavedList();
        confirmWithUndo(translate(dms, "row.closed"), async () => {
          const opened = await remote.openDm(dm.peer.id);
          cacheOpenedDm(client, stamp, opened);
        });
      },
      (error: unknown) => {
        if (!stampHolds(stamp)) return;
        remember(client, stamp.userId, stamp.generation, dm);
        readSavedList();
        if (shown) client.setQueryData<Conversation>(detail, shown);
        notifyError(error, translate(dms, "row.notClosed"));
      },
    );
  };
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
  client.setQueryData<Conversation[]>(
    dmKeys.list(userId, generation),
    (current) => current?.filter((dm) => dm.id !== id),
  );
}
