// Apply sequenced chat/server events and kick/ban errors to the query
// cache. Message deletes land immediately; the list pin lives in MessagePane.

import {
  useQueryClient,
  type Query,
  type QueryClient,
} from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useRef } from "react";

import { ApiError } from "../api/client.ts";
import { isMember, reportMalformed } from "../api/wire.ts";
import { scopeGeneration, stampHolds, type ScopeStamp } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { isDecoration } from "../components/profileStyle.ts";
import { notify } from "../components/toasts.ts";
import { filled } from "../api/shapes.ts";
import { listDms } from "../dms/api.ts";
import { applyGroupFrame } from "../dms/groupQueries.ts";
import { dmKeys } from "../dms/queries.ts";
import type { Conversation } from "../dms/types.ts";
import { dropPostAuthor, knownPosts } from "../forums/queries.ts";
import { listServers } from "../servers/api.ts";
import { serverKeys } from "../servers/queries.ts";
import {
  applyChannelEvent,
  dropAuthorMessages,
  messageKeys,
  messageQueryOptions,
} from "../messages/queries.ts";
import {
  applyChannelDeleted,
  applyMemberJoined,
  applyMemberRemoved,
  applyServerLook,
  forgetServer,
  markServerBlocked,
  refetchOnAccessChange,
} from "../servers/queries.ts";
import type {
  Member,
  Server,
  ServerDetail,
  ServerLook,
} from "../servers/types.ts";
import {
  applyProfileChanged,
  applyProfileFrame,
  parseProfileChange,
  type ProfileChange,
} from "../profile/changes.ts";
import { forgetVoiceServer } from "../voice/roster.ts";
import { leaveVoice, useVoice } from "../voice/session.ts";
import { getGateway, type GapRecovery, type Gateway } from "./client.ts";
import { WHITEBOARD_REFUSED, type ChatEvent } from "./protocol.ts";
import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { auth } from "../i18n/catalogs/auth.ts";

/** Kick/ban closes both planes before the sidebar that hosts voice unmounts. */
function dropVoice(serverId: string): void {
  const voice = useVoice.getState();
  if (voice.status === "joined" && voice.serverId === serverId) {
    leaveVoice();
  }
}

/**
 * `{"op":"err","e":"server_blocked","s":…}`: an operator blocked the server.
 * Like a kick it ends voice and leaves the server's view, but the server
 * stays in the list, marked, so its tile opens the blocked notice; what the
 * rail knew of its calls goes, since no frame will end them. Every
 * later subscribe to it meets the same error; once the list says blocked,
 * only voice is dropped again, without another toast or navigation.
 * Returns whether the block is news.
 */
export function applyServerBlocked(
  client: QueryClient,
  userId: string,
  generation: number,
  serverId: string,
): boolean {
  dropVoice(serverId);
  forgetVoiceServer(serverId);
  const listed = client
    .getQueryData<Server[]>(serverKeys.list(userId, generation))
    ?.find((server) => server.id === serverId);
  if (listed?.blocked) return false;
  markServerBlocked(client, userId, generation, serverId);
  return true;
}

/** The server-topic event "access changed" (`t: "e"`, no `c`,
 * `d: {"k": "a"}`): roles, rights or a channel's access changed. */
export function isAccessChange(event: ChatEvent): boolean {
  return (
    event.t === "e" &&
    !event.c &&
    event.d !== null &&
    typeof event.d === "object" &&
    "k" in event.d &&
    event.d.k === "a"
  );
}

/** How long a server stays quiet before its change is read (GEL-278). */
export const ACCESS_CHANGE_QUIET_MS = 250;

const accessTimers = new WeakMap<
  QueryClient,
  Map<string, ReturnType<typeof setTimeout>>
>();

/** [`refetchOnAccessChange`] once the server's changes have been quiet for
 * `ACCESS_CHANGE_QUIET_MS`: a burst of edits reads it once. */
