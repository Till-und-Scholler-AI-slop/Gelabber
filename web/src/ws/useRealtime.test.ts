import {
  QueryClient,
  InfiniteQueryObserver,
  QueryObserver,
  type InfiniteData,
} from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { api } from "../api/client.ts";
import { takeStamp } from "../auth/scope.ts";
import { login, logout, resetSessionForTests } from "../auth/session.ts";
import { useSession } from "../auth/store.ts";
import { setLocale } from "../i18n/locale.ts";
import {
  applyChannelEvent,
  messageKeys,
  messageQueryOptions,
} from "../messages/queries.ts";
import { encodeCursor, flattenPages } from "../messages/pages.ts";
import { readKey } from "../messages/readState.ts";
import type { Message, MessagePage } from "../messages/types.ts";
import { CATCH_UP_LIMIT_MS, Gateway } from "./client.ts";
import {
  applyProfileChanged,
  applyProfileFrame,
  parseProfileChange,
} from "../profile/changes.ts";
import { getServer } from "../servers/api.ts";
import { refetchOnAccessChange, serverKeys } from "../servers/queries.ts";
import { directoryKeys } from "../discover/queries.ts";
import { dmKeys } from "../dms/queries.ts";
import type { DirectMessage } from "../dms/types.ts";
import { postKeys } from "../forums/queries.ts";
import { friendKeys } from "../friends/queries.ts";
import type { FriendList } from "../friends/types.ts";
import { profileKeys } from "../profile/queries.ts";
import { statusDraftOf, statusLine, statusPatch } from "../profile/status.ts";
import { resetMalformedReports } from "../api/wire.ts";
import type { ServerDetail } from "../servers/types.ts";
import type { AccountFrame, ChatEvent } from "./protocol.ts";
import { followSession } from "./useGateway.ts";
import {
  ACCESS_CHANGE_QUIET_MS,
  READY_SPREAD_MS,
  applyAccountDeleted,
  applyGatewayEvent,
  attachRealtimeRecovery,
  cachedServerName,
  changedMember,
  deletedChannel,
  isAccessChange,
  isOwnerChange,
  joinedMember,
  leftMember,
  removalNotice,
} from "./useRealtime.ts";
import { fakeUser } from "../auth/user.testing.ts";
import { fakeMember } from "../servers/fixtures.testing.ts";
import { fakeGateway } from "./socket.testing.ts";

