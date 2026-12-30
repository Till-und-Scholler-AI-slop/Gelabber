import {
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { api } from "../api/client.ts";
import {
  isReadState,
  isReadSync,
  reportMalformed,
  whole,
  wholeRows,
} from "../api/wire.ts";
import {
  scopeGeneration,
  stampHolds,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import { create } from "zustand";
import { sideViewKeys } from "./sideViews.ts";
import type { Message } from "./types.ts";
import { holdsPosts } from "../servers/holdsPosts.ts";
import { serverKeys } from "../servers/keys.ts";
import type { ServerDetail } from "../servers/types.ts";
import { getGateway, type Gateway } from "../ws/client.ts";
import type { ChatEvent, ReadSync } from "../ws/protocol.ts";
import { closeMessageNotifications } from "../pwa/notifications.ts";
import {
  holdUnread,
  releaseUnreadHold,
  useUnreadHeld,
  viewAtEnd,
} from "./unreadHold.ts";

export type ReadState = {
  channel_id: string;
  server_id: string | null;
  read_message_id: string | null;
  read_at: string | null;
  /** Read position and the membership it belongs to; the newest message
   * when the counts were taken. */
  read_order: number | null;
  membership_at: string;
  latest_order: number | null;
  unread_count: number;
  /** Unread messages that mention the user. */
  mention_count: number;
  /** Effective notification level of the conversation (notifyLevel.ts). */
  level?: "all" | "mentions" | "none";
  /** A mute of the conversation, its category or its server; see `muted_until`. */
  muted?: boolean;
  /** When that mute ends; null while muted: until turned back on. */
  muted_until?: string | null;
  /** The server's setting ignores `@everyone` and `@here` (GEL-207):
   * only a personal mention counts (mentions.ts `countsAsMention`). */
  suppress_everyone: boolean;
  /** The user has not confirmed the content warning of the channel or its
   * server yet (GEL-264): previews leave its messages out. */
  content_hidden: boolean;
  /** The rows of the forum posts the user follows (GEL-272): the forum, whose
   * level and mute hold, and the post's title. Every unread reply counts in
   * `mention_count`. */
  forum_id?: string;
  title?: string;
  following?: boolean;
};
export const readKey = (stamp: ScopeStamp) =>
  ["user", stamp.userId, stamp.generation, "unread"] as const;
const readRows = (value: unknown) =>
  wholeRows(value, isReadState, "read state");
const readRow = (value: unknown) => whole(value, isReadState, "read state");
export const listReadState = (signal?: AbortSignal) =>
  api<unknown>("/messages/unread", { signal }).then(readRows);
/** Most conversations the server takes in one `channels`. */
const CHANNELS_LIMIT = 50;
/** The rows of these conversations; one the user does not see has none. A
 * server before v0.34 answers every row; the filter: remove in v0.35. */
const listChannelsReadState = (ids: ReadonlySet<string>) =>
  api<unknown>(`/messages/unread?channels=${[...ids].join(",")}`)
    .then(readRows)
    .then((rows) => rows.filter((row) => ids.has(row.channel_id)));
/** The rows of everything but one server. A server before v0.34 answers every
 * row; the filter: remove in v0.35. */
const listOtherServersReadState = (server: string) =>
  api<unknown>(`/messages/unread?except_server=${server}`)
    .then(readRows)
    .then((rows) => rows.filter((row) => row.server_id !== server));
/** Every text channel of a server read to its newest message (#245). The
 * answer is the rows that moved. */
export const markServerRead = (serverId: string) =>
  api<unknown>(`/servers/${serverId}/read`, { method: "PUT" }).then(readRows);
/** The channels of a category the member sees (GEL-171), likewise. */
export const markCategoryRead = (categoryId: string) =>
  api<unknown>(`/categories/${categoryId}/read`, { method: "PUT" }).then(
    readRows,
  );
/** The followed posts of a forum (GEL-272), likewise. */
export const markForumRead = (forumId: string) =>
  api<unknown>(`/forums/${forumId}/read`, { method: "PUT" }).then(readRows);
/** One conversation up to its newest message, wherever the view is. */
export const markChannelRead = (channelId: string) =>
  api<unknown>(`/channels/${channelId}/read`, { method: "PUT", body: {} }).then(
    readRow,
  );
/** Everything, or only the direct messages. */
export const markAllRead = (scope: "all" | "dms") =>
  api<unknown>("/messages/read-all", { method: "PUT", body: { scope } }).then(
    readRows,
  );
export const markRead = (channelId: string, messageId: string) =>
  api<unknown>(`/channels/${channelId}/read`, {
    method: "PUT",
    body: { message_id: messageId },
  }).then(readRow);
/** The conversation unread again from `messageId` on (GEL-225). */
export const markUnread = (channelId: string, messageId: string) =>
  api<unknown>(`/channels/${channelId}/unread`, {
    method: "PUT",
    body: { message_id: messageId },
  }).then(readRow);

/** A conversation's read position as "Rückgängig" puts it back; `null`
 * for none. */
export type ReadPosition = { channel_id: string; read_order: number | null };
/** Puts back the read positions a mark read moved. */
export type UndoRead = () => Promise<void>;
/** At most this many positions per `read-restore`. */
const RESTORE_LIMIT = 500;
/** The answer is the rows that moved. */
const restoreRead = (positions: ReadPosition[]) =>
  api<unknown>("/messages/read-restore", {
    method: "PUT",
    body: { positions },
  }).then(readRows);

const readingView = create<{
  channel: string | null;
  stamp: ScopeStamp | null;
}>(() => ({ channel: null, stamp: null }));
export function useReadingChannel(): string | null {
  // The answer, not the view: that is a new object on every update, and
  // every badge listens here.
  return readingView((view) =>
    view.stamp && stampHolds(view.stamp) ? view.channel : null,
  );
}

/** The newest successful unread snapshot of a scope: its request number and
 * when it was asked for. A snapshot asked for after an event already counts
 * it; no second one is needed. Request numbers instead of wall-clock times:
 * they never tie and do not move when the system clock is set back. */
type Snapshot = { request: number; at: number };
let snapshotRequests = 0;
const snapshots = new Map<string, Snapshot>();
const snapshotSlot = (stamp: ScopeStamp) =>
  `${stamp.userId}:${stamp.generation}`;
const NO_SNAPSHOT: Snapshot = { request: 0, at: -Infinity };
const latestSnapshot = (stamp: ScopeStamp) =>
  snapshots.get(snapshotSlot(stamp)) ?? NO_SNAPSHOT;
/** Focus and the poll refresh only a snapshot at least this old. */
const SNAPSHOT_FRESH_MS = 10_000;
/** Events ask for their channels alone only while the newest snapshot is
 * younger than this. A hidden tab does not poll and gets no events of the
 * servers that are not open; their badges come from the snapshot. */
const SNAPSHOT_HOLDS_MS = 60_000;
/** Servers that are not open send no message events: their badges and
 * mentions come from this poll alone. */
const POLL_MS = 15_000;
/** The poll leaves out the server whose events all come here, until the
 * newest whole snapshot is this old: every fourth time. */
const WHOLE_SNAPSHOT_MS = 50_000;

/** Someone else joined, left or changed their profile: no unread row
 * depends on it. What a role, a kick or a deleted account changes comes with
 * other events. */
function leavesUnreadAlone({ c, i, d }: ChatEvent, userId: string): boolean {
  if (c || !i || i === userId) return false;
  if (d === null || typeof d !== "object" || !("k" in d)) return false;
  return d.k === "j" || d.k === "l" || d.k === "m";
}

export const readStateOptions = (stamp: ScopeStamp) => ({
  queryKey: readKey(stamp),
  // The request's number and monotonic start time, recorded only once it
  // succeeded: a failed or aborted snapshot covers nothing.
  queryFn: async ({ signal }: { signal: AbortSignal }) => {
    const asked = { request: ++snapshotRequests, at: performance.now() };
    const snapshot = await listReadState(signal);
    const slot = snapshotSlot(stamp);
    const latest = snapshots.get(slot);
    if (!latest || asked.request > latest.request) snapshots.set(slot, asked);
    return snapshot;
  },
  staleTime: 15_000,
  retry: false,
  // attachReadRecovery refreshes on focus, unless a snapshot is still fresh.
  refetchOnWindowFocus: false,
});

export function useReadState() {
  const userId = useUserId();
  const generation = scopeGeneration();
  return useQuery({
    ...readStateOptions({ userId, generation }),
    enabled: Boolean(userId),
  });
}

/** REST snapshots are private. Refresh for deltas, gap recovery and other devices. */
export function attachReadRecovery(
  client: QueryClient,
  stamp: ScopeStamp,
  gateway: Gateway,
): () => void {
  let active = true;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let maxTimer: ReturnType<typeof setTimeout> | undefined;
  const waiting = new Map<string, () => void>();
  const invalidate = (queryKey: readonly unknown[]) => {
    for (const query of client.getQueryCache().findAll({ queryKey })) {
      if (query.state.fetchStatus === "idle" || waiting.has(query.queryHash))
        continue;
      const stop = client.getQueryCache().subscribe((event) => {
        if (
          event.query !== query ||
          (event.type !== "removed" && query.state.fetchStatus !== "idle")
        )
          return;
        stop();
        waiting.delete(query.queryHash);
        if (event.type !== "removed" && active && stampHolds(stamp))
          void client.invalidateQueries(
            { queryKey: query.queryKey, exact: true },
            { cancelRefetch: false },
          );
      });
      waiting.set(query.queryHash, stop);
    }
    void client.invalidateQueries({ queryKey }, { cancelRefetch: false });
  };
  const invalidateWorkflows = (channel?: string) => {
    for (const key of sideViewKeys(stamp, channel)) invalidate(key);
  };
  // The newest request number when the whole state was last asked for. Until
  // a later snapshot is in, however that request ends, one is owed: no
  // answer about some channels may stand in for it.
  let owed = -1;
  const readAll = () => {
    owed = snapshotRequests;
    invalidate(readKey(stamp));
  };
  // Conversations with events whose rows are still to be asked for, while
  // `counting` says that a request for others is on its way.
  const uncounted = new Set<string>();
  let counting = false;
  const cachedRows = () =>
    new Map(
      client
        .getQueryData<ReadState[]>(readKey(stamp))
        ?.map((row) => [row.channel_id, row]),
    );
  /** Reads the rows of `uncounted` into the snapshot, or a new snapshot
   * where that cannot be right. */
  const recount = async (): Promise<void> => {
    if (counting || uncounted.size === 0) return;
    const ids = new Set(uncounted);
    uncounted.clear();
    const before = cachedRows();
    const snapshot = latestSnapshot(stamp);
    if (
      ids.size > CHANNELS_LIMIT ||
      [...ids].some((id) => !before.has(id)) ||
      performance.now() - snapshot.at >= SNAPSHOT_HOLDS_MS ||
      snapshot.request <= owed ||
      // A snapshot on its way may be older than the event and would undo it.
      client.getQueryState(readKey(stamp))?.fetchStatus !== "idle"
    )
      return readAll();
    const asked = snapshotRequests;
    counting = true;
    const rows = await listChannelsReadState(ids).catch(() => []);
    counting = false;
    if (!active || !stampHolds(stamp)) return;
    if (latestSnapshot(stamp).request <= asked) {
      // Gone, out of sight, or the request failed; or the user left and
      // came back, and every row of that server is from before.
      if (
        rows.length < ids.size ||
        rows.some(
          (row) =>
            before.get(row.channel_id)?.membership_at !== row.membership_at,
        )
      ) {
        uncounted.clear();
        return readAll();
      }
      // A row that changed meanwhile, read here or marked unread, may be
      // newer than the answer: it is asked for again.
      const now = cachedRows();
      const current = new Map(
        rows
          .filter(({ channel_id: id }) => now.get(id) === before.get(id))
          .map((row) => [row.channel_id, row]),
      );
      for (const id of ids) if (!current.has(id)) uncounted.add(id);
      client.setQueryData<ReadState[]>(readKey(stamp), (cached) =>
        cached?.map((row) => current.get(row.channel_id) ?? row),
      );
    }
    return recount();
  };
  const channels = new Set<string>();
  // Side views of every channel; the whole unread state.
  let all = false;
  let whole = false;
  // The newest request number when the latest event of the pending batch
  // arrived. Only a snapshot asked for after that has every event of it.
  let since: number | undefined;
  const refresh = (channelId?: string, unread = true) => {
    if (!active || !stampHolds(stamp)) return;
    if (channelId) channels.add(channelId);
    else all = true;
    if (unread) {
      whole ||= !channelId;
      since = snapshotRequests;
    }
    clearTimeout(timer);
    const flush = () => {
      clearTimeout(timer);
      clearTimeout(maxTimer);
      maxTimer = undefined;
      if (!active || !stampHolds(stamp)) return;
      // What came until now is read with the rest once that is over.
      if (gateway.catchingUp) return;
      const pending = all ? [undefined] : [...channels];
      const read = whole ? "all" : [...channels];
      all = whole = false;
      channels.clear();
      const covered =
        since !== undefined && latestSnapshot(stamp).request > since;
      since = undefined;
      // WS frames arrive in separate tasks. A trailing debounce coalesces
      // replay bursts without repeatedly aborting SQL or paginated searches.
      // A snapshot asked for after the latest of them already has them all.
      if (!covered) {
        if (read === "all") readAll();
        else {
          read.forEach((id) => uncounted.add(id));
          void recount();
        }
      }
      pending.forEach(invalidateWorkflows);
    };
    timer = setTimeout(flush, 750);
    maxTimer ??= setTimeout(flush, 5_000);
  };
  // Focus and visibility catch what other devices did. A snapshot
  // younger than that already has it: clicking back into the window must
  // not ask again right away, only once that snapshot has aged.
  let deferred: ReturnType<typeof setTimeout> | undefined;
  const focus = () => {
    if (!active || document.visibilityState !== "visible") return;
    const age = performance.now() - latestSnapshot(stamp).at;
    if (age >= SNAPSHOT_FRESH_MS) {
      clearTimeout(deferred);
      deferred = undefined;
      refresh();
    } else if (deferred === undefined) {
      const after = snapshotRequests;
      deferred = setTimeout(() => {
        deferred = undefined;
        if (!active || !stampHolds(stamp)) return;
        if (document.visibilityState !== "visible") return;
        // A snapshot asked for after the focus already has the unread
        // state; searches and contexts still need their refresh. Without
        // this, snapshots arriving less than 10 s apart re-defer forever.
        if (latestSnapshot(stamp).request > after) invalidateWorkflows();
        else focus();
      }, SNAPSHOT_FRESH_MS - age);
    }
  };
  // The newest request number when a channel of a server was first followed.
  // What was written there before is in no event: only a snapshot asked for
  // later has it. A bridge attached later than that does not know when.
  const attached = snapshotRequests;
  const followedSince = new Map<string, number>();
  /** The server with the most conversations, all of them followed without a
   * hole since before the newest snapshot. A forum has no messages itself. */
  const followedServer = (): string | undefined => {
    if (gateway.status !== "open") return undefined;
    const servers = new Map<string, ReadState[]>();
    for (const row of client.getQueryData<ReadState[]>(readKey(stamp)) ?? []) {
      if (row.server_id === null) continue;
      const rows = servers.get(row.server_id);
      if (rows) rows.push(row);
      else servers.set(row.server_id, [row]);
    }
    const read = latestSnapshot(stamp).request;
    let most: string | undefined;
    for (const [server, rows] of servers) {
      if (read <= (followedSince.get(server) ?? attached)) continue;
      if (!gateway.follows({ s: server })) continue;
      const channels = client.getQueryData<ServerDetail>(
        serverKeys.detail(stamp.userId, stamp.generation, server),
      )?.channels;
      const followed = rows.every(
        ({ channel_id: id }) =>
          gateway.follows({ s: server, c: id }) ||
          channels?.some((c) => c.id === id && holdsPosts(c.kind)),
      );
      if (followed && rows.length > (servers.get(most ?? "")?.length ?? 0))
        most = server;
    }
    return most;
  };
  /** Reads the rows of every other server and of the direct messages into
   * the snapshot. */
  const readOthers = async (server: string): Promise<void> => {
    const before = cachedRows();
    const asked = snapshotRequests;
    const rows = await listOtherServersReadState(server).catch(() => null);
    if (!active || !stampHolds(stamp)) return;
    if (latestSnapshot(stamp).request > asked) return;
    if (!rows) return readAll();
    const answer = new Map(rows.map((row) => [row.channel_id, row]));
    const now = cachedRows();
    const kept = [...now.values()].flatMap((row) => {
      if (row.server_id === server) return [row];
      const next = answer.get(row.channel_id);
      if (before.get(row.channel_id) === row) return next ? [next] : [];
      // Changed meanwhile, as in `recount`.
      uncounted.add(row.channel_id);
      return [row];
    });
    const added = rows.filter((row) => !now.has(row.channel_id));
    client.setQueryData<ReadState[]>(readKey(stamp), [...kept, ...added]);
    return recount();
  };
  const poll = () => {
    if (!active || document.visibilityState !== "visible") return;
    const snapshot = latestSnapshot(stamp);
    const server = followedServer();
    if (
      server === undefined ||
      performance.now() - snapshot.at >= WHOLE_SNAPSHOT_MS ||
      snapshot.request <= owed ||
      client.getQueryState(readKey(stamp))?.fetchStatus !== "idle"
    )
      return focus();
    void readOthers(server);
    invalidateWorkflows();
  };
  const cleanup = [
    gateway.onFresh(({ s, c }) => {
      if (c) followedSince.set(s, snapshotRequests);
    }),
    gateway.onEvent((event) =>
      refresh(event.c, !leavesUnreadAlone(event, stamp.userId)),
    ),
    gateway.onCaughtUp(() => refresh()),
    gateway.onGap(() => refresh()),
    gateway.onResync(() => refresh()),
    gateway.onDm(() => refresh()),
    // Read on another device or tab (#244): the badge and the notification
    // go here too, without waiting for the next snapshot. One on its way may
    // be from before and put the old position back: these are asked again.
    gateway.onAccount((frame) => {
      // Who is blocked mentions nobody.
      if (frame.op === "bl") refresh();
      if (frame.op !== "rd") return;
      const rows = wholeSyncRows(frame.d);
      const reading =
        client.getQueryState(readKey(stamp))?.fetchStatus !== "idle";
      applyReadSync(client, stamp, rows);
      if (reading) rows.forEach((row) => refresh(row.channel_id));
    }),
  ];
  window.addEventListener("focus", focus);
  document.addEventListener("visibilitychange", focus);
  const polling = window.setInterval(poll, POLL_MS);
  return () => {
    active = false;
    cleanup.forEach((fn) => fn());
    clearTimeout(timer);
    clearTimeout(maxTimer);
    clearTimeout(deferred);
    waiting.forEach((stop) => stop());
    window.clearInterval(polling);
    window.removeEventListener("focus", focus);
    document.removeEventListener("visibilitychange", focus);
  };
}

export async function refreshReadState(
  client: QueryClient,
  stamp: ScopeStamp,
): Promise<void> {
  if (!stampHolds(stamp)) return;
  // Cancel a snapshot started before the write/event, including an initial read.
  await client.cancelQueries({ queryKey: readKey(stamp), exact: true });
  if (!stampHolds(stamp)) return;
  await client.invalidateQueries({ queryKey: readKey(stamp), exact: true });
}

export async function refreshChatWorkflows(
  client: QueryClient,
  stamp: ScopeStamp,
  channelId?: string,
): Promise<void> {
  if (!stampHolds(stamp)) return;
  const views = sideViewKeys(stamp, channelId);
  await Promise.all(
    views.map((queryKey) => client.cancelQueries({ queryKey })),
  );
  if (!stampHolds(stamp)) return;
  await Promise.all([
    refreshReadState(client, stamp),
    ...views.map((queryKey) => client.invalidateQueries({ queryKey })),
  ]);
}

export function useReadBridge() {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  useReadState();
  useEffect(() => {
    if (!userId) return;
    const stamp = { userId, generation };
    const gateway = getGateway();
    const stopRecovery = attachReadRecovery(client, stamp, gateway);
    const stopSync = gateway.onAccount((frame) => {
      if (frame.op === "fp") void refreshReadState(client, stamp);
    });
    return () => {
      stopRecovery();
      stopSync();
    };
  }, [client, userId, generation]);
}

type Position = Pick<
  ReadState,
  "read_order" | "membership_at" | "latest_order"
>;
const order = (value: number | null) => value ?? -Infinity;

/** How `next` relates to `current`, ordered as the server orders cursors:
 * a newer membership wins, then the further position, then the later count. */
function compare(next: Position, current: Position): number {
  const joined =
    Date.parse(next.membership_at) - Date.parse(current.membership_at);
  if (joined) return joined;
  if (order(next.read_order) !== order(current.read_order))
    return order(next.read_order) > order(current.read_order) ? 1 : -1;
  return order(next.latest_order) >= order(current.latest_order) ? 0 : -1;
}

/** The whole rows of a read-sync frame; the others are reported and left
 *  out. */
function wholeSyncRows(value: unknown): ReadSync[] {
  if (!Array.isArray(value)) {
    reportMalformed("read sync", value);
    return [];
  }
  return value.filter((row): row is ReadSync => {
    if (isReadSync(row)) return true;
    reportMalformed("read sync", row);
    return false;
  });
}

/** Read positions from elsewhere into the cached rows. Forward only, except
 * a `rewound` row: a row this window already has further along stays;
 * settings stay as cached.
 * When the cached row counted messages the frame did not know yet, the
 * position is taken and the counts are asked for again. */
export function applyReadSync(
  client: QueryClient,
  stamp: ScopeStamp,
  rows: readonly ReadSync[],
): void {
  if (!stampHolds(stamp) || rows.length === 0) return;
  const byChannel = new Map(rows.map((row) => [row.channel_id, row]));
  let recount = false;
  // A stale row, or one counted before messages this window knows, closes
  // no notifications: one of those newer messages may still be unread.
  const keepOpen = new Set<string>();
  client.setQueryData<ReadState[]>(readKey(stamp), (cached) =>
    cached?.map((current) => {
      const next = byChannel.get(current.channel_id);
      if (!next) return current;
      if (!next.rewound && compare(next, current) < 0) {
        keepOpen.add(next.channel_id);
        return current;
      }
      if (order(current.latest_order) > order(next.latest_order)) {
        recount = true;
        keepOpen.add(next.channel_id);
      }
      return {
        ...current,
        read_message_id: next.read_message_id,
        read_at: next.read_at,
        read_order: next.read_order,
        membership_at: next.membership_at,
        latest_order: next.latest_order,
        unread_count: next.unread_count,
        mention_count: next.mention_count,
      };
    }),
  );
  if (recount) void refreshReadState(client, stamp);
  for (const row of rows)
    if (row.unread_count === 0 && !keepOpen.has(row.channel_id))
      void closeMessageNotifications({
        user: stamp.userId,
        channelId: row.channel_id,
      });
}

/** Rows a write of this window answered with. A snapshot asked for before
 * the write may still count them: it is asked again once the write is in. */
async function applyAnswer(
  client: QueryClient,
  stamp: ScopeStamp,
  rows: readonly ReadSync[],
): Promise<void> {
  const inFlight =
    client.getQueryState(readKey(stamp))?.fetchStatus === "fetching";
  await client.cancelQueries({ queryKey: readKey(stamp), exact: true });
  applyReadSync(client, stamp, rows);
  if (inFlight)
    void client.invalidateQueries(
      { queryKey: readKey(stamp), exact: true },
      { cancelRefetch: false },
    );
}

/** Where the moved conversations were before: the cached position, or none
 * when the membership changed since. Uncached ones are not put back. */
function previousPositions(
  before: readonly ReadState[],
  moved: readonly ReadState[],
): ReadPosition[] {
  const cached = new Map(before.map((row) => [row.channel_id, row]));
  return moved.flatMap((row) => {
    const was = cached.get(row.channel_id);
    if (!was) return [];
    const read_order =
      Date.parse(was.membership_at) === Date.parse(row.membership_at)
        ? was.read_order
        : null;
    return read_order === row.read_order
      ? []
      : [{ channel_id: row.channel_id, read_order }];
  });
}

/** "Als gelesen markieren" for a server, a category, a conversation, a forum, or everything /
 * all DMs. Ends the unread hold of what it read; resolves to its undo. */
export function useMarkManyRead() {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  return async (
    what:
      | { server: string }
      | { category: string }
      | { channel: string }
      | { forum: string }
      | { all: "all" | "dms" },
  ): Promise<UndoRead> => {
    const stamp = { userId, generation };
    const before = client.getQueryData<ReadState[]>(readKey(stamp)) ?? [];
    const rows =
      "server" in what
        ? await markServerRead(what.server)
        : "category" in what
          ? await markCategoryRead(what.category)
          : "channel" in what
            ? [await markChannelRead(what.channel)]
            : "forum" in what
              ? await markForumRead(what.forum)
              : await markAllRead(what.all);
    await applyAnswer(client, stamp, rows);
    for (const row of rows) releaseUnreadHold(row.channel_id);
    const positions = previousPositions(before, rows);
    return async () => {
      for (let at = 0; at < positions.length; at += RESTORE_LIMIT) {
        const restored = await restoreRead(
          positions.slice(at, at + RESTORE_LIMIT),
        );
        await applyAnswer(
          client,
          stamp,
          restored.map((row) => ({ ...row, rewound: true })),
        );
      }
    };
  };
}

/** "Als ungelesen markieren": the conversation from `messageId` on, held
 * unread while it stays open (unreadHold.ts). */
export function useMarkUnread() {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  return async (channelId: string, messageId: string): Promise<void> => {
    const stamp = { userId, generation };
    holdUnread(channelId);
    const row = await markUnread(channelId, messageId).catch((error) => {
      releaseUnreadHold(channelId);
      throw error;
    });
    await applyAnswer(client, stamp, [{ ...row, rewound: true }]);
  };
}

/** Apply an acknowledged read row without losing a refresh other channels need. */
export async function applyMarkedRead(
  client: QueryClient,
  stamp: ScopeStamp,
  channelId: string,
  row: ReadState,
): Promise<void> {
  const queryKey = readKey(stamp);
  if (!client.getQueryData(queryKey)) {
    // Let the initial unread snapshot finish instead of repeatedly
    // cancelling it as new visible messages are marked read.
    void client.invalidateQueries(
      { queryKey, exact: true },
      { cancelRefetch: false },
    );
    return;
  }
  // A snapshot started before the write may still report this channel as
  // unread. Cancel it, but refetch afterwards: it may carry other channels'
  // unread deltas that a debounced refresh asked for.
  const inFlight = client.getQueryState(queryKey)?.fetchStatus === "fetching";
  await client.cancelQueries({ queryKey, exact: true });
  if (!stampHolds(stamp)) return;
  client.setQueryData<ReadState[]>(queryKey, (rows) =>
    rows?.map((current) => (current.channel_id === channelId ? row : current)),
  );
  if (inFlight)
    void client.invalidateQueries(
      { queryKey, exact: true },
      { cancelRefetch: false },
    );
}

export function mayMarkRead(
  atLatest: boolean,
  ready: boolean,
  visible: boolean,
  focused: boolean,
): boolean {
  return atLatest && ready && visible && focused;
}

export function useMarkRead(
  channelId: string,
  messageId: string | undefined,
  atLatest: boolean,
  ready: boolean,
) {
  const client = useQueryClient();
  const userId = useUserId();
  const generation = scopeGeneration();
  const [error, setError] = useState(false);
  const [retry, setRetry] = useState(0);
  // Marked unread here: not read again while open (unreadHold.ts), and
  // leaving the pane ends the hold.
  const held = useUnreadHeld(channelId);
  useEffect(() => viewAtEnd(channelId, atLatest), [channelId, atLatest, held]);
  useEffect(() => () => releaseUnreadHold(channelId), [channelId]);
  useEffect(() => {
    const stamp = { userId, generation };
    const update = () =>
      readingView.setState({
        channel:
          userId &&
          !error &&
          !held &&
          mayMarkRead(
            atLatest,
            ready,
            document.visibilityState === "visible",
            document.hasFocus(),
          )
            ? channelId
            : null,
        stamp,
      });
    update();
    window.addEventListener("focus", update);
    window.addEventListener("blur", update);
    document.addEventListener("visibilitychange", update);
    return () => {
      window.removeEventListener("focus", update);
      window.removeEventListener("blur", update);
      document.removeEventListener("visibilitychange", update);
      if (readingView.getState().stamp === stamp)
        readingView.setState({ channel: null, stamp: null });
    };
  }, [userId, generation, channelId, atLatest, ready, error, held]);
  useEffect(() => {
    if (!userId || !messageId) return;
    let active = true,
      running = false,
      done = false;
    const stamp = { userId, generation };
    const attempt = () => {
      if (
        !active ||
        running ||
        done ||
        held ||
        !stampHolds(stamp) ||
        !mayMarkRead(
          atLatest,
          ready,
          document.visibilityState === "visible",
          document.hasFocus(),
        )
      )
        return;
      running = true;
      void markRead(channelId, messageId)
        .then(async (row) => {
          if (!active || !stampHolds(stamp)) return;
          done = true;
          setError(false);
          await applyMarkedRead(client, stamp, channelId, row);
        })
        .catch(() => {
          if (active && stampHolds(stamp)) setError(true);
        })
        .finally(() => {
          running = false;
        });
    };
    const timer = window.setTimeout(attempt, 600);
    window.addEventListener("focus", attempt);
    document.addEventListener("visibilitychange", attempt);
    return () => {
      active = false;
      window.clearTimeout(timer);
      window.removeEventListener("focus", attempt);
      document.removeEventListener("visibilitychange", attempt);
    };
  }, [
    client,
    userId,
    generation,
    channelId,
    messageId,
    atLatest,
    ready,
    retry,
    held,
  ]);
  return { error, retry: () => setRetry((value) => value + 1) };
}

/** Only rows actually delivered to the view can advance a read boundary. */
export function readBoundary(items: Message[]): Message | undefined {
  return items.reduce<Message | undefined>(
    (latest, row) =>
      row.id.startsWith("tmp:")
        ? latest
        : !latest || (row.created_order ?? 0) >= (latest.created_order ?? 0)
          ? row
          : latest,
    undefined,
  );
}