export function scheduleAccessChange(
  client: QueryClient,
  userId: string,
  generation: number,
  serverId: string,
): void {
  let timers = accessTimers.get(client);
  if (!timers) {
    timers = new Map();
    accessTimers.set(client, timers);
  }
  const key = JSON.stringify([userId, generation, serverId]);
  clearTimeout(timers.get(key));
  timers.set(
    key,
    setTimeout(() => {
      timers.delete(key);
      refetchOnAccessChange(client, userId, generation, serverId);
    }, ACCESS_CHANGE_QUIET_MS),
  );
}

/** The channel a server-detail change (`{"k":"a"}`) says was deleted. */
export function deletedChannel(event: ChatEvent): string | null {
  if (!isAccessChange(event)) return null;
  const d = event.d as { channel_deleted?: unknown };
  return typeof d.channel_deleted === "string" && d.channel_deleted
    ? d.channel_deleted
    : null;
}

/** The server-topic event "ownership moved" (`t: "e"`, no `c`,
 * `d: {"k": "o", "owner_id": …}`, #519). */
export function isOwnerChange(event: ChatEvent): boolean {
  return (
    event.t === "e" &&
    !event.c &&
    event.d !== null &&
    typeof event.d === "object" &&
    "k" in event.d &&
    event.d.k === "o"
  );
}

/** Why a member left (`t: "d"`, `d: {"k": …}`): "k" kick, "b" ban, "x"
 * their account was deleted (#519); nothing for leaving on their own. */
function removalKind(event: ChatEvent): string | null {
  return event.d !== null &&
    typeof event.d === "object" &&
    "k" in event.d &&
    typeof event.d.k === "string"
    ? event.d.k
    : null;
}

/**
 * A member's account was deleted (#519): they leave the member list, and
 * their messages leave the cached histories of the server's channels and
 * posts.
 */
export function applyAccountDeleted(
  client: QueryClient,
  userId: string,
  generation: number,
  serverId: string,
  deletedId: string,
): void {
  applyMemberRemoved(client, userId, generation, serverId, deletedId);
  const detail = client.getQueryData<ServerDetail>(
    serverKeys.detail(userId, generation, serverId),
  );
  const channels = (detail?.channels ?? []).map((channel) => channel.id);
  const stamp = { userId, generation };
  const posts = knownPosts(client, stamp, serverId);
  dropAuthorMessages(
    client,
    userId,
    generation,
    [...channels, ...posts],
    deletedId,
  );
  dropPostAuthor(client, stamp, serverId, deletedId);
}

/** Upper bound of the random wait before a reconnect refetches. */
export const READY_SPREAD_MS = 1_000;

const isHistory = (query: { queryKey: readonly unknown[] }) =>
  query.queryKey[3] === "messages" || query.queryKey[3] === "message-window";

/**
 * Says on the window that a read the gateway started has landed: a recovery
 * round, or the history of a topic subscribed for the first time. The E2E
 * probe (web/scripts/e2e/probe.mjs) waits for it instead of a moment.
 */
function announceRead(detail: { round: true } | { channel: string }): void {
  if (typeof window !== "undefined" && typeof CustomEvent !== "undefined")
    window.dispatchEvent(new CustomEvent("gelabber:realtime-read", { detail }));
}

/** Reconcile cached history and workspace lists after gaps and every reconnect.
 * Coalesce a burst, retain visible data, and leave failed recovery invalidated. */