function json(body: unknown, status = 200): Response {
  return Response.json(body, { status });
}
function rows(count: number, start = 1): Message[] {
  return Array.from({ length: count }, (_, index) => ({
    id: `m${String(start + index).padStart(3, "0")}`,
    channel_id: "channel",
    author: { id: "author", name: "Author", avatar_url: null },
    content: `message ${start + index}`,
    created_at: new Date(
      Date.UTC(2026, 8, 28, 9, 0, start + index),
    ).toISOString(),
    edited_at: null,
    reactions: [],
    mentions: [],
    mention_everyone: false,
    revision: 1,
    attachments: [],
  }));
}
const ada = fakeUser("user-a", "A", { created_at: "2026-09-28T09:00:00Z" });
const clients: QueryClient[] = [];
const gateways: Gateway[] = [];
const cleanups: (() => void)[] = [];
function client() {
  const result = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: Infinity } },
  });
  clients.push(result);
  return result;
}
function gateway() {
  const { gateway: result, sockets } = fakeGateway();
  gateways.push(result);
  result.start();
  sockets[0]!.emit("open");
  return { gateway: result, sockets, socket: sockets[0]! };
}
function install(
  handler: (url: URL, init: RequestInit) => Response | Promise<Response>,
) {
  const calls: string[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL, init: RequestInit = {}) => {
      const url = new URL(String(input), "https://test.invalid");
      calls.push(url.pathname);
      if (url.pathname === "/api/auth/login")
        return Promise.resolve(json({ user: ada, csrf_token: "csrf-a" }));
      if (url.pathname === "/api/auth/logout")
        return Promise.resolve(json({ csrf_token: "csrf-out" }));
      return Promise.resolve(handler(url, init));
    }),
  );
  return calls;
}
function options(queryClient: QueryClient) {
  const stamp = takeStamp()!;
  return {
    ...messageQueryOptions(
      queryClient,
      stamp.userId,
      stamp.generation,
      "channel",
    ),
    retry: false as const,
  };
}
/** Load the history and keep it on screen, as an open channel does. */
async function observe(queryClient: QueryClient) {
  await queryClient.fetchInfiniteQuery(options(queryClient));
  const observer = new InfiniteQueryObserver(queryClient, options(queryClient));
  const off = observer.subscribe(() => undefined);
  cleanups.push(() => {
    off();
    observer.destroy();
  });
}
function cache(queryClient: QueryClient) {
  const stamp = takeStamp()!;
  return queryClient.getQueryData<InfiniteData<MessagePage>>(
    messageKeys.channel(stamp.userId, stamp.generation, "channel"),
  )!;
}
beforeEach(() => resetSessionForTests());
afterEach(() => {
  for (const cleanup of cleanups.splice(0)) cleanup();
  for (const gateway of gateways.splice(0)) gateway.stop();
  for (const queryClient of clients.splice(0)) queryClient.clear();
  resetSessionForTests();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("gap recovery on the existing gateway protocol", () => {
  it("recovers missed create/edit/delete and workspace lists, preserving live changes and delaying the cursor", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    let history = rows(100);
    let changed = false;
    let hold = false;
    const newestResponse = Promise.withResolvers<Response>();
    const newestStarted = Promise.withResolvers<MessagePage>();
    install((url) => {
      if (url.pathname === "/api/servers")
        return json(
          changed ? [{ id: "new-membership" }] : [{ id: "removed-membership" }],
        );
      if (url.pathname === "/api/servers/server")
        return json({
          id: "server",
          channels: changed
            ? [{ id: "renamed-channel", name: "new" }]
            : [{ id: "deleted-channel", name: "old" }],
        });
      if (url.pathname === "/api/dms")
        return json(changed ? [{ id: "new-dm" }] : [{ id: "old-dm" }]);
      const before = url.searchParams.get("before");
      const eligible = history.filter(
        (row) => !before || encodeCursor(row) < before,
      );
      const page = {
        messages: eligible.slice(-50),
        has_more: eligible.length > 50,
      };
      if (hold && !before) {
        newestStarted.resolve(page);
        return newestResponse.promise;
      }
      return json(page);
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    await queryClient.fetchInfiniteQuery(options(queryClient));
    const observer = new InfiniteQueryObserver(
      queryClient,
      options(queryClient),
    );
    const off = observer.subscribe(() => undefined);
    cleanups.push(() => {
      off();
      observer.destroy();
    });
    await observer.fetchNextPage();
    const serverKey = serverKeys.list(stamp.userId, stamp.generation);
    const detailKey = serverKeys.detail(
      stamp.userId,
      stamp.generation,
      "server",
    );
    const dmKey = dmKeys.list(stamp.userId, stamp.generation);
    await Promise.all([
      queryClient.fetchQuery({
        queryKey: serverKey,
        queryFn: () => api("/servers"),
      }),
      queryClient.fetchQuery({
        queryKey: detailKey,
        queryFn: () => api("/servers/server"),
      }),
      queryClient.fetchQuery({ queryKey: dmKey, queryFn: () => api("/dms") }),
    ]);
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    cleanups.push(
      ws.onEvent((event) =>
        applyChannelEvent(queryClient, stamp.userId, stamp.generation, event),
      ),
    );
    socket.frame({ op: "ok", s: "server", c: "channel", n: 100 });
    const edited = {
      ...history[18]!,
      content: "missed offline edit",
      edited_at: "2026-09-28T09:03:00Z",
    };
    history = [
      ...history
        .filter((row) => row.id !== "m030")
        .map((row) => (row.id === edited.id ? edited : row)),
      ...rows(1, 101),
    ];
    changed = true;
    hold = true;
    socket.frame({ op: "gap", s: "server", c: "channel" });
    socket.frame({ op: "ok", s: "server", c: "channel", n: 150 });
    const snapshot = await newestStarted.promise;
    expect(ws.cursorsSnapshot.get("c:channel")).toBe(100);
    const live = rows(1, 102)[0]!;
    socket.frame({
      op: "e",
      t: "c",
      s: "server",
      c: "channel",
      n: 151,
      i: live.id,
      d: live,
    });
    expect(flattenPages(cache(queryClient).pages)).toHaveLength(101); // Old visible history remains until recovery succeeds.
    newestResponse.resolve(json(snapshot));
    await vi.waitFor(() => expect(ws.gapRecoveries()).toEqual([]));
    const messages = flattenPages(cache(queryClient).pages);
    expect(messages).toHaveLength(101);
    expect(messages.find((row) => row.id === edited.id)).toEqual(edited);
    expect(messages.some((row) => row.id === "m030")).toBe(false);
    expect(messages.at(-1)).toEqual(live);
    expect(ws.cursorsSnapshot.get("c:channel")).toBe(151);
    expect(queryClient.getQueryData(serverKey)).toEqual([
      { id: "new-membership" },
    ]);
    expect(queryClient.getQueryData(detailKey)).toEqual({
      id: "server",
      channels: [{ id: "renamed-channel", name: "new" }],
    });
    expect(queryClient.getQueryData(dmKey)).toEqual([{ id: "new-dm" }]);
  });

  it("reads a history again after its topic's first ok, which may count a message the read missed", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    let history = rows(1);
    let reads = 0;
    install(() => {
      reads++;
      return json({ messages: history, has_more: false });
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    // The history read and the subscribe leave together; m002 is committed
    // after the read and before the subscribe snapshot.
    await observe(queryClient);
    history = rows(2);
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    socket.frame({ op: "ok", s: "server", c: "channel", n: 2 });
    await vi.waitFor(() =>
      expect(flattenPages(cache(queryClient).pages)).toEqual(rows(2)),
    );
    expect(reads).toBe(2);
    // A resumed topic replays what it missed instead.
    socket.frame({ op: "ok", s: "server", c: "channel", n: 2 });
    socket.frame({ op: "ok", s: "server", n: 1 });
    await Promise.resolve();
    expect(reads).toBe(2);
  });

  it("replaces a pending initial GET from before the gap and discards its late body", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    const staleResponse = Promise.withResolvers<Response>();
    let reads = 0;
    let oldSignal: AbortSignal | undefined;
    install((_url, init) => {
      if (++reads === 1) {
        oldSignal = init.signal ?? undefined;
        return staleResponse.promise;
      }
      return json({ messages: rows(1, 2), has_more: false });
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    const oldRead = queryClient
      .fetchInfiniteQuery(options(queryClient))
      .catch((error: unknown) => error);
    const observer = new InfiniteQueryObserver(
      queryClient,
      options(queryClient),
    );
    const off = observer.subscribe(() => undefined);
    cleanups.push(() => {
      off();
      observer.destroy();
    });
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    socket.frame({ op: "gap", s: "server", c: "channel" });
    socket.frame({ op: "ok", s: "server", c: "channel", n: 5 });
    await vi.waitFor(() => expect(ws.gapRecoveries()).toEqual([]));
    expect(oldSignal?.aborted).toBe(true);
    expect(reads).toBe(2);
    expect(flattenPages(cache(queryClient).pages)).toEqual(rows(1, 2));
    staleResponse.resolve(json({ messages: rows(1), has_more: false }));
    await oldRead;
    await Promise.resolve();
    expect(flattenPages(cache(queryClient).pages)).toEqual(rows(1, 2));
  });

  it("keeps failed recovery stale and the old cursor, then recovers on reconnect", async () => {
    const queryClient = client();
    const { gateway: ws, socket, sockets } = gateway();
    let failing = false;
    let reads = 0;
    const calls = install(() => {
      reads++;
      return failing
        ? json({ error: "internal" }, 503)
        : json({ messages: rows(1, reads), has_more: false });
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    // Subscribed before the channel is opened: no first-subscribe race.
    socket.frame({ op: "ok", s: "server", c: "channel", n: 1 });
    await observe(queryClient);
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    failing = true;
    socket.frame({ op: "gap", s: "server", c: "channel" });
    socket.frame({ op: "ok", s: "server", c: "channel", n: 9 });
    const key = options(queryClient).queryKey;
    await vi.waitFor(() =>
      expect(queryClient.getQueryState(key)?.error).toMatchObject({
        code: "internal",
      }),
    );
    expect(queryClient.getQueryState(key)?.isInvalidated).toBe(true);
    expect(flattenPages(cache(queryClient).pages)).toEqual(rows(1));
    expect(ws.cursorsSnapshot.get("c:channel")).toBe(1);
    expect(ws.gapRecoveries()).toHaveLength(1);
    expect(calls.filter((path) => path.includes("/messages"))).toHaveLength(2);
    failing = false;
    socket.close();
    await vi.waitFor(() => expect(sockets).toHaveLength(2));
    sockets[1]!.emit("open");
    await vi.waitFor(() => expect(ws.gapRecoveries()).toEqual([]));
    expect(flattenPages(cache(queryClient).pages)).toEqual(rows(1, 3));
    expect(ws.cursorsSnapshot.get("c:channel")).toBe(9);
  });

  it("coalesces a burst of server/channel gaps into one canonical refetch", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    let reads = 0;
    install(() => {
      reads++;
      return json({ messages: rows(1, reads), has_more: false });
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    await observe(queryClient);
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    socket.frame({ op: "gap", s: "server" });
    socket.frame({ op: "gap", s: "server", c: "channel" });
    socket.frame({ op: "gap", s: "server", c: "channel" });
    socket.frame({ op: "ok", s: "server", c: "channel", n: 7 });
    await vi.waitFor(() => expect(ws.gapRecoveries()).toEqual([]));
    expect(reads).toBe(2);
    expect(ws.cursorsSnapshot.get("c:channel")).toBe(7);
  });

  it("reconciles offline changes on ready even when replay reports no gap", async () => {
    const queryClient = client();
    const { gateway: ws, socket, sockets } = gateway();
    let history = rows(3);
    let reads = 0;
    install(() => {
      reads++;
      return json({ messages: history, has_more: false });
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    // Subscribed before the channel is opened: no first-subscribe race.
    socket.frame({ op: "ok", s: "server", c: "channel", n: 3 });
    await observe(queryClient);
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    socket.close();
    history = [
      history[0]!,
      {
        ...history[2]!,
        content: "offline edit",
        edited_at: "2026-09-28T10:00:00Z",
      },
      ...rows(1, 4),
    ];
    await vi.waitFor(() => expect(sockets).toHaveLength(2));
    sockets[1]!.emit("open");
    await vi.waitFor(() =>
      expect(flattenPages(cache(queryClient).pages)).toEqual(history),
    );
    expect(reads).toBe(2);
    expect(ws.gapRecoveries()).toEqual([]);
  });

  it("a replacement bridge recovers a gap that preceded listener attachment", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    let reads = 0;
    install(() => json({ messages: rows(1, ++reads), has_more: false }));
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    await observe(queryClient);
    socket.frame({ op: "ok", s: "server", c: "channel", n: 1 });
    socket.frame({ op: "gap", s: "server", c: "channel" });
    socket.frame({ op: "ok", s: "server", c: "channel", n: 8 });
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    await vi.waitFor(() => expect(ws.gapRecoveries()).toEqual([]), {
      timeout: 1000,
    });
    expect(flattenPages(cache(queryClient).pages)).toEqual(rows(1, 2));
    expect(ws.cursorsSnapshot.get("c:channel")).toBe(8);
  });

  it("a newer gap during held recovery requires a second snapshot before acknowledgement", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    const response = Promise.withResolvers<Response>(),
      started = Promise.withResolvers<void>();
    let reads = 0;
    install(() => {
      reads++;
      if (reads === 2) {
        started.resolve();
        return response.promise;
      }
      return json({ messages: rows(1, reads), has_more: false });
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    // Subscribed before the channel is opened: no first-subscribe race.
    socket.frame({ op: "ok", s: "server", c: "channel", n: 1 });
    await observe(queryClient);
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    socket.frame({ op: "gap", s: "server", c: "channel" });
    socket.frame({ op: "ok", s: "server", c: "channel", n: 8 });
    await started.promise;
    socket.frame({ op: "gap", s: "server", c: "channel" });
    socket.frame({ op: "ok", s: "server", c: "channel", n: 12 });
    expect(ws.cursorsSnapshot.get("c:channel")).toBe(1);
    response.resolve(json({ messages: rows(1, 2), has_more: false }));
    await vi.waitFor(() => expect(ws.gapRecoveries()).toEqual([]));
    expect(reads).toBe(3);
    expect(flattenPages(cache(queryClient).pages)).toEqual(rows(1, 3));
    expect(ws.cursorsSnapshot.get("c:channel")).toBe(12);
  });

  it("does not acknowledge a held recovery after the same account starts a new session", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    const response = Promise.withResolvers<Response>(),
      started = Promise.withResolvers<void>();
    let reads = 0;
    install(() => {
      if (++reads === 2) {
        started.resolve();
        return response.promise;
      }
      return json({ messages: rows(1), has_more: false });
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    await observe(queryClient);
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    socket.frame({ op: "ok", s: "server", c: "channel", n: 1 });
    socket.frame({ op: "gap", s: "server", c: "channel" });
    socket.frame({ op: "ok", s: "server", c: "channel", n: 8 });
    await started.promise;
    await login(ada.email, "password123");
    response.resolve(json({ messages: rows(1, 2), has_more: false }));
    const key = messageKeys.channel(stamp.userId, stamp.generation, "channel");
    await vi.waitFor(() =>
      expect(queryClient.getQueryState(key)?.error).toMatchObject({
        name: "AbortError",
      }),
    );
    expect(ws.cursorsSnapshot.get("c:channel")).toBe(1);
    expect(ws.gapRecoveries()).toHaveLength(1);
    expect(
      queryClient.getQueryData<InfiniteData<MessagePage>>(key)?.pages[0]
        ?.messages,
    ).toEqual(rows(1));
  });

  it("does not refetch after bridge cleanup or a queued account logout", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    let reads = 0;
    install(() => {
      reads++;
      return json({ messages: rows(1), has_more: false });
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    await observe(queryClient);
    const off = attachRealtimeRecovery(queryClient, stamp, ws, {
      readySpreadMs: 0,
    });
    // A second client whose bridge stays: once its round has read, one that
    // outlived the cleanup, first in the queue, would have read as well.
    const live = client();
    await observe(live);
    const offLive = attachRealtimeRecovery(live, stamp, ws, {
      readySpreadMs: 0,
    });
    expect(reads).toBe(2);
    socket.frame({ op: "gap", s: "server", c: "channel" });
    off();
    await vi.waitFor(() =>
      expect(live.getQueryState(options(live).queryKey)?.dataUpdateCount).toBe(
        2,
      ),
    );
    expect(reads).toBe(3);
    offLive();
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    socket.frame({ op: "gap", s: "server", c: "channel" });
    await logout();
    expect(reads).toBe(3);
  });
});

describe("a read under way when the page first connects (GEL-1011)", () => {
  /** An open channel whose first read is held; later reads bring one more. */
  async function opening() {
    const queryClient = client();
    const { gateway: ws, sockets } = fakeGateway();
    gateways.push(ws);
    const held = Promise.withResolvers<Response>();
    const signals: (AbortSignal | undefined)[] = [];
    install((_url, init) => {
      signals.push(init.signal ?? undefined);
      return signals.length === 1
        ? held.promise
        : json({ messages: rows(2), has_more: false });
    });
    await login(ada.email, "password123");
    const shown: string[][] = [];
    const observer = new InfiniteQueryObserver(
      queryClient,
      options(queryClient),
    );
    const show = ({ data }: { data?: InfiniteData<MessagePage> }) => {
      const ids = flattenPages(data?.pages ?? []).map(({ id }) => id);
      if (ids.length !== (shown.at(-1)?.length ?? 0)) shown.push(ids);
    };
    const off = observer.subscribe(show);
    cleanups.push(() => {
      off();
      observer.destroy();
    });
    const attach = (readySpreadMs = 0) => {
      const detach = attachRealtimeRecovery(queryClient, takeStamp()!, ws, {
        readySpreadMs,
      });
      cleanups.push(detach);
      return detach;
    };
    const land = () =>
      held.resolve(json({ messages: rows(1), has_more: false }));
    const fail = () => held.resolve(json({}, 503));
    return { ws, sockets, signals, shown, attach, land, fail };
  }
  const settled = () => new Promise((done) => setTimeout(done));

  it("shows it, then reads once more for what the read missed", async () => {
    const { ws, sockets, signals, shown, attach, land } = await opening();
    attach();
    ws.start();
    sockets[0]!.emit("open");
    sockets[0]!.frame({ op: "ok", s: "server", c: "channel", n: 2 });
    await settled();
    expect(signals).toHaveLength(1);
    expect(signals[0]?.aborted).toBe(false);
    land();
    await vi.waitFor(() => expect(shown).toEqual([["m001"], ["m001", "m002"]]));
    await settled();
    expect(signals).toHaveLength(2);
  });

  it("reads once more even when navigation replaced the bridge meanwhile", async () => {
    const { ws, sockets, shown, attach, land } = await opening();
    const detach = attach();
    ws.start();
    sockets[0]!.emit("open");
    sockets[0]!.frame({ op: "ok", s: "server", c: "channel", n: 2 });
    detach();
    attach();
    land();
    await vi.waitFor(() => expect(shown).toEqual([["m001"], ["m001", "m002"]]));
  });

  it("sends one that failed once more, for the round and the subscribe together", async () => {
    const { ws, sockets, signals, shown, attach, fail } = await opening();
    attach();
    ws.start();
    sockets[0]!.emit("open");
    sockets[0]!.frame({ op: "ok", s: "server", c: "channel", n: 2 });
    await settled();
    fail();
    await vi.waitFor(() => expect(shown).toEqual([["m001", "m002"]]));
    await settled();
    expect(signals).toHaveLength(2);
  });

  it("sends one that failed before once, in the round, though a subscribe comes first", async () => {
    const { ws, sockets, signals, shown, attach, fail } = await opening();
    fail();
    await settled();
    vi.useFakeTimers();
    cleanups.push(() => vi.useRealTimers());
    attach(READY_SPREAD_MS);
    ws.start();
    sockets[0]!.emit("open");
    await vi.advanceTimersByTimeAsync(0);
    sockets[0]!.frame({ op: "ok", s: "server", c: "channel", n: 2 });
    await vi.advanceTimersByTimeAsync(READY_SPREAD_MS);
    expect(shown).toEqual([["m001", "m002"]]);
    expect(signals).toHaveLength(2);
  });

  it("does not send one again for a later subscribe alone", async () => {
    const { ws, sockets, signals, attach, fail } = await opening();
    ws.start();
    sockets[0]!.emit("open");
    // After the round of the connection.
    attach();
    sockets[0]!.frame({ op: "ok", s: "server", c: "channel", n: 2 });
    fail();
    await settled();
    await settled();
    expect(signals).toHaveLength(1);
  });

  describe("of a server that tries again by itself (GEL-1015)", () => {
    /** The detail, read up to three times, which the test answers. */
    async function reading() {
      const queryClient = client();
      const { gateway: ws, sockets } = fakeGateway();
      gateways.push(ws);
      const answers: ((ok: boolean) => void)[] = [];
      install(
        () =>
          new Promise((resolve) =>
            answers.push((ok) =>
              resolve(ok ? json({ id: "server" }) : json({}, 503)),
            ),
          ),
      );
      await login(ada.email, "password123");
      vi.useFakeTimers();
      cleanups.push(() => vi.useRealTimers());
      const observer = new QueryObserver(queryClient, {
        queryKey: serverKeys.detail(ada.id, takeStamp()!.generation, "server"),
        queryFn: ({ signal }) => api("/servers/server", { signal }),
        retry: 2,
      });
      cleanups.push(observer.subscribe(() => {}));
      cleanups.push(
        attachRealtimeRecovery(queryClient, takeStamp()!, ws, {
          readySpreadMs: 0,
        }),
      );
      const answer = async (ok = false) => {
        answers.at(-1)!(ok);
        await vi.advanceTimersByTimeAsync(0);
      };
      const connect = async () => {
        ws.start();
        sockets[0]!.emit("open");
        await vi.advanceTimersByTimeAsync(0);
      };
      return { observer, answers, answer, connect };
    }

    it("leaves it at its own tries when it fails after the connection", async () => {
      const { observer, answers, answer, connect } = await reading();
      await connect();
      for (const wait of [1_000, 2_000, 60_000]) {
        await answer();
        await vi.advanceTimersByTimeAsync(wait);
      }
      expect(answers).toHaveLength(3);
      expect(observer.getCurrentResult().status).toBe("error");
    });

    it("starts over at once when the connection comes between two tries", async () => {
      const { observer, answers, answer, connect } = await reading();
      await answer();
      await connect();
      expect(answers).toHaveLength(2);
      await answer(true);
      expect(observer.getCurrentResult().status).toBe("success");
      await vi.advanceTimersByTimeAsync(60_000);
      expect(answers).toHaveLength(2);
    });
  });

  it("gives it up after a reconnect, whose lost socket may have hidden events", async () => {
    const { ws, sockets, signals, shown, attach } = await opening();
    ws.start();
    sockets[0]!.emit("open");
    vi.useFakeTimers();
    cleanups.push(() => vi.useRealTimers());
    attach();
    sockets[0]!.close();
    await vi.advanceTimersByTimeAsync(0);
    sockets[1]!.emit("open");
    await vi.waitFor(() => expect(shown).toEqual([["m001", "m002"]]));
    expect(signals[0]?.aborted).toBe(true);
  });
});

describe("reading a history with older pages again after a reconnect (GEL-888)", () => {
  /** A channel with `count` messages, five pages of it loaded and on screen,
   * whose socket then drops. `reconnect` opens the next one. */
  async function scrolledBack(count: number) {
    const queryClient = client();
    const { gateway: ws, socket, sockets } = gateway();
    const server = {
      history: Array.from({ length: count }, (_, n) => rows(1, n + 1)[0]!),
      reads: 0,
      answer: (page: MessagePage): Response | Promise<Response> => json(page),
    };
    install((url) => {
      if (!url.pathname.endsWith("/messages")) return json([]);
      server.reads++;
      const before = url.searchParams.get("before");
      const limit = Number(url.searchParams.get("limit"));
      const eligible = server.history.filter(
        (row) => !before || encodeCursor(row) < before,
      );
      return server.answer({
        messages: eligible.slice(-limit),
        has_more: eligible.length > limit,
      });
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    socket.frame({ op: "ok", s: "server", c: "channel", n: 1 });
    const observer = new InfiniteQueryObserver(
      queryClient,
      options(queryClient),
    );
    const off = observer.subscribe(() => undefined);
    cleanups.push(() => {
      off();
      observer.destroy();
    });
    await vi.waitFor(() =>
      expect(observer.getCurrentResult().data).toBeTruthy(),
    );
    for (let page = 1; page < 5; page++) await observer.fetchNextPage();
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    server.reads = 0;
    socket.close();
    await vi.waitFor(() => expect(sockets).toHaveLength(2));
    return {
      queryClient,
      observer,
      server,
      reconnect: () => sockets[1]!.emit("open"),
    };
  }

  it("asks for all loaded pages at once, each one time", async () => {
    const { observer, server, reconnect } = await scrolledBack(400);
    // No page is answered before every one of them is asked for.
    const all = Promise.withResolvers<undefined>();
    server.answer = async (page) => {
      if (server.reads === 5) all.resolve(undefined);
      await all.promise;
      return json(page);
    };
    reconnect();
    await vi.waitFor(() => expect(server.reads).toBe(5));
    await vi.waitFor(() =>
      expect(observer.getCurrentResult().isFetching).toBe(false),
    );
    expect(server.reads).toBe(5);
  });

  it("shows what changed in old pages, though no event told of it", async () => {
    const { queryClient, observer, server, reconnect } =
      await scrolledBack(400);
    const loaded = flattenPages(cache(queryClient).pages);
    expect(loaded).toEqual(server.history.slice(-250));
    const [edited, deleted, boundary, reacted] = [170, 180, 250, 330].map(
      (n) => server.history[n]!,
    );
    // The first row of a page, whose cursor the next read begins at.
    expect(cache(queryClient).pages[2]!.messages[0]).toEqual(boundary);
    server.history = [
      ...server.history
        .filter((row) => row !== deleted && row !== boundary)
        .map((row) =>
          row === edited
            ? { ...row, content: "edited meanwhile", revision: 2 }
            : row === reacted
              ? {
                  ...row,
                  reactions: [{ emoji: "👍", user_ids: ["user-b"] }],
                  revision: 2,
                }
              : row,
        ),
      ...Array.from({ length: 3 }, (_, n) => rows(1, 401 + n)[0]!),
    ];
    reconnect();
    // All of it, and still down to the row the reader had reached.
    await vi.waitFor(() =>
      expect(flattenPages(cache(queryClient).pages)).toEqual(
        server.history.slice(150),
      ),
    );
    while (observer.getCurrentResult().hasNextPage)
      await observer.fetchNextPage();
    expect(flattenPages(cache(queryClient).pages)).toEqual(server.history);
  });

  it("leaves no hole when more was missed than one read holds", async () => {
    const { queryClient, server, reconnect } = await scrolledBack(400);
    server.history = [
      ...server.history,
      ...Array.from({ length: 300 }, (_, n) => rows(1, 401 + n)[0]!),
    ];
    reconnect();
    await vi.waitFor(() =>
      expect(flattenPages(cache(queryClient).pages)).toEqual(
        server.history.slice(150),
      ),
    );
  });

  it("ends where the history now ends when the older messages are gone", async () => {
    const { queryClient, observer, server, reconnect } =
      await scrolledBack(400);
    server.history = server.history.slice(-70);
    reconnect();
    await vi.waitFor(() =>
      expect(flattenPages(cache(queryClient).pages)).toEqual(server.history),
    );
    expect(observer.getCurrentResult().hasNextPage).toBe(false);
  });

  it("keeps what is shown when one of the pages fails", async () => {
    const { queryClient, observer, server, reconnect } =
      await scrolledBack(400);
    const shown = flattenPages(cache(queryClient).pages);
    server.answer = (page) =>
      server.reads === 3 ? json({ error: "internal" }, 503) : json(page);
    reconnect();
    await vi.waitFor(() =>
      expect(observer.getCurrentResult().isRefetchError).toBe(true),
    );
    expect(flattenPages(cache(queryClient).pages)).toEqual(shown);
  });
});

describe("private DM discovery and topicless resync", () => {
  it("resync fetches lists with no existing topics or cache, subscribes newly discovered DMs and reads first history", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    const calls = install((url) => {
      if (url.pathname === "/api/dms") return json([{ id: "first-dm" }]);
      if (url.pathname === "/api/servers")
        return json([{ id: "joined-server" }]);
      if (url.pathname === "/api/channels/first-dm/messages")
        return json({
          messages: [{ ...rows(1)[0]!, channel_id: "first-dm", revision: 1 }],
          has_more: false,
        });
      throw new Error(`Unexpected path ${url.pathname}`);
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    socket.frame({ op: "resync" });
    await vi.waitFor(() =>
      expect(calls).toContain("/api/channels/first-dm/messages"),
    );
    await vi.waitFor(() =>
      expect(
        queryClient.getQueryData<InfiniteData<MessagePage>>(
          messageKeys.channel(stamp.userId, stamp.generation, "first-dm"),
        )?.pages[0]?.messages,
      ).toHaveLength(1),
    );
    expect(socket.sent.map((s) => JSON.parse(s))).toContainEqual({
      op: "s",
      s: "first-dm",
      c: "first-dm",
    });
    expect(
      queryClient.getQueryData(dmKeys.list(stamp.userId, stamp.generation)),
    ).toEqual([{ id: "first-dm" }]);
  });
  it("coalesces duplicate discovery and cannot subscribe unconfirmed foreign IDs", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    let lists = 0;
    install((url) => {
      if (url.pathname === "/api/dms") {
        lists++;
        return json([{ id: "allowed" }]);
      }
      if (url.pathname === "/api/servers") return json([]);
      return json({
        messages: [{ ...rows(1)[0]!, channel_id: "allowed", revision: 1 }],
        has_more: false,
      });
    });
    await login(ada.email, "password123");
    cleanups.push(attachRealtimeRecovery(queryClient, takeStamp()!, ws));
    socket.frame({ op: "dm", c: "allowed" });
    socket.frame({ op: "dm", c: "allowed" });
    socket.frame({ op: "dm", c: "foreign" });
    await vi.waitFor(() =>
      expect(socket.sent.map((s) => JSON.parse(s))).toContainEqual({
        op: "s",
        s: "allowed",
        c: "allowed",
      }),
    );
    expect(lists).toBe(1);
    expect(
      socket.sent.map((s) => JSON.parse(s)).some((s) => s.c === "foreign"),
    ).toBe(false);
  });
  // GEL-282: closing on another device announces the DM with this frame.
  it("drops a DM from the cached list once the server no longer lists it", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    install((url) => {
      if (url.pathname === "/api/dms") return json([{ id: "kept" }]);
      if (url.pathname === "/api/servers") return json([]);
      return json({ messages: [], has_more: false });
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    const list = dmKeys.list(stamp.userId, stamp.generation);
    queryClient.setQueryData(list, [{ id: "closed" }, { id: "kept" }]);
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    socket.frame({ op: "dm", c: "closed" });
    await vi.waitFor(() =>
      expect(queryClient.getQueryData(list)).toEqual([{ id: "kept" }]),
    );
  });
  it("preserves first-message deltas arriving while the discovered REST history is held", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    const held = Promise.withResolvers<Response>();
    const calls = install((url) => {
      if (url.pathname === "/api/dms") return json([{ id: "first-dm" }]);
      if (url.pathname === "/api/servers") return json([]);
      return held.promise;
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    const offEvent = ws.onEvent((event) =>
      applyChannelEvent(queryClient, stamp.userId, stamp.generation, event),
    );
    cleanups.push(offEvent);
    socket.frame({ op: "dm", c: "first-dm" });
    await vi.waitFor(() =>
      expect(calls).toContain("/api/channels/first-dm/messages"),
    );
    const first = { ...rows(1)[0]!, channel_id: "first-dm", revision: 10 };
    socket.frame({
      op: "e",
      s: "first-dm",
      c: "first-dm",
      ep: "epoch",
      n: 1,
      t: "c",
      r: 10,
      d: first,
    });
    held.resolve(json({ messages: [], has_more: false }));
    await vi.waitFor(() =>
      expect(
        queryClient.getQueryData<InfiniteData<MessagePage>>(
          messageKeys.channel(stamp.userId, stamp.generation, "first-dm"),
        )?.pages[0]?.messages,
      ).toEqual([first]),
    );
  });
  it("a failed discovery has no tight retry loop and reconnect retries it", async () => {
    const queryClient = client();
    const { gateway: ws, socket, sockets } = gateway();
    let failing = true;
    let lists = 0;
    install((url) => {
      if (url.pathname === "/api/dms") {
        lists++;
        return failing
          ? json({ error: "unavailable" }, 503)
          : json([{ id: "first-dm" }]);
      }
      if (url.pathname === "/api/servers") return json([]);
      return json({ messages: [], has_more: false });
    });
    await login(ada.email, "password123");
    // No random wait after the reconnect: it may outlast `waitFor`.
    cleanups.push(
      attachRealtimeRecovery(queryClient, takeStamp()!, ws, {
        readySpreadMs: 0,
      }),
    );
    socket.frame({ op: "dm", c: "first-dm" });
    await vi.waitFor(() => expect(lists).toBe(1));
    await new Promise((r) => setTimeout(r, 30));
    expect(lists).toBe(1);
    failing = false;
    socket.close();
    await vi.waitFor(() => expect(sockets).toHaveLength(2));
    sockets[1]!.emit("open");
    await vi.waitFor(() =>
      expect(sockets[1]!.sent.map((s) => JSON.parse(s))).toContainEqual({
        op: "s",
        s: "first-dm",
        c: "first-dm",
      }),
    );
  });
  it("a held discovery after same-account session replacement cannot subscribe or fetch history", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    const held = Promise.withResolvers<Response>();
    const calls = install((url) =>
      url.pathname === "/api/dms" ? held.promise : json([]),
    );
    await login(ada.email, "password123");
    cleanups.push(attachRealtimeRecovery(queryClient, takeStamp()!, ws));
    socket.frame({ op: "dm", c: "old-dm" });
    await vi.waitFor(() => expect(calls).toContain("/api/dms"));
    await login(ada.email, "password123");
    held.resolve(json([{ id: "old-dm" }]));
    await new Promise((r) => setTimeout(r, 30));
    expect(
      socket.sent.map((s) => JSON.parse(s)).some((s) => s.c === "old-dm"),
    ).toBe(false);
    expect(calls.some((path) => path.includes("/channels/old-dm"))).toBe(false);
  });
  it("resync reads a first history only for DMs that were not listed before", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    const calls = install((url) => {
      if (url.pathname === "/api/dms")
        return json([{ id: "dm-a" }, { id: "dm-b" }, { id: "dm-c" }]);
      if (url.pathname === "/api/servers") return json([]);
      if (url.pathname === "/api/channels/dm-c/messages")
        return json({
          messages: [{ ...rows(1)[0]!, channel_id: "dm-c", revision: 1 }],
          has_more: false,
        });
      throw new Error(`Unexpected path ${url.pathname}`);
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    queryClient.setQueryData(dmKeys.list(stamp.userId, stamp.generation), [
      { id: "dm-a" },
      { id: "dm-b" },
    ]);
    ws.setTopics([
      { s: "dm-a", c: "dm-a" },
      { s: "dm-b", c: "dm-b" },
    ]);
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    socket.frame({ op: "resync" });
    // The resync itself re-sends the resume frames of the known topics.
    const sentBefore = socket.sent.length;
    socket.frame({ op: "ok", s: "dm-a", c: "dm-a", n: 3 });
    socket.frame({ op: "ok", s: "dm-b", c: "dm-b", n: 4 });
    await vi.waitFor(() => expect(ws.pendingResync).toBeUndefined());
    await vi.waitFor(() => expect(ws.gapRecoveries()).toEqual([]));
    expect(ws.cursorsSnapshot.get("c:dm-a")).toBe(3);
    expect(ws.cursorsSnapshot.get("c:dm-b")).toBe(4);
    expect(calls.filter((path) => path.startsWith("/api/channels/"))).toEqual([
      "/api/channels/dm-c/messages",
    ]);
    const frames = socket.sent.slice(sentBefore).map((s) => JSON.parse(s));
    expect(frames).toContainEqual({ op: "s", s: "dm-c", c: "dm-c" });
    expect(frames.some((f) => f.s === "dm-a" || f.s === "dm-b")).toBe(false);
    expect(
      queryClient.getQueryData<InfiniteData<MessagePage>>(
        messageKeys.channel(stamp.userId, stamp.generation, "dm-c"),
      )?.pages[0]?.messages,
    ).toHaveLength(1);
  });
  it("an announced DM is read again even when it is listed and its history is cached", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    let reads = 0;
    install((url) => {
      if (url.pathname === "/api/dms") return json([{ id: "dm-a" }]);
      if (url.pathname === "/api/servers") return json([]);
      if (url.pathname === "/api/channels/dm-a/messages") {
        reads++;
        return json({
          messages: [{ ...rows(1)[0]!, channel_id: "dm-a", revision: 1 }],
          has_more: false,
        });
      }
      throw new Error(`Unexpected path ${url.pathname}`);
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    queryClient.setQueryData(dmKeys.list(stamp.userId, stamp.generation), [
      { id: "dm-a" },
    ]);
    await queryClient.fetchInfiniteQuery(
      messageQueryOptions(queryClient, stamp.userId, stamp.generation, "dm-a"),
    );
    expect(reads).toBe(1);
    ws.setTopics([{ s: "dm-a", c: "dm-a" }]);
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    socket.frame({ op: "dm", c: "dm-a" });
    expect(ws.dmDiscoveries()).toEqual(["dm-a"]);
    await vi.waitFor(() => expect(ws.dmDiscoveries()).toEqual([]));
    // The cached history is off screen, so only the announced read runs.
    expect(reads).toBe(2);
  });
  it("a DM announcement reads only the announced history, not every listed DM", async () => {
    const queryClient = client();
    const { gateway: ws, socket } = gateway();
    const calls = install((url) => {
      if (url.pathname === "/api/dms")
        return json([{ id: "dm-a" }, { id: "dm-x" }, { id: "dm-b" }]);
      if (url.pathname === "/api/servers") return json([]);
      if (url.pathname === "/api/channels/dm-b/messages")
        return json({ messages: [], has_more: false });
      throw new Error(`Unexpected path ${url.pathname}`);
    });
    await login(ada.email, "password123");
    const stamp = takeStamp()!;
    queryClient.setQueryData(dmKeys.list(stamp.userId, stamp.generation), [
      { id: "dm-a" },
      { id: "dm-x" },
    ]);
    ws.setTopics([
      { s: "dm-a", c: "dm-a" },
      { s: "dm-x", c: "dm-x" },
    ]);
    cleanups.push(
      attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
    );
    const sentBefore = socket.sent.length;
    socket.frame({ op: "dm", c: "dm-b" });
    await vi.waitFor(() => expect(ws.dmDiscoveries()).toEqual([]));
    expect(calls.filter((path) => path.startsWith("/api/channels/"))).toEqual([
      "/api/channels/dm-b/messages",
    ]);
    expect(socket.sent.slice(sentBefore).map((s) => JSON.parse(s))).toEqual([
      { op: "s", s: "dm-b", c: "dm-b" },
    ]);
  });
});

it("a second private DM announcement during a held list gets another authoritative discovery read", async () => {
  const queryClient = client();
  const { gateway: ws, socket } = gateway();
  const firstList = Promise.withResolvers<Response>();
  let reads = 0;
  install((url) => {
    if (url.pathname === "/api/dms")
      return ++reads === 1
        ? firstList.promise
        : json([{ id: "first" }, { id: "second" }]);
    if (url.pathname === "/api/servers") return json([]);
    return json({ messages: [], has_more: false });
  });
  await login(ada.email, "password123");
  const stamp = takeStamp()!;
  cleanups.push(
    attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
  );
  socket.frame({ op: "dm", c: "first" });
  await vi.waitFor(() => expect(reads).toBe(1));
  socket.frame({ op: "dm", c: "second" });
  firstList.resolve(json([{ id: "first" }]));
  await vi.waitFor(() =>
    expect(socket.sent.map((s) => JSON.parse(s))).toContainEqual({
      op: "s",
      s: "second",
      c: "second",
    }),
  );
  expect(
    queryClient.getQueryData(dmKeys.list(stamp.userId, stamp.generation)),
  ).toEqual([{ id: "first" }, { id: "second" }]);
});

it("a canonical 404 for an open deleted history does not block recovery of surviving topics", async () => {
  const queryClient = client();
  const { gateway: ws, socket } = gateway();
  let removed = false;
  install((url) => {
    if (url.pathname === "/api/channels/deleted/messages")
      return removed
        ? json({ error: "not_found" }, 404)
        : json({ messages: rows(1), has_more: false });
    return json({ messages: rows(1), has_more: false });
  });
  await login(ada.email, "password123");
  const stamp = takeStamp()!;
  const gone = messageQueryOptions(
    queryClient,
    stamp.userId,
    stamp.generation,
    "deleted",
  );
  await queryClient.fetchInfiniteQuery(gone);
  const observer = new InfiniteQueryObserver(queryClient, gone);
  const off = observer.subscribe(() => undefined);
  cleanups.push(() => {
    off();
    observer.destroy();
  });
  await queryClient.fetchInfiniteQuery(options(queryClient));
  ws.setTopics([
    { s: "server", c: "deleted" },
    { s: "server", c: "channel" },
  ]);
  cleanups.push(
    attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
  );
  removed = true;
  socket.frame({ op: "gap", s: "server", c: "channel", ep: "epoch" });
  socket.frame({ op: "ok", s: "server", c: "channel", ep: "epoch", n: 2 });
  await vi.waitFor(() => expect(ws.cursorsSnapshot.get("c:channel")).toBe(2));
  expect(queryClient.getQueryData(gone.queryKey)).toBeUndefined();
  expect(queryClient.getQueryState(gone.queryKey)?.error).toMatchObject({
    code: "not_found",
  });
  expect(ws.gapRecoveries()).toEqual([]);
  expect(socket.sent.map((s) => JSON.parse(s))).toContainEqual({
    op: "u",
    s: "server",
    c: "deleted",
  });
});

it("a blocked server's cached detail error does not block gap recovery or resync", async () => {
  const queryClient = client();
  const { gateway: ws, socket } = gateway();
  install((url) => {
    if (url.pathname === "/api/servers/blocked")
      return json({ error: "server_blocked" }, 403);
    if (url.pathname === "/api/dms" || url.pathname === "/api/servers")
      return json([]);
    return json({ messages: rows(1), has_more: false });
  });
  await login(ada.email, "password123");
  const stamp = takeStamp()!;
  const detail = {
    queryKey: serverKeys.detail(stamp.userId, stamp.generation, "blocked"),
    queryFn: ({ signal }: { signal: AbortSignal }) =>
      getServer("blocked", signal),
    retry: false as const,
  };
  // Kept on screen, as the blocked notice keeps it.
  const observer = new QueryObserver(queryClient, detail);
  const off = observer.subscribe(() => undefined);
  cleanups.push(() => {
    off();
    observer.destroy();
  });
  await vi.waitFor(() =>
    expect(queryClient.getQueryState(detail.queryKey)?.error).toMatchObject({
      code: "server_blocked",
    }),
  );
  await observe(queryClient);
  const resynced = vi.spyOn(ws, "completeResync");
  cleanups.push(
    attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
  );
  socket.frame({ op: "gap", s: "server", c: "channel", ep: "epoch" });
  socket.frame({ op: "ok", s: "server", c: "channel", ep: "epoch", n: 2 });
  await vi.waitFor(() => expect(ws.cursorsSnapshot.get("c:channel")).toBe(2));
  expect(ws.gapRecoveries()).toEqual([]);
  socket.frame({ op: "resync" });
  await vi.waitFor(() => expect(resynced).toHaveBeenCalled());
  expect(queryClient.getQueryState(detail.queryKey)?.error).toMatchObject({
    code: "server_blocked",
  });
});

it("an off-screen history is only invalidated and reads its canonical snapshot when opened", async () => {
  const queryClient = client();
  const { gateway: ws, socket } = gateway();
  let history = rows(2);
  const calls = install(() => json({ messages: history, has_more: false }));
  await login(ada.email, "password123");
  const stamp = takeStamp()!;
  await queryClient.fetchInfiniteQuery(options(queryClient));
  cleanups.push(
    attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
  );
  cleanups.push(
    ws.onEvent((event) =>
      applyChannelEvent(queryClient, stamp.userId, stamp.generation, event),
    ),
  );
  socket.frame({ op: "ok", s: "server", c: "channel", n: 2 });
  // A message lands in the gap and is never delivered live.
  history = [...history, ...rows(1, 3)];
  socket.frame({ op: "gap", s: "server", c: "channel" });
  socket.frame({ op: "ok", s: "server", c: "channel", n: 3 });
  await vi.waitFor(() => expect(ws.gapRecoveries()).toEqual([]));
  expect(calls.filter((path) => path.includes("/messages"))).toHaveLength(1);
  expect(ws.cursorsSnapshot.get("c:channel")).toBe(3);
  const key = options(queryClient).queryKey;
  expect(queryClient.getQueryState(key)?.isInvalidated).toBe(true);
  // A live event patches the hole-y cache but keeps it invalidated.
  const live = rows(1, 4)[0]!;
  history = [...history, live];
  socket.frame({
    op: "e",
    t: "c",
    s: "server",
    c: "channel",
    n: 4,
    i: live.id,
    d: live,
  });
  expect(flattenPages(cache(queryClient).pages).map((row) => row.id)).toEqual([
    "m001",
    "m002",
    "m004",
  ]);
  expect(queryClient.getQueryState(key)?.isInvalidated).toBe(true);
  await observe(queryClient);
  await vi.waitFor(() =>
    expect(flattenPages(cache(queryClient).pages)).toEqual(history),
  );
  expect(calls.filter((path) => path.includes("/messages"))).toHaveLength(2);
});

it("says on the window when the history rereads it started have landed", async () => {
  const queryClient = client();
  const { gateway: ws, sockets } = fakeGateway();
  gateways.push(ws);
  let reads = 0;
  install(() => json({ messages: rows(1, ++reads), has_more: false }));
  await login(ada.email, "password123");
  const stamp = takeStamp()!;
  await observe(queryClient);
  // The E2E probe waits for these before it changes a row (GEL-609).
  // The session reads its shared cookie state from the window's storage.
  const target = Object.assign(new EventTarget(), {
    localStorage: { getItem: () => null, setItem: () => undefined },
  });
  vi.stubGlobal("window", target);
  const landed: unknown[] = [];
  target.addEventListener("gelabber:realtime-read", (event) =>
    landed.push((event as CustomEvent).detail),
  );
  cleanups.push(
    attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
  );
  ws.start();
  sockets[0]!.emit("open");
  await vi.waitFor(() => expect(landed).toEqual([{ round: true }]));
  expect(reads).toBe(2);
  sockets[0]!.frame({ op: "ok", s: "server", c: "channel", n: 1 });
  await vi.waitFor(() =>
    expect(landed).toEqual([{ round: true }, { channel: "channel" }]),
  );
  expect(reads).toBe(3);
});

it("spreads the refetch after a reconnect and folds the resume gaps into it", async () => {
  vi.useFakeTimers();
  cleanups.push(() => vi.useRealTimers());
  vi.spyOn(Math, "random").mockReturnValue(0.5);
  const queryClient = client();
  const { gateway: ws, socket, sockets } = gateway();
  let reads = 0;
  install(() => json({ messages: rows(1, ++reads), has_more: false }));
  await login(ada.email, "password123");
  const stamp = takeStamp()!;
  // Subscribed before the channel is opened: no first-subscribe race.
  socket.frame({ op: "ok", s: "server", c: "channel", n: 1 });
  await observe(queryClient);
  cleanups.push(attachRealtimeRecovery(queryClient, stamp, ws));
  socket.close();
  await vi.advanceTimersByTimeAsync(0);
  sockets[1]!.emit("open");
  // The answers to the resume frames arrive in later tasks.
  await vi.advanceTimersByTimeAsync(0);
  sockets[1]!.frame({ op: "gap", s: "server", c: "channel" });
  sockets[1]!.frame({ op: "ok", s: "server", c: "channel", n: 6 });
  await vi.advanceTimersByTimeAsync(READY_SPREAD_MS / 2 - 1);
  expect(reads).toBe(1);
  await vi.advanceTimersByTimeAsync(1);
  await vi.waitFor(() => expect(ws.gapRecoveries()).toEqual([]));
  // One refetch covers the reconnect and the gap it reported.
  expect(reads).toBe(2);
  expect(ws.cursorsSnapshot.get("c:channel")).toBe(6);
});

describe("the reads after a reconnect wait for the subscribes (GEL-1026)", () => {
  /** An open channel, subscribed, whose socket was lost and is back. The
   * server's history grows with `write`. */
  async function back() {
    vi.useFakeTimers();
    cleanups.push(() => vi.useRealTimers());
    const queryClient = client();
    const { gateway: ws, socket, sockets } = gateway();
    let written = 1;
    let reads = 0;
    install(() => {
      reads++;
      return json({ messages: rows(written), has_more: false });
    });
    await login(ada.email, "password123");
    ws.setTopics([{ s: "server" }, { s: "server", c: "channel" }]);
    socket.frame({ op: "ok", s: "server", n: 1 });
    socket.frame({ op: "ok", s: "server", c: "channel", n: 1 });
    await observe(queryClient);
    cleanups.push(
      attachRealtimeRecovery(queryClient, takeStamp()!, ws, {
        readySpreadMs: 0,
      }),
    );
    // What the first acknowledgement asked for has landed.
    await vi.advanceTimersByTimeAsync(10);
    reads = 0;
    socket.close();
    await vi.advanceTimersByTimeAsync(0);
    sockets[1]!.emit("open");
    await vi.advanceTimersByTimeAsync(10);
    return {
      ws,
      server: sockets[1]!,
      next: () => sockets[2]!,
      write: () => void written++,
      reads: () => reads,
      shown: () => cache(queryClient).pages[0]!.messages.length,
    };
  }

  it("reads once, and has what was written until the last answer", async () => {
    const { ws, server, write, reads, shown } = await back();
    // A gap known early does not start a round of its own.
    server.frame({ op: "gap", s: "server", c: "channel" });
    write();
    server.frame({ op: "ok", s: "server", c: "channel", n: 2 });
    await vi.advanceTimersByTimeAsync(1_000);
    expect(reads()).toBe(0);
    write();
    server.frame({ op: "ok", s: "server", n: 1 });
    await vi.advanceTimersByTimeAsync(10);
    expect(reads()).toBe(1);
    expect(shown()).toBe(3);
    expect(ws.gapRecoveries()).toEqual([]);
    expect(ws.cursorsSnapshot.get("c:channel")).toBe(2);
  });

  it("reads anyway when a subscribe is never answered", async () => {
    const { server, write, reads, shown } = await back();
    server.frame({ op: "ok", s: "server", n: 1 });
    write();
    await vi.advanceTimersByTimeAsync(CATCH_UP_LIMIT_MS - 20);
    expect(reads()).toBe(0);
    await vi.advanceTimersByTimeAsync(20);
    expect(reads()).toBe(1);
    expect(shown()).toBe(2);
  });

  it("a socket lost while it waits hands the round to the next one", async () => {
    const { ws, server, next, write, reads, shown } = await back();
    server.frame({ op: "gap", s: "server", c: "channel" });
    server.close();
    await vi.advanceTimersByTimeAsync(300);
    next().emit("open");
    write();
    next().frame({ op: "ok", s: "server", n: 1 });
    await vi.advanceTimersByTimeAsync(10);
    expect(reads()).toBe(0);
    next().frame({ op: "ok", s: "server", c: "channel", n: 2 });
    await vi.advanceTimersByTimeAsync(10);
    expect(reads()).toBe(1);
    expect(shown()).toBe(2);
    expect(ws.gapRecoveries()).toEqual([]);
  });
});

it("a second reconnect during the spread joins the waiting round", async () => {
  vi.useFakeTimers();
  cleanups.push(() => vi.useRealTimers());
  vi.spyOn(Math, "random").mockReturnValue(0.5);
  const queryClient = client();
  const { gateway: ws, socket, sockets } = gateway();
  let reads = 0;
  install(() => json({ messages: rows(1, ++reads), has_more: false }));
  await login(ada.email, "password123");
  const stamp = takeStamp()!;
  await observe(queryClient);
  cleanups.push(attachRealtimeRecovery(queryClient, stamp, ws));
  socket.close();
  await vi.advanceTimersByTimeAsync(0);
  sockets[1]!.emit("open");
  await vi.advanceTimersByTimeAsync(300);
  sockets[1]!.close();
  // That socket was up only briefly: its reconnect backs off (200 ms × 0.75).
  await vi.advanceTimersByTimeAsync(150);
  sockets[2]!.emit("open");
  // The first wait still ends on time; the second reconnect adds none.
  await vi.advanceTimersByTimeAsync(READY_SPREAD_MS / 2 - 451);
  expect(reads).toBe(1);
  await vi.advanceTimersByTimeAsync(1);
  expect(reads).toBe(2);
  await vi.advanceTimersByTimeAsync(READY_SPREAD_MS * 2);
  expect(reads).toBe(2);
});

it("a resync during the spread joins the waiting round", async () => {
  vi.useFakeTimers();
  cleanups.push(() => vi.useRealTimers());
  vi.spyOn(Math, "random").mockReturnValue(0.5);
  const queryClient = client();
  const { gateway: ws, socket, sockets } = gateway();
  const calls = install((url) =>
    url.pathname === "/api/dms" || url.pathname === "/api/servers"
      ? json([])
      : json({ messages: rows(1), has_more: false }),
  );
  await login(ada.email, "password123");
  const stamp = takeStamp()!;
  await observe(queryClient);
  cleanups.push(attachRealtimeRecovery(queryClient, stamp, ws));
  socket.close();
  await vi.advanceTimersByTimeAsync(0);
  sockets[1]!.emit("open");
  await vi.advanceTimersByTimeAsync(100);
  sockets[1]!.frame({ op: "resync" });
  expect(ws.pendingResync).toBeDefined();
  await vi.advanceTimersByTimeAsync(READY_SPREAD_MS / 2 - 101);
  expect(calls.filter((path) => path.includes("/messages"))).toHaveLength(1);
  await vi.advanceTimersByTimeAsync(1);
  // The first wait still ends on time and the round carries the resync.
  expect(calls.filter((path) => path.includes("/messages"))).toHaveLength(2);
  await vi.waitFor(() => expect(ws.pendingResync).toBeUndefined());
  await vi.advanceTimersByTimeAsync(READY_SPREAD_MS * 2);
  expect(calls.filter((path) => path === "/api/dms")).toHaveLength(1);
  expect(calls.filter((path) => path === "/api/servers")).toHaveLength(1);
  expect(calls.filter((path) => path.includes("/messages"))).toHaveLength(2);
});

it("reads the account again on a reconnect, for a status set meanwhile (GEL-111)", async () => {
  const { gateway: ws, socket, sockets } = gateway();
  const status = {
    status_text: "Im Bus",
    status_emoji: "🚌",
    status_until: "2026-12-21T20:00:00Z",
  };
  install((url) =>
    json(url.pathname === "/api/me" ? { ...ada, ...status } : []),
  );
  await login(ada.email, "password123");
  cleanups.push(followSession(ws));
  expect(useSession.getState().user).toEqual(ada);
  socket.close();
  await vi.waitFor(() => expect(sockets).toHaveLength(2));
  sockets[1]!.emit("open");
  await vi.waitFor(() =>
    expect(useSession.getState().user).toMatchObject(status),
  );
});

it("DM and topicless resync received before bridge attachment remain recoverable", async () => {
  const queryClient = client();
  const { gateway: ws, socket } = gateway();
  install((url) =>
    url.pathname === "/api/dms"
      ? json([{ id: "first-dm" }])
      : url.pathname === "/api/servers"
        ? json([])
        : json({ messages: rows(1), has_more: false }),
  );
  await login(ada.email, "password123");
  const stamp = takeStamp()!;
  socket.frame({ op: "resync" });
  socket.frame({ op: "dm", c: "first-dm" });
  expect(ws.pendingResync).toBeDefined();
  expect(ws.dmDiscoveries()).toEqual(["first-dm"]);
  cleanups.push(
    attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
  );
  await vi.waitFor(() => expect(ws.dmDiscoveries()).toEqual([]));
  expect(ws.pendingResync).toBeUndefined();
  expect(
    queryClient.getQueryData<InfiniteData<MessagePage>>(
      messageKeys.channel(stamp.userId, stamp.generation, "first-dm"),
    )?.pages[0]?.messages,
  ).toHaveLength(1);
});

it("navigation replacing a bridge while discovery is held retains its pending DM intent", async () => {
  const queryClient = client();
  const { gateway: ws, socket } = gateway();
  const oldResponse = Promise.withResolvers<Response>();
  let reads = 0;
  install((url) =>
    url.pathname === "/api/dms"
      ? ++reads === 1
        ? oldResponse.promise
        : json([{ id: "first-dm" }])
      : url.pathname === "/api/servers"
        ? json([])
        : json({ messages: rows(1), has_more: false }),
  );
  await login(ada.email, "password123");
  const stamp = takeStamp()!;
  const oldBridge = attachRealtimeRecovery(queryClient, stamp, ws, {
    readySpreadMs: 0,
  });
  socket.frame({ op: "dm", c: "first-dm" });
  await vi.waitFor(() => expect(reads).toBe(1));
  oldBridge();
  cleanups.push(
    attachRealtimeRecovery(queryClient, stamp, ws, { readySpreadMs: 0 }),
  );
  await vi.waitFor(() => expect(ws.dmDiscoveries()).toEqual([]));
  oldResponse.resolve(json([]));
  await new Promise((r) => setTimeout(r, 20));
  expect(
    queryClient.getQueryData(dmKeys.list(stamp.userId, stamp.generation)),
  ).toEqual([{ id: "first-dm" }]);
  expect(socket.sent.map((s) => JSON.parse(s))).toContainEqual({
    op: "s",
    s: "first-dm",
    c: "first-dm",
  });
});

describe("server access changes", () => {
  const event = (overrides: Partial<ChatEvent>): ChatEvent => ({
    op: "e",
    t: "e",
    s: "s1",
    n: 4,
    d: { k: "a" },
    ...overrides,
  });

  it('recognises {"k":"a"} on the server topic only', () => {
    expect(isAccessChange(event({}))).toBe(true);
    expect(isAccessChange(event({ c: "channel" }))).toBe(false);
    expect(isAccessChange(event({ t: "d", i: "user-a" }))).toBe(false);
    expect(isAccessChange(event({ d: { k: "b" } }))).toBe(false);
    expect(isAccessChange(event({ d: null }))).toBe(false);
    expect(isAccessChange(event({ d: undefined }))).toBe(false);
  });

  it("invalidates the server's detail and the server list, nothing else", () => {
    const queryClient = client();
    const detail = serverKeys.detail("user-a", 1, "s1");
    const other = serverKeys.detail("user-a", 1, "s2");
    const list = serverKeys.list("user-a", 1);
    const history = messageKeys.channel("user-a", 1, "channel");
    for (const key of [detail, other, list, history])
      queryClient.setQueryData(key, {});

    refetchOnAccessChange(queryClient, "user-a", 1, "s1");

    const stale = (key: readonly unknown[]) =>
      queryClient.getQueryState(key)?.isInvalidated;
    expect(stale(detail)).toBe(true);
    expect(stale(list)).toBe(true);
    expect(stale(other)).toBe(false);
    expect(stale(history)).toBe(false);
  });
});

describe("a member's account deleted, and ownership moved (#519)", () => {
  const event = (overrides: Partial<ChatEvent>): ChatEvent => ({
    op: "e",
    t: "e",
    s: "s1",
    n: 5,
    d: { k: "o", owner_id: "user-b" },
    ...overrides,
  });

  it('recognises {"k":"o"} on the server topic only', () => {
    expect(isOwnerChange(event({}))).toBe(true);
    expect(isOwnerChange(event({ c: "channel" }))).toBe(false);
    expect(isOwnerChange(event({ d: { k: "a" } }))).toBe(false);
    expect(isOwnerChange(event({ t: "d", i: "user-b" }))).toBe(false);
    expect(isOwnerChange(event({ d: null }))).toBe(false);
    expect(isAccessChange(event({}))).toBe(false);
  });

  it('removes the member and their cached messages on {"k":"x"}', () => {
    const queryClient = client();
    const member = (user_id: string) => ({ user_id, name: user_id });
    queryClient.setQueryData(serverKeys.detail("user-a", 1, "s1"), {
      id: "s1",
      channels: [{ id: "channel" }, { id: "quiet" }],
      members: [member("user-a"), member("gone"), member("user-c")],
    });
    const [first, second, third] = rows(3);
    const pages = (messages: Message[]) => ({
      pages: [{ messages, has_more: false }],
      pageParams: [undefined],
    });
    const byGone = (message: Message): Message => ({
      ...message,
      author: { id: "gone", name: "Gone", avatar_url: null },
    });
    queryClient.setQueryData(
      messageKeys.channel("user-a", 1, "channel"),
      pages([byGone(first!), second!, byGone(third!)]),
    );
    const elsewhere = { ...byGone(first!), id: "elsewhere" };
    queryClient.setQueryData(
      messageKeys.channel("user-a", 1, "other-server-channel"),
      pages([elsewhere]),
    );

    // A post is in no channel list: its card or its unread row says whose
    // it is.
    const scope = { userId: "user-a", generation: 1 };
    const post = (id: string, server_id: string) => {
      queryClient.setQueryData(postKeys.card(scope, id), {
        id,
        server_id,
        author: { id: "user-c", name: "C", avatar_url: null },
      });
    };
    post("post", "s1");
    post("other-server-post", "s2");
    queryClient.setQueryData(readKey(scope), [
      { channel_id: "followed", server_id: "s1", forum_id: "forum" },
    ]);
    for (const id of ["post", "other-server-post", "followed"])
      queryClient.setQueryData(
        messageKeys.channel("user-a", 1, id),
        pages([{ ...byGone(first!), id: `${id}-1` }, second!]),
      );

    applyAccountDeleted(queryClient, "user-a", 1, "s1", "gone");

    const detail = queryClient.getQueryData<{
      members: { user_id: string }[];
    }>(serverKeys.detail("user-a", 1, "s1"));
    expect(detail?.members.map((m) => m.user_id)).toEqual(["user-a", "user-c"]);
    const left = (channel: string) =>
      queryClient
        .getQueryData<InfiniteData<MessagePage>>(
          messageKeys.channel("user-a", 1, channel),
        )!
        .pages.flatMap((page) => page.messages.map((m) => m.id));
    expect(left("channel")).toEqual([second!.id]);
    expect(left("post")).toEqual([second!.id]);
    expect(left("followed")).toEqual([second!.id]);
    expect(left("other-server-post")).toHaveLength(2);
    // Only the server's own channels are touched.
    expect(left("other-server-channel")).toEqual(["elsewhere"]);
  });

  it('the bridge reloads the server and the list on {"k":"o"}', () => {
    const queryClient = client();
    const detail = serverKeys.detail("user-a", 1, "s1");
    const other = serverKeys.detail("user-a", 1, "s2");
    const list = serverKeys.list("user-a", 1);
    for (const key of [detail, other, list]) queryClient.setQueryData(key, {});

    expect(applyGatewayEvent(queryClient, "user-a", 1, event({}))).toBeNull();

    const stale = (key: readonly unknown[]) =>
      queryClient.getQueryState(key)?.isInvalidated;
    expect(stale(detail)).toBe(true);
    expect(stale(list)).toBe(true);
    expect(stale(other)).toBe(false);
  });

  it('the bridge drops a deleted member on {"k":"x"}, never this account', () => {
    const queryClient = client();
    const member = (user_id: string) => ({ user_id, name: user_id });
    const detail = serverKeys.detail("user-a", 1, "s1");
    queryClient.setQueryData(detail, {
      id: "s1",
      channels: [],
      members: [member("user-a"), member("gone")],
    });
    const deleted = (i: string) => event({ t: "d", i, d: { k: "x" } });

    expect(applyGatewayEvent(queryClient, "user-a", 1, deleted("gone"))).toBe(
      null,
    );
    // This account's own deletion leaves nothing to leave.
    expect(applyGatewayEvent(queryClient, "user-a", 1, deleted("user-a"))).toBe(
      null,
    );
    const members = queryClient
      .getQueryData<{ members: { user_id: string }[] }>(detail)
      ?.members.map((m) => m.user_id);
    expect(members).toEqual(["user-a"]);
  });

  it("the bridge says how this account was removed", () => {
    const queryClient = client();
    const removed = (k?: string) =>
      applyGatewayEvent(
        queryClient,
        "user-a",
        1,
        event({ t: "d", i: "user-a", d: k ? { k } : null }),
      );
    expect(removed("b")).toEqual({ reason: "banned", server: undefined });
    expect(removed("k")).toEqual({ reason: "kicked", server: undefined });
  });

  it("names the server this account was removed from, read before the event drops it (GEL-539)", () => {
    const queryClient = client();
    const list = serverKeys.list("user-a", 1);
    queryClient.setQueryData(list, [
      { id: "s1", name: "Lounge" },
      { id: "s2", name: "Filmclub" },
    ]);
    const removed = (s: string, k: string) =>
      applyGatewayEvent(
        queryClient,
        "user-a",
        1,
        event({ t: "d", s, i: "user-a", d: { k } }),
      )!;

    const kicked = removed("s1", "k");
    const banned = removed("s2", "b");

    expect(queryClient.getQueryData(list)).toEqual([]);
    expect(kicked).toEqual({ reason: "kicked", server: "Lounge" });
    expect(banned).toEqual({ reason: "banned", server: "Filmclub" });
    try {
      expect(removalNotice(kicked)).toBe("Du wurdest aus Lounge entfernt.");
      expect(removalNotice(banned)).toBe("Du wurdest in Filmclub gesperrt.");
      setLocale("en", { persist: false });
      expect(removalNotice(kicked)).toBe("You were removed from Lounge.");
      expect(removalNotice(banned)).toBe("You were banned from Filmclub.");
      // A server the cache never held keeps the general sentence.
      expect(removalNotice({ reason: "kicked", server: undefined })).toBe(
        "You were removed from the server.",
      );
    } finally {
      setLocale("de", { persist: false });
    }
  });

  it("finds a removed server's name in its kept detail when the list lacks it", () => {
    const queryClient = client();
    queryClient.setQueryData(serverKeys.detail("user-a", 1, "s1"), {
      id: "s1",
      name: "Lounge",
      channels: [],
      members: [],
    });
    expect(cachedServerName(queryClient, "user-a", 1, "s1")).toBe("Lounge");
    expect(cachedServerName(queryClient, "user-a", 1, "s2")).toBeUndefined();
  });
});

const memberRow = (user_id: string, extra: Record<string, unknown> = {}) => ({
  user_id,
  name: `Name ${user_id}`,
  username: user_id,
  avatar_url: null,
  joined_at: "2026-11-17T10:00:00Z",
  deactivated: false,
  bot: false,
  status_text: null,
  accent_color: null,
  avatar_decoration: null,
  role_ids: [],
  role: "member",
  ...extra,
});

describe("member joined (#621)", () => {
  const joined = (
    user_id: string,
    member: unknown = memberRow(user_id),
    overrides: Partial<ChatEvent> = {},
  ): ChatEvent => ({
    op: "e",
    t: "c",
    s: "s1",
    n: 6,
    i: user_id,
    d: { k: "j", member },
    ...overrides,
  });
  const listed = (queryClient: QueryClient) =>
    queryClient
      .getQueryData<{
        members: { user_id: string; name: string }[];
      }>(serverKeys.detail("user-a", 1, "s1"))
      ?.members.map((m) => `${m.user_id}:${m.name}`);

  it("reads the member a join event carries, and nothing else", () => {
    expect(joinedMember(joined("user-b"))).toMatchObject({
      user_id: "user-b",
      name: "Name user-b",
      role: "member",
      role_ids: [],
      avatar_decoration: null,
    });
    // A member row that is not the event's entity, or half of one.
    expect(joinedMember(joined("user-b", memberRow("user-c")))).toBeNull();
    expect(joinedMember(joined("user-b", { user_id: "user-b" }))).toBeNull();
    expect(joinedMember(joined("user-b", null))).toBeNull();
    // Other server events, and channel events.
    expect(
      joinedMember(joined("user-b", memberRow("user-b"), { t: "d" })),
    ).toBeNull();
    expect(
      joinedMember(joined("user-b", memberRow("user-b"), { c: "channel" })),
    ).toBeNull();
    expect(
      joinedMember(joined("user-b", memberRow("user-b"), { d: { k: "a" } })),
    ).toBeNull();
    // An owner role or an unknown decoration is not taken from the wire.
    expect(
      joinedMember(
        joined(
          "user-b",
          memberRow("user-b", { role: "owner", avatar_decoration: "sparkles" }),
        ),
      ),
    ).toMatchObject({ role: "member", avatar_decoration: null });
  });

  it("the bridge adds the member to the cached list, once", () => {
    const queryClient = client();
    queryClient.setQueryData(serverKeys.detail("user-a", 1, "s1"), {
      id: "s1",
      channels: [],
      members: [memberRow("user-a")],
    });

    expect(
      applyGatewayEvent(queryClient, "user-a", 1, joined("user-b")),
    ).toBeNull();
    expect(listed(queryClient)).toEqual([
      "user-a:Name user-a",
      "user-b:Name user-b",
    ]);

    // A replay after a gap updates the row instead of adding it again.
    applyGatewayEvent(
      queryClient,
      "user-a",
      1,
      joined("user-b", memberRow("user-b", { name: "Renamed" })),
    );
    expect(listed(queryClient)).toEqual([
      "user-a:Name user-a",
      "user-b:Renamed",
    ]);
  });

  it("marks a moderator's join sources stale, so the open list reads how they joined (GEL-166)", () => {
    const queryClient = client();
    queryClient.setQueryData(serverKeys.detail("user-a", 1, "s1"), {
      id: "s1",
      channels: [],
      members: [memberRow("user-a")],
    });
    queryClient.setQueryData(serverKeys.memberJoins("user-a", 1, "s1"), []);
    queryClient.setQueryData(serverKeys.memberJoins("user-a", 1, "s2"), []);

    applyGatewayEvent(queryClient, "user-a", 1, joined("user-b"));

    const stale = (id: string) =>
      queryClient.getQueryState(serverKeys.memberJoins("user-a", 1, id))
        ?.isInvalidated;
    expect(stale("s1")).toBe(true);
    expect(stale("s2")).toBe(false);
  });

  it("leaves a server whose detail is not cached, and this account's own join", () => {
    const queryClient = client();
    applyGatewayEvent(queryClient, "user-a", 1, joined("user-b"));
    expect(
      queryClient.getQueryData(serverKeys.detail("user-a", 1, "s1")),
    ).toBeUndefined();

    queryClient.setQueryData(serverKeys.detail("user-a", 1, "s1"), {
      id: "s1",
      channels: [],
      members: [memberRow("user-b")],
    });
    applyGatewayEvent(queryClient, "user-a", 1, joined("user-a"));
    expect(listed(queryClient)).toEqual(["user-b:Name user-b"]);
  });
});

describe("member left on their own (GEL-22)", () => {
  const left = (
    user_id: string,
    overrides: Partial<ChatEvent> = {},
  ): ChatEvent => ({
    op: "e",
    t: "c",
    s: "s1",
    n: 7,
    i: user_id,
    d: { k: "l" },
    ...overrides,
  });
  const seeded = () => {
    const queryClient = client();
    queryClient.setQueryData(serverKeys.list("user-a", 1), [{ id: "s1" }]);
    queryClient.setQueryData(serverKeys.detail("user-a", 1, "s1"), {
      id: "s1",
      channels: [],
      members: [memberRow("user-a"), memberRow("user-b"), memberRow("user-c")],
    });
    return queryClient;
  };
  const listed = (queryClient: QueryClient) =>
    queryClient
      .getQueryData<{
        members: { user_id: string }[];
      }>(serverKeys.detail("user-a", 1, "s1"))
      ?.members.map((m) => m.user_id);

  it("reads who left, and nothing else", () => {
    expect(leftMember(left("user-b"))).toBe("user-b");
    expect(leftMember(left("user-b", { t: "d" }))).toBeNull();
    expect(leftMember(left("user-b", { c: "channel" }))).toBeNull();
    expect(leftMember(left("user-b", { d: { k: "j" } }))).toBeNull();
    expect(leftMember(left("user-b", { d: null }))).toBeNull();
    expect(leftMember(left("user-b", { i: undefined }))).toBeNull();
  });

  it("the bridge drops the member from the cached list, as a no-op on replay", () => {
    const queryClient = seeded();
    expect(
      applyGatewayEvent(queryClient, "user-a", 1, left("user-b")),
    ).toBeNull();
    expect(listed(queryClient)).toEqual(["user-a", "user-c"]);
    // A replay after a gap changes nothing.
    expect(
      applyGatewayEvent(queryClient, "user-a", 1, left("user-b")),
    ).toBeNull();
    expect(listed(queryClient)).toEqual(["user-a", "user-c"]);
  });

  it("is never a removal notice for this account's own leave", () => {
    const queryClient = seeded();
    expect(
      applyGatewayEvent(queryClient, "user-a", 1, left("user-a")),
    ).toBeNull();
    expect(listed(queryClient)).toEqual(["user-a", "user-b", "user-c"]);
    expect(
      queryClient.getQueryData<{ id: string }[]>(serverKeys.list("user-a", 1)),
    ).toEqual([{ id: "s1" }]);
  });
});

describe("server detail changes (GEL-278)", () => {
  const change = (overrides: Partial<ChatEvent> = {}): ChatEvent => ({
    op: "e",
    t: "e",
    s: "s1",
    n: 8,
    d: { k: "a" },
    ...overrides,
  });

  it("reads the server once after a burst of changes has been quiet", async () => {
    vi.useFakeTimers();
    cleanups.push(() => vi.useRealTimers());
    const queryClient = client();
    let reads = 0;
    const observer = new QueryObserver(queryClient, {
      queryKey: serverKeys.detail("user-a", 1, "s1"),
      queryFn: () => {
        reads += 1;
        return { id: "s1", channels: [], members: [] };
      },
      staleTime: Infinity,
    });
    const off = observer.subscribe(() => undefined);
    cleanups.push(() => {
      off();
      observer.destroy();
    });
    const list = serverKeys.list("user-a", 1);
    queryClient.setQueryData(list, []);
    await vi.advanceTimersByTimeAsync(0);
    expect(reads).toBe(1);

    // A rename, a new category and a moved channel, 100 ms apart.
    for (const n of [8, 9, 10]) {
      applyGatewayEvent(queryClient, "user-a", 1, change({ n }));
      await vi.advanceTimersByTimeAsync(100);
    }
    await vi.advanceTimersByTimeAsync(ACCESS_CHANGE_QUIET_MS - 101);
    expect(reads).toBe(1);
    expect(queryClient.getQueryState(list)?.isInvalidated).toBe(false);

    await vi.advanceTimersByTimeAsync(1);
    expect(reads).toBe(2);
    expect(queryClient.getQueryState(list)?.isInvalidated).toBe(true);
    await vi.advanceTimersByTimeAsync(ACCESS_CHANGE_QUIET_MS * 4);
    expect(reads).toBe(2);
  });

  it("reads which channel was deleted, apart from a lost one", () => {
    expect(
      deletedChannel(change({ d: { k: "a", channel_deleted: "weg" } })),
    ).toBe("weg");
    expect(deletedChannel(change())).toBeNull();
    expect(
      deletedChannel(change({ d: { k: "o", channel_deleted: "weg" } })),
    ).toBeNull();
    expect(
      deletedChannel(
        change({ c: "weg", d: { k: "a", channel_deleted: "weg" } }),
      ),
    ).toBeNull();
  });

  it("takes a deleted channel out of the cached server at once", () => {
    const queryClient = client();
    const detail = serverKeys.detail("user-a", 1, "s1");
    queryClient.setQueryData(detail, {
      id: "s1",
      channels: [{ id: "allgemein" }, { id: "weg" }],
      members: [],
    });

    applyGatewayEvent(
      queryClient,
      "user-a",
      1,
      change({ d: { k: "a", channel_deleted: "weg" } }),
    );

    expect(
      queryClient
        .getQueryData<ServerDetail>(detail)
        ?.channels.map((channel) => channel.id),
    ).toEqual(["allgemein"]);
  });
});

describe("live profile changes (GEL-278)", () => {
  const profile = (overrides: Record<string, unknown> = {}) => ({
    user_id: "user-b",
    name: "Bea Neu",
    username: "bea.neu",
    avatar_url: "/api/avatars/neu.webp",
    status_text: "Im Urlaub",
    status_emoji: "🏖️",
    accent_color: "#ff8800",
    avatar_decoration: "glow",
    ...overrides,
  });
  const changed = (
    raw: unknown = profile(),
    overrides: Partial<ChatEvent> = {},
  ): ChatEvent => ({
    op: "e",
    t: "e",
    s: "s1",
    n: 9,
    i: "user-b",
    d: { k: "m", profile: raw },
    ...overrides,
  });
  const member = (user_id: string, name: string) =>
    fakeMember(user_id, name, {
      joined_at: "2026-11-17T10:00:00Z",
      status_text: null,
      accent_color: null,
      avatar_decoration: null,
      role_ids: ["r1"],
      role: "owner",
    });
  const message = (id: string, author: string, name: string): Message => ({
    ...rows(1)[0]!,
    id,
    author: { id: author, name, avatar_url: null },
  });
  const history = (messages: Message[]) => ({
    pages: [{ messages, has_more: false }],
    pageParams: [undefined],
  });
  const peer = { id: "user-b", name: "Bea", avatar_url: null };
  const dm: DirectMessage = {
    id: "dm-b",
    kind: "dm",
    callable: true,
    created_at: "2026-11-17T10:00:00Z",
    peer,
  };
  /** Bea in two servers, in a channel's history, in a reply and a DM. */
  const seeded = () => {
    const queryClient = client();
    for (const server of ["s1", "s2"])
      queryClient.setQueryData(serverKeys.detail("user-a", 1, server), {
        id: server,
        channels: [],
        members: [member("user-a", "Ada"), member("user-b", "Bea")],
      });
    const reply = {
      ...message("m3", "user-a", "Ada"),
      reply: {
        id: "m1",
        deleted: false,
        author: { id: "user-b", name: "Bea" },
        excerpt: "hallo",
      },
    };
    queryClient.setQueryData(
      messageKeys.channel("user-a", 1, "channel"),
      history([
        message("m1", "user-b", "Bea"),
        message("m2", "user-a", "Ada"),
        reply,
      ]),
    );
    queryClient.setQueryData(dmKeys.list("user-a", 1), [dm]);
    queryClient.setQueryData(dmKeys.detail("user-a", 1, "dm-b"), dm);
    queryClient.setQueryData(profileKeys.detail("user-a", 1, "user-b"), {
      id: "user-b",
      name: "Bea",
      bio: "alt",
    });
    return queryClient;
  };
  const members = (queryClient: QueryClient, server: string) =>
    queryClient.getQueryData<ServerDetail>(
      serverKeys.detail("user-a", 1, server),
    )?.members;
  const messages = (queryClient: QueryClient) =>
    queryClient
      .getQueryData<InfiniteData<MessagePage>>(
        messageKeys.channel("user-a", 1, "channel"),
      )
      ?.pages.flatMap((page) => page.messages);
  /** What a reader of the cache sees of Bea, everywhere. */
  const shown = (queryClient: QueryClient) => ({
    members: ["s1", "s2"].map((server) =>
      members(queryClient, server)?.find((row) => row.user_id === "user-b"),
    ),
    others: ["s1", "s2"].map(
      (server) =>
        members(queryClient, server)?.find((row) => row.user_id === "user-a")
          ?.name,
    ),
    authors: messages(queryClient)?.map(
      (row) => `${row.author.name}:${row.author.avatar_url}`,
    ),
    reply: messages(queryClient)?.[2]?.reply?.author?.name,
    dms: queryClient
      .getQueryData<DirectMessage[]>(dmKeys.list("user-a", 1))
      ?.map((row) => row.peer),
    dm: queryClient.getQueryData<DirectMessage>(
      dmKeys.detail("user-a", 1, "dm-b"),
    )?.peer,
    card: queryClient.getQueryState(profileKeys.detail("user-a", 1, "user-b"))
      ?.isInvalidated,
  });
  // In a 1:1 DM the peer's status too (GEL-111).
  const beaNeu = {
    id: "user-b",
    name: "Bea Neu",
    avatar_url: "/api/avatars/neu.webp",
    status_text: "Im Urlaub",
    status_emoji: "🏖️",
    name_font: null,
    name_color: null,
    avatar_decoration: "glow",
    accent_color: "#ff8800",
    tag: null,
  };
  const updated = {
    members: [0, 1].map(() => ({
      ...member("user-b", "Bea Neu"),
      username: "bea.neu",
      avatar_url: "/api/avatars/neu.webp",
      status_text: "Im Urlaub",
      status_emoji: "🏖️",
      accent_color: "#ff8800",
      avatar_decoration: "glow",
      name_font: null,
      name_color: null,
      tag: null,
    })),
    others: ["Ada", "Ada"],
    authors: ["Bea Neu:/api/avatars/neu.webp", "Ada:null", "Ada:null"],
    reply: "Bea Neu",
    dms: [beaNeu],
    dm: beaNeu,
    card: true,
  };

  it('shows a member\'s new profile everywhere on {"k":"m"}, keeping their roles', () => {
    const queryClient = seeded();

    expect(applyGatewayEvent(queryClient, "user-a", 1, changed())).toBeNull();

    expect(shown(queryClient)).toEqual(updated);
  });

  it('reads which names hold a blocked word again on {"k":"m"} (GEL-154)', () => {
    const queryClient = seeded();
    const safety = serverKeys.safety("user-a", 1, "s1");
    queryClient.setQueryData(safety, {
      mention_limit: null,
      blocked_name_words: ["neu"],
      flagged_members: [],
    });

    applyGatewayEvent(queryClient, "user-a", 1, changed());

    expect(queryClient.getQueryState(safety)?.isInvalidated).toBe(true);
  });

  it("shows a DM peer's new profile everywhere on pf", () => {
    const queryClient = seeded();
    const { gateway: ws, socket } = gateway();
    const frames: AccountFrame[] = [];
    cleanups.push(ws.onAccount((frame) => frames.push(frame)));

    socket.frame({ op: "pf", p: profile() });
    expect(frames).toEqual([{ op: "pf", p: profile() }]);
    const parsed = parseProfileChange(frames[0]!.op === "pf" && frames[0]!.p);
    applyProfileChanged(queryClient, "user-a", 1, parsed!);

    expect(shown(queryClient)).toEqual(updated);
  });

  it("shows the same rows when the same profile comes from every server and pf", () => {
    const queryClient = seeded();
    applyGatewayEvent(queryClient, "user-a", 1, changed());
    const before = {
      s1: members(queryClient, "s1"),
      s2: members(queryClient, "s2"),
      history: queryClient.getQueryData(
        messageKeys.channel("user-a", 1, "channel"),
      ),
      dms: queryClient.getQueryData(dmKeys.list("user-a", 1)),
      dm: queryClient.getQueryData(dmKeys.detail("user-a", 1, "dm-b")),
    };

    applyGatewayEvent(
      queryClient,
      "user-a",
      1,
      changed(profile(), { s: "s2" }),
    );
    applyProfileChanged(
      queryClient,
      "user-a",
      1,
      parseProfileChange(profile())!,
    );

    expect(members(queryClient, "s1")).toBe(before.s1);
    expect(members(queryClient, "s2")).toBe(before.s2);
    expect(
      queryClient.getQueryData(messageKeys.channel("user-a", 1, "channel")),
    ).toBe(before.history);
    expect(queryClient.getQueryData(dmKeys.list("user-a", 1))).toBe(before.dms);
    expect(queryClient.getQueryData(dmKeys.detail("user-a", 1, "dm-b"))).toBe(
      before.dm,
    );
    expect(shown(queryClient)).toEqual(updated);
  });

  it("takes an ended status away everywhere on a change without one (GEL-111)", () => {
    const queryClient = seeded();
    applyProfileChanged(
      queryClient,
      "user-a",
      1,
      parseProfileChange(profile())!,
    );
    const friends = friendKeys.list("user-a", 1);
    const bea = {
      id: "user-b",
      name: "Bea",
      username: "bea",
      avatar_url: null,
    };
    queryClient.setQueryData<FriendList>(friends, {
      friends: [
        {
          user: bea,
          since: "2026-11-17T10:00:00Z",
          status_text: "Im Urlaub",
          status_emoji: "🏖️",
        },
      ],
      incoming: [],
      outgoing: [],
    });

    applyGatewayEvent(
      queryClient,
      "user-a",
      1,
      changed(profile({ status_text: null, status_emoji: null })),
    );

    const seen = shown(queryClient);
    for (const row of seen.members) expect(statusLine(row ?? {})).toBe("");
    expect(statusLine(seen.dms![0]!)).toBe("");
    expect(statusLine(seen.dm!)).toBe("");
    const friend = queryClient.getQueryData<FriendList>(friends)!.friends[0]!;
    expect(statusLine(friend)).toBe("");
    expect(friend.user.name).toBe("Bea Neu");
    expect(friend).toMatchObject({
      avatar_decoration: "glow",
      accent_color: "#ff8800",
    });
  });

  describe("your own account (GEL-111)", () => {
    // Set here to end at 18:00; it is 18:30.
    const NOW = new Date("2026-12-21T18:30:00Z");
    const bea = {
      ...ada,
      locale: "de" as const,
      id: "user-b",
      status_text: "Im Zug",
      status_emoji: "🚆",
      status_until: "2026-12-21T18:00:00Z",
    };
    beforeEach(() => {
      useSession.setState({ status: "authenticated", user: bea });
    });
    const account = () => useSession.getState().user!;

    it.each([
      ["2026-12-21T20:00:00Z", "kept"],
      [null, "never"],
    ] as const)(
      "takes a status another device set with its end %s",
      (until, end) => {
        const other = { status_text: "Im Bus", status_emoji: "🚌" };
        applyProfileFrame(seeded(), "user-b", 1, {
          p: profile({ ...other, name_font: "italic", name_color: "teal" }),
          u: until,
        });
        expect(account()).toMatchObject({
          ...other,
          name: "Bea Neu",
          name_font: "italic",
          name_color: "teal",
          status_until: until,
        });
        const draft = statusDraftOf(account(), NOW);
        expect(draft).toEqual({ text: "Im Bus", emoji: "🚌", end });
        // An edit keeps the new end, and the live status can be cleared.
        expect(
          statusPatch({ ...draft, text: "Im Bus 5" }, account(), NOW),
        ).toMatchObject({ status_text: "Im Bus 5", status_until: until });
        expect(
          statusPatch({ ...draft, text: "", emoji: "" }, account(), NOW),
        ).toEqual({ status_text: "", status_emoji: "", status_until: null });
      },
    );

    it("loses its status with the end", () => {
      const none = { status_text: null, status_emoji: null };
      const queryClient = seeded();
      applyProfileFrame(queryClient, "user-b", 1, {
        p: profile(none),
        u: null,
      });
      expect(account()).toMatchObject({ ...none, status_until: null });
    });

    it("stays as it is on a change that names no end", () => {
      const queryClient = seeded();
      applyGatewayEvent(queryClient, "user-b", 1, changed());
      applyProfileFrame(queryClient, "user-b", 1, { p: profile() });
      expect(account()).toBe(bea);
    });
  });

  it("keeps the status of a DM peer the viewer blocks hidden (GEL-111)", () => {
    const queryClient = seeded();
    queryClient.setQueryData(dmKeys.list("user-a", 1), [
      { ...dm, blocked: true },
    ]);

    applyProfileChanged(
      queryClient,
      "user-a",
      1,
      parseProfileChange(profile())!,
    );

    expect(shown(queryClient).dms).toEqual([
      {
        id: "user-b",
        name: "Bea Neu",
        avatar_url: "/api/avatars/neu.webp",
        name_font: null,
        name_color: null,
        avatar_decoration: "glow",
        accent_color: "#ff8800",
        tag: null,
      },
    ]);
  });

  it("ignores a profile it cannot read, and says so once", () => {
    resetMalformedReports();
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const queryClient = seeded();
    const untouched = shown(queryClient);

    for (const raw of [
      profile({ name: undefined }),
      profile({ avatar_url: 7 }),
      profile({ user_id: "user-c" }),
      null,
    ])
      expect(
        applyGatewayEvent(queryClient, "user-a", 1, changed(raw)),
      ).toBeNull();
    expect(parseProfileChange({ op: "pf" })).toBeNull();

    expect(shown(queryClient)).toEqual(untouched);
    expect(warn).toHaveBeenCalled();
    expect(
      warn.mock.calls.every(([text]) =>
        String(text).includes("malformed profile"),
      ),
    ).toBe(true);
  });

  it("carries the name's font and colour to DM peers, as none when absent or unknown (GEL-82)", () => {
    expect(parseProfileChange(profile())).toMatchObject({
      name_font: null,
      name_color: null,
    });
    expect(
      parseProfileChange(profile({ name_font: "wide", name_color: "ochre" })),
    ).toMatchObject({ name_font: null, name_color: null });
    const queryClient = seeded();
    applyProfileChanged(
      queryClient,
      "user-a",
      1,
      parseProfileChange(profile({ name_font: "bold", name_color: "teal" }))!,
    );
    const dm = queryClient.getQueryData<DirectMessage>(
      dmKeys.detail("user-a", 1, "dm-b"),
    );
    expect(dm?.peer).toMatchObject({
      name_font: "bold",
      name_color: "teal",
    });
  });

  it("shows and takes away a server tag where the person's name has one (GEL-98)", () => {
    const film = { server_id: "s-film", text: "FILM", emoji: "🎬" };
    const queryClient = seeded();
    queryClient.setQueryData(dmKeys.list("user-a", 1), [
      { ...dm, blocked: true },
    ]);
    const change = (tag: unknown) =>
      applyGatewayEvent(queryClient, "user-a", 1, changed(profile({ tag })));
    const tags = () => {
      const { members: rows, dm: open, dms } = shown(queryClient);
      return [...rows.map((row) => row?.tag), open?.tag, dms?.[0]?.tag];
    };

    change(film);
    // Not in the list's DM, whose peer the viewer blocks.
    expect(tags()).toEqual([film, film, film, null]);

    change(null);
    expect(tags()).toEqual([null, null, null, null]);

    change(film);
    change({ text: 7 });
    expect(tags()).toEqual([null, null, null, null]);
  });

  it("reads the own choice of a server tag again on an own pf (GEL-98)", () => {
    const queryClient = seeded();
    const key = directoryKeys.tag("user-b", 1);
    queryClient.setQueryData(key, { server_id: null, tags: [] });
    const stale = () => queryClient.getQueryState(key)?.isInvalidated;

    applyProfileFrame(queryClient, "user-b", 1, { p: profile() });
    expect(stale()).toBe(false);
    applyProfileFrame(queryClient, "user-b", 1, { p: profile(), u: null });
    expect(stale()).toBe(true);
  });

  it("reads the profile a member's change carries, and nothing else", () => {
    // A decoration this client does not know shows as none.
    expect(
      changedMember(changed(profile({ avatar_decoration: "sparkles" })))
        ?.profile,
    ).toMatchObject({ user_id: "user-b", avatar_decoration: null });
    expect(changedMember(changed(profile(), { c: "channel" }))).toBeNull();
    expect(changedMember(changed(profile(), { t: "c" }))).toBeNull();
    expect(changedMember(changed(profile(), { d: { k: "a" } }))).toBeNull();
  });

  it('shows a member\'s nickname in that server alone on {"k":"m"}, and clears it on a frame without one (GEL-91)', () => {
    const queryClient = seeded();
    const bea = (server: string) =>
      members(queryClient, server)?.find((row) => row.user_id === "user-b");
    const named = (nickname: unknown) =>
      changed(profile(), { d: { k: "m", profile: profile(), nickname } });

    applyGatewayEvent(queryClient, "user-a", 1, named("Bienchen"));
    expect([bea("s1")?.nickname, bea("s2")?.nickname ?? null]).toEqual([
      "Bienchen",
      null,
    ]);
    expect(bea("s1")).toMatchObject({ name: "Bea Neu", role_ids: ["r1"] });

    applyGatewayEvent(queryClient, "user-a", 1, changed());
    expect(bea("s1")?.nickname).toBeNull();

    applyGatewayEvent(queryClient, "user-a", 1, named("Bienchen"));
    applyGatewayEvent(queryClient, "user-a", 1, named(null));
    expect(bea("s1")?.nickname).toBeNull();
  });

  it("shows a member's picture for that server there alone, and reads their card in it again (GEL-94)", () => {
    const queryClient = seeded();
    const bea = (server: string) =>
      members(queryClient, server)?.find((row) => row.user_id === "user-b");
    const card = profileKeys.detail("user-a", 1, "user-b", "s1");
    queryClient.setQueryData(card, { id: "user-b" });
    const pictured = (server_avatar_url: unknown) =>
      changed(profile(), {
        d: { k: "m", profile: profile(), server_avatar_url },
      });

    applyGatewayEvent(queryClient, "user-a", 1, pictured("/api/x"));
    expect(bea("s1")).toMatchObject({
      avatar_url: profile().avatar_url,
      server_avatar_url: "/api/x",
    });
    expect(bea("s2")?.server_avatar_url ?? null).toBeNull();
    expect(queryClient.getQueryState(card)?.isInvalidated).toBe(true);

    applyGatewayEvent(queryClient, "user-a", 1, pictured(null));
    expect(bea("s1")?.server_avatar_url).toBeNull();
  });
});