export function attachRealtimeRecovery(
  client: QueryClient,
  stamp: ScopeStamp,
  gateway: Gateway,
  { readySpreadMs = READY_SPREAD_MS }: { readySpreadMs?: number } = {},
): () => void {
  let active = true;
  let queued = false;
  let force = false;
  let running: Promise<void> | null = null;
  /** The running round still waits, for the answers to the subscribes or in
   * its spread, and has read nothing. */
  let spreading = false;
  let offCaughtUp: (() => void) | undefined;
  const caughtUp = () =>
    new Promise<void>((done) => {
      offCaughtUp = gateway.onCaughtUp(() => {
        offCaughtUp?.();
        done();
      });
    });
  let attempt = 0;
  let rediscover = gateway.pendingResync !== undefined;
  let discoveryVersion = 0;
  const pendingDms = new Set(gateway.dmDiscoveries());
  const alive = () => active && stampHolds(stamp);
  const landing = new Map<Query, { round: boolean; done: Promise<void> }>();
  /**
   * Reads a query again once the read under way has landed. On the page's
   * first connection that read missed no more than its successor will bring:
   * cancelling it only shows the content later (GEL-1011). The round and the
   * first subscribe of a topic share the second read.
   *
   * One that failed is sent again only by the round, and only if it was not
   * tried again since: the page's own tries are bounded (GEL-1015).
   */
  const readAfterLanding = (query: Query, round: boolean): Promise<void> => {
    const waiting = landing.get(query);
    if (waiting) {
      waiting.round ||= round;
      return waiting.done;
    }
    const wait = { round, done: Promise.resolve() };
    landing.set(query, wait);
    wait.done = (async () => {
      await query.promise?.catch(() => undefined);
      landing.delete(query);
      // Navigation may have replaced the bridge; the second read is still due.
      if (!stampHolds(stamp)) return;
      const { status, data, fetchFailureCount } = query.state;
      if (
        status === "error" &&
        (fetchFailureCount > 1 || (!wait.round && data === undefined))
      )
        return;
      await client.invalidateQueries(
        {
          queryKey: query.queryKey,
          exact: true,
          refetchType: isHistory(query) ? "active" : "all",
        },
        { cancelRefetch: true, throwOnError: false },
      );
    })();
    return wait.done;
  };
  const schedule = (newConnection = false) => {
    if (!alive()) return;
    force ||= newConnection;
    if (queued) return;
    queued = true;
    queueMicrotask(() => {
      queued = false;
      if (!alive()) return;
      const restart = force;
      force = false;
      if (running && !restart) return;
      // A reconnect or resync during the wait joins the waiting round, which
      // takes its snapshot afterwards: a flapping link must not keep
      // pushing the refetch back.
      if (running && spreading) return;
      const version = ++attempt;
      let gaps: GapRecovery[] = [];
      let discover = false;
      let discovery = discoveryVersion;
      let resync: number | undefined;
      let announced: string[] = [];
      const snapshot = () => {
        gaps = gateway.gapRecoveries();
        discover = rediscover || pendingDms.size > 0;
        discovery = discoveryVersion;
        resync = gateway.pendingResync;
        rediscover = false;
        announced = [...pendingDms];
      };
      const filters = {
        queryKey: ["user", stamp.userId, stamp.generation],
        predicate: (query: { queryKey: readonly unknown[] }) =>
          isHistory(query) ||
          ["servers", "dms"].includes(String(query.queryKey[3])),
      };
      const request = (async () => {
        // Every client of a restarted server reconnects within about a
        // second; a random wait spreads their refetches over another one.
        // Gap notices, resyncs and DM announcements that arrive meanwhile
        // join this round instead of starting a second one.
        // The reads come after the answers to the subscribes, not beside
        // them (GEL-1026).
        const waits = gateway.catchingUp;
        if (restart && (waits || readySpreadMs > 0)) {
          spreading = true;
          if (waits) await caughtUp();
          if (readySpreadMs > 0)
            await new Promise((done) =>
              setTimeout(done, Math.random() * readySpreadMs),
            );
          spreading = false;
          if (!alive() || attempt !== version) return;
        }
        snapshot();
        const skipped = (query: { queryKey: readonly unknown[] }) =>
          discover &&
          ["servers", "dms"].includes(String(query.queryKey[3])) &&
          query.queryKey[4] === "list";
        const mayLand =
          !gateway.reconnected && gaps.length === 0 && resync === undefined;
        const underWay = new Set(
          mayLand
            ? client
                .getQueryCache()
                .findAll({ ...filters, fetchStatus: "fetching" })
                // One between two tries has nothing to show: it starts over.
                .filter(
                  (query) =>
                    !skipped(query) && query.state.fetchFailureCount === 0,
                )
            : [],
        );
        const landed = Promise.all(
          [...underWay].map((query) => readAfterLanding(query, true)),
        );
        // Cancel initial reads too: invalidateQueries alone shares a pending
        // request without data, which may have started before the gap.
        await client.cancelQueries({
          ...filters,
          predicate: (query) =>
            filters.predicate(query) && !underWay.has(query),
        });
        if (!alive() || attempt !== version) return;
        const options = { cancelRefetch: true, throwOnError: false };
        // Only histories on screen are read again. An inactive one stays
        // invalidated (live patches keep that flag), so it refetches when it
        // is next opened and never shows a hole behind an advanced cursor.
        // Workspace lists and details are small and always read again: their
        // live patches do not keep the flag.
        await Promise.all([
          landed,
          client.invalidateQueries(
            {
              ...filters,
              predicate: (query) =>
                filters.predicate(query) &&
                isHistory(query) &&
                !underWay.has(query),
              refetchType: "active",
            },
            options,
          ),
          client.invalidateQueries(
            {
              ...filters,
              predicate: (query) =>
                filters.predicate(query) &&
                !isHistory(query) &&
                !skipped(query) &&
                !underWay.has(query),
              refetchType: "all",
            },
            options,
          ),
        ]);
        if (!alive() || attempt !== version) return;
        // Removed channels/DMs and blocked servers are authoritative absence,
        // not an outage that should prevent every remaining topic from
        // recovering forever.
        for (const query of client.getQueryCache().findAll(filters)) {
          if (skipped(query)) continue;
          // Not read in this round: an old error is not this round's outcome.
          // It stays invalidated (patchPages keeps the flag through live
          // events) and is read again when next opened.
          if (isHistory(query) && !query.isActive()) continue;
          if (query.state.status !== "error") continue;
          const error = query.state.error;
          if (
            !(error instanceof ApiError) ||
            !["not_found", "forbidden", "server_blocked"].includes(error.code)
          )
            throw error;
          const key = query.queryKey;
          if (key[3] === "messages" && typeof key[4] === "string")
            gateway.forgetTopic(`c:${key[4]}`);
          if (
            key[3] === "dms" &&
            key[4] === "detail" &&
            typeof key[5] === "string"
          )
            gateway.forgetTopic(`c:${key[5]}`);
          if (query.getObserversCount() === 0)
            client.removeQueries({ queryKey: key, exact: true });
          else query.setState({ data: undefined });
        }
        if (!discover) return;
        // DMs already in the cached list are subscribed through the
        // notification topics. The snapshot need not predate the resync: a
        // replaced attempt or a list refetch may already have written it.
        const cachedDms = client.getQueryData<Conversation[]>(
          dmKeys.list(stamp.userId, stamp.generation),
        );
        const alreadyListed = new Set(
          (Array.isArray(cachedDms) ? cachedDms : []).flatMap((dm) =>
            typeof dm?.id === "string" && dm.id ? [dm.id] : [],
          ),
        );
        // Explicit queries also work when this socket has no known topics or
        // cached DM list. Cancelled older reads cannot swallow discovery.
        const dms = await client.fetchQuery({
          queryKey: dmKeys.list(stamp.userId, stamp.generation),
          queryFn: ({ signal }) => listDms(signal),
          staleTime: 0,
          retry: false,
        });
        await client.fetchQuery({
          queryKey: serverKeys.list(stamp.userId, stamp.generation),
          queryFn: ({ signal }) => listServers(signal),
          staleTime: 0,
          retry: false,
        });
        if (!alive() || attempt !== version) return;
        const requested = new Set(announced);
        // Resync discovers DMs missed before notification delivery resumed.
        // A DM that was already listed is subscribed through the notification
        // topics: its cached history was invalidated above and is read again
        // once on screen, an uncached one loads when opened, and unread state
        // comes from read state. Only announced and newly listed DMs need a
        // first history.
        const known = Array.isArray(dms) ? dms : [];
        for (const dm of known) {
          if (typeof dm.id !== "string" || !dm.id) continue;
          // Idempotent: a topic that is already desired sends no frame.
          gateway.addTopic({ s: dm.id, c: dm.id });
          if (
            !requested.has(dm.id) &&
            (alreadyListed.has(dm.id) ||
              client.getQueryData(
                messageQueryOptions(
                  client,
                  stamp.userId,
                  stamp.generation,
                  dm.id,
                ).queryKey,
              ))
          )
            continue;
          await client.fetchInfiniteQuery({
            ...messageQueryOptions(
              client,
              stamp.userId,
              stamp.generation,
              dm.id,
            ),
            staleTime: 0,
          });
          if (!alive() || attempt !== version) return;
          pendingDms.delete(dm.id);
          gateway.completeDm(dm.id);
        }
        // Unconfirmed/unauthorized IDs never become subscriptions. A later
        // ready/resync notification can retry transient list/history failures.
        for (const id of announced) {
          pendingDms.delete(id);
          gateway.completeDm(id);
        }
        gateway.completeResync(resync);
      })();
      running = request;
      let succeeded = false;
      void request
        .then(() => {
          if (!alive() || running !== request) return;
          for (const gap of gaps) gateway.completeGap(gap);
          succeeded = true;
          announceRead({ round: true });
        })
        .catch(() => {
          // Query errors remain visible; no cursor acknowledgement or retry loop.
          if (discover && alive()) rediscover = true;
        })
        .finally(() => {
          if (running === request) running = null;
          if (
            alive() &&
            ((succeeded && gateway.gapRecoveries().length > 0) ||
              discoveryVersion !== discovery)
          )
            schedule();
        });
    });
  };
  const offGap = gateway.onGap(() => schedule());
  // A first subscribe races the history read that left with it: read again.
  const offFresh = gateway.onFresh((topic) => {
    const channel = topic.c;
    if (!alive() || !channel) return;
    const queryKey = messageKeys.channel(
      stamp.userId,
      stamp.generation,
      channel,
    );
    const query = client.getQueryCache().find({ queryKey, exact: true });
    const under = query?.state.fetchStatus === "fetching";
    const failed =
      !under &&
      query?.state.status === "error" &&
      query.state.data === undefined;
    const read =
      under && !gateway.reconnected
        ? readAfterLanding(query, false)
        : failed && spreading && running
          ? // The round about to start reads it, and once is enough.
            running.catch(() => undefined)
          : client.invalidateQueries(
              { queryKey, refetchType: "active" },
              { cancelRefetch: true, throwOnError: false },
            );
    for (const window of client.getQueryCache().findAll({
      queryKey: messageKeys.window(stamp.userId, stamp.generation, channel),
      type: "active",
    }))
      void readAfterLanding(window, false);
    void read.then(() => {
      if (alive()) announceRead({ channel });
    });
  });
  const offReady = gateway.onReady(() => schedule(true));
  const offResync = gateway.onResync(() => {
    rediscover = true;
    discoveryVersion++;
    schedule(true);
  });
  const offDm = gateway.onDm((channelId) => {
    pendingDms.add(channelId);
    discoveryVersion++;
    schedule();
  });
  // Navigation can replace the bridge while a recovery is still pending.
  // No new frame is required to resume that work under the new listener.
  if (gateway.gapRecoveries().length > 0 || pendingDms.size > 0 || rediscover)
    schedule();
  return () => {
    active = false;
    offCaughtUp?.();
    offGap();
    offFresh();
    offReady();
    offResync();
    offDm();
  };
}

/**
 * The member a join event (`t: "c"`, `d: {"k": "j", "member": …}`, #621)
 * carries, or `null` for any other event or a shape this client does not
 * know.
 */
export function joinedMember(event: ChatEvent): Member | null {
  if (event.t !== "c" || event.c || !event.i) return null;
  const d = event.d;
  if (d === null || typeof d !== "object" || !("k" in d) || d.k !== "j")
    return null;
  const raw = "member" in d ? d.member : null;
  if (!isMember(raw) || raw.user_id !== event.i) {
    reportMalformed("member join", raw);
    return null;
  }
  return {
    ...raw,
    // Joining never makes the owner.
    role: "member",
    avatar_decoration: isDecoration(raw.avatar_decoration)
      ? raw.avatar_decoration
      : null,
  };
}

/** A member's change: their profile, and what they show in the event's
 * server (GEL-91, GEL-94). */
export type MemberChange = { profile: ProfileChange; look: ServerLook };

/**
 * What a member's change (`t: "e"`, `d: {"k": "m", "profile": …,
 * "nickname": …, "server_avatar_url": …}`, GEL-278, GEL-91, GEL-94) carries,
 * or `null` for any other event or a profile this client cannot show. It
 * always carries what they have now: without a value, they have none.
 */
export function changedMember(event: ChatEvent): MemberChange | null {
  if (event.t !== "e" || event.c || !event.i) return null;
  const d = event.d;
  if (d === null || typeof d !== "object" || !("k" in d) || d.k !== "m")
    return null;
  const raw = "profile" in d ? d.profile : null;
  const profile = parseProfileChange(raw);
  if (!profile) return null;
  if (profile.user_id !== event.i) {
    reportMalformed("profile", raw);
    return null;
  }
  const { nickname, server_avatar_url } = d as Record<string, unknown>;
  return {
    profile,
    look: {
      nickname: filled(nickname) ? nickname : null,
      server_avatar_url: filled(server_avatar_url) ? server_avatar_url : null,
    },
  };
}

/**
 * Who left a server on their own (`t: "c"`, `d: {"k": "l"}`, GEL-22), or
 * `null` for any other event.
 */
export function leftMember(event: ChatEvent): string | null {
  if (event.t !== "c" || event.c || !event.i) return null;
  const d = event.d;
  if (d === null || typeof d !== "object" || !("k" in d) || d.k !== "l")
    return null;
  return event.i;
}

/** This account's removal from a server, with the server's name as the
 * cache held it before the removal dropped it (`undefined`: not cached). */
export type Removal = {
  reason: "kicked" | "banned";
  server: string | undefined;
};

/** The server's name as cached, from the list or its detail. */
export function cachedServerName(
  client: QueryClient,
  userId: string,
  generation: number,
  serverId: string,
): string | undefined {
  return (
    client
      .getQueryData<Server[]>(serverKeys.list(userId, generation))
      ?.find((server) => server.id === serverId)?.name ??
    client.getQueryData<ServerDetail>(
      serverKeys.detail(userId, generation, serverId),
    )?.name
  );
}

/** "Du wurdest aus Lounge entfernt."; without a name, the general sentence. */
export function removalNotice({ reason, server }: Removal): string {
  if (server === undefined)
    return translate(
      shell,
      reason === "banned" ? "removed.banned" : "removed.kicked",
    );
  return translate(
    shell,
    reason === "banned" ? "removed.bannedFrom" : "removed.kickedFrom",
    { server },
  );
}

/**
 * One gateway event into the cache, as the bridge applies it. Answers
 * whether this account was removed from the event's server, and how.
 */
export function applyGatewayEvent(
  client: QueryClient,
  userId: string,
  generation: number,
  event: ChatEvent,
): Removal | null {
  if (event.c) {
    applyChannelEvent(client, userId, generation, event);
    return null;
  }
  if (isAccessChange(event)) {
    const channelId = deletedChannel(event);
    if (channelId)
      applyChannelDeleted(client, userId, generation, event.s, channelId);
    scheduleAccessChange(client, userId, generation, event.s);
    return null;
  }
  // After an ownership move, the new owner's rights and the old owner's
  // role changed too.
  if (isOwnerChange(event)) {
    refetchOnAccessChange(client, userId, generation, event.s);
    return null;
  }
  const member = changedMember(event);
  if (member) {
    applyProfileChanged(client, userId, generation, member.profile);
    applyServerLook(
      client,
      userId,
      generation,
      event.s,
      member.profile.user_id,
      member.look,
    );
    return null;
  }
  const joined = joinedMember(event);
  if (joined) {
    // This account's own join came with its answer; the list refetches.
    if (joined.user_id !== userId)
      applyMemberJoined(client, userId, generation, event.s, joined);
    return null;
  }
  const left = leftMember(event);
  if (left) {
    // This account's own leave was handled where it was asked for; it is
    // never a "removed" notice.
    if (left !== userId)
      applyMemberRemoved(client, userId, generation, event.s, left);
    return null;
  }
  if (event.t !== "d" || !event.i) return null;
  const kind = removalKind(event);
  // This account's own deletion ends its sessions; nothing to leave.
  if (kind === "x") {
    if (event.i !== userId)
      applyAccountDeleted(client, userId, generation, event.s, event.i);
    return null;
  }
  // Read before the removal drops the server from the list.
  const server = cachedServerName(client, userId, generation, event.s);
  const result = applyMemberRemoved(
    client,
    userId,
    generation,
    event.s,
    event.i,
  );
  if (result !== "self") return null;
  return { reason: kind === "b" ? "banned" : "kicked", server };
}

export function useRealtimeBridge(
  viewingServerId?: string,
  onSelfRemoved?: (serverId: string) => void,
  viewingChannelId?: string,
): void {
  const client = useQueryClient();
  const navigate = useNavigate();
  const me = useSession((s) => s.user)?.id;
  const generation = scopeGeneration();
  // Read when an event comes, so switching channels keeps the listeners.
  const viewingChannel = useRef(viewingChannelId);
  useEffect(() => {
    viewingChannel.current = viewingChannelId;
  }, [viewingChannelId]);

  useEffect(() => {
    const userId = me;
    const alive = () => userId != null && stampHolds({ userId, generation });

    const leave = (removal: Removal, serverId: string) => {
      if (!userId || !alive()) return;
      dropVoice(serverId);
      onSelfRemoved?.(serverId);
      notify(removalNotice(removal));
      // A removal from one server must not take the user out of another.
      if (viewingServerId === serverId) {
        forgetServer(client, userId, serverId, { keepDetail: true });
        void navigate({ to: "/", replace: true, ignoreBlocker: true }).then(
          () => {
            if (!alive()) return;
            forgetServer(client, userId, serverId);
          },
        );
        return;
      }
      forgetServer(client, userId, serverId);
    };

    const gateway = getGateway();
    const offRecovery = userId
      ? attachRealtimeRecovery(client, { userId, generation }, gateway)
      : () => undefined;
    const offEvent = gateway.onEvent((event) => {
      if (!userId || !alive()) return;
      const removed = applyGatewayEvent(client, userId, generation, event);
      if (removed) leave(removed, event.s);
      // `ChannelPage` leads on to the server's first channel; one that only
      // went out of sight says nothing.
      const deleted = deletedChannel(event);
      if (
        deleted &&
        event.s === viewingServerId &&
        deleted === viewingChannel.current
      )
        notify(translate(shell, "removed.channelDeleted"));
    });
    const offAccount = gateway.onAccount((frame) => {
      if (!userId || !alive()) return;
      if (frame.op === "group") {
        if (typeof frame.c === "string" && frame.c)
          void applyGroupFrame(client, { userId, generation }, frame.c, {
            viewing: () => viewingChannel.current === frame.c,
            leave: () => navigate({ to: "/d", replace: true }),
          });
        return;
      }
      if (frame.op !== "pf") return;
      applyProfileFrame(client, userId, generation, frame);
    });
    const offErr = gateway.onErr((err) => {
      if (err.r === WHITEBOARD_REFUSED) return;
      if ((err.e === "kicked" || err.e === "banned") && err.s && userId) {
        const server = cachedServerName(client, userId, generation, err.s);
        leave({ reason: err.e, server }, err.s);
      }
      if (err.e === "server_blocked" && err.s && userId && alive()) {
        const serverId = err.s;
        if (!applyServerBlocked(client, userId, generation, serverId)) return;
        onSelfRemoved?.(serverId);
        notify(translate(auth, "error.serverBlocked"));
        if (viewingServerId === serverId)
          void navigate({ to: "/", replace: true, ignoreBlocker: true });
      }
    });
    return () => {
      offEvent();
      offAccount();
      offErr();
      offRecovery();
    };
  }, [client, me, generation, navigate, onSelfRemoved, viewingServerId]);
}
