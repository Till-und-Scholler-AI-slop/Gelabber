import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { login, resetSessionForTests } from "../auth/session.ts";
import { nextScopeGeneration, takeStamp } from "../auth/scope.ts";
import {
  applyMarkedRead,
  applyReadSync,
  attachReadRecovery,
  listReadState,
  mayMarkRead,
  readBoundary,
  readKey,
  readStateOptions,
  refreshChatWorkflows,
  type ReadState,
} from "./readState.ts";
import { messageContext, searchMessages } from "./search.ts";
import type { Message } from "./types.ts";
import { serverKeys } from "../servers/keys.ts";
import type { Gateway } from "../ws/client.ts";
import type { ChatEvent } from "../ws/protocol.ts";
import { closeMessageNotifications } from "../pwa/notifications.ts";

vi.mock("../pwa/notifications.ts", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../pwa/notifications.ts")>()),
  closeMessageNotifications: vi.fn(() => Promise.resolve()),
}));
const user = {
  id: "read-user",
  email: "read@example.test",
  locale: "de",
  name: "Read",
  username: "read",
  username_chosen: true,
  avatar_url: null,
  created_at: "2026-10-05T00:00:00Z",
};
const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "Content-Type": "application/json" },
  });
let client: QueryClient;
let response: () => Response | Promise<Response>;
beforeEach(async () => {
  resetSessionForTests();
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  response = () => json([]);
  vi.stubGlobal(
    "fetch",
    vi.fn((url: RequestInfo | URL) =>
      String(url).includes("/auth/login")
        ? Promise.resolve(json({ user, csrf_token: "csrf" }))
        : Promise.resolve(response()),
    ),
  );
  await login(user.email, "password");
});
afterEach(() => {
  client.clear();
  resetSessionForTests();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

/** A visible page on fake timers, and a gateway that keeps its callbacks. */
function recoveryPage() {
  vi.useFakeTimers();
  const window = new EventTarget() as EventTarget & {
    setInterval: typeof setInterval;
    clearInterval: typeof clearInterval;
  };
  window.setInterval = setInterval;
  window.clearInterval = clearInterval;
  const document = new EventTarget() as EventTarget & {
    visibilityState: string;
  };
  document.visibilityState = "visible";
  vi.stubGlobal("window", window);
  vi.stubGlobal("document", document);
  const callbacks: Record<string, (...args: never[]) => void> = {};
  const register = (type: string) => (cb: () => void) => {
    callbacks[type] = cb;
    return () => {
      delete callbacks[type];
    };
  };
  const gateway = {
    onEvent: register("event"),
    onCaughtUp: register("ready"),
    onGap: register("gap"),
    onResync: register("resync"),
    onDm: register("dm"),
    onAccount: register("account"),
    onFresh: register("fresh"),
  } as unknown as Gateway;
  return { window, document, callbacks, gateway };
}

describe("read eligibility and recovery", () => {
  it("does not mark background, history, search or incomplete snapshots", () => {
    expect(mayMarkRead(true, true, true, true)).toBe(true);
    for (const flags of [
      [false, true, true, true],
      [true, false, true, true],
      [true, true, false, true],
      [true, true, true, false],
    ])
      expect(
        mayMarkRead(...(flags as [boolean, boolean, boolean, boolean])),
      ).toBe(false);
  });
  it("cancels pre-event read snapshots before refreshing, including initial fetches", async () => {
    let resolve!: (r: Response) => void;
    response = () =>
      new Promise((r) => {
        resolve = r;
      });
    const stamp = takeStamp()!;
    const observer = new QueryObserver(client, {
      queryKey: readKey(stamp),
      queryFn: ({ signal }) => listReadState(signal),
      retry: false,
    });
    const unsubscribe = observer.subscribe(() => {});
    await vi.waitFor(() => expect(resolve).toBeTypeOf("function"));
    const row = (unread_count: number) => ({
      channel_id: "c",
      server_id: null,
      read_message_id: null,
      read_at: null,
      read_order: null,
      membership_at: "2026-01-01T00:00:00Z",
      latest_order: null,
      unread_count,
      mention_count: 0,
      suppress_everyone: false,
      content_hidden: false,
    });
    response = () => json([row(1)]);
    await refreshChatWorkflows(client, stamp);
    resolve(json([row(100)]));
    await vi.waitFor(() =>
      expect(client.getQueryData(readKey(stamp))).toEqual([row(1)]),
    );
    unsubscribe();
    observer.destroy();
  });
  it("refetches after a mark-read cancels an in-flight unread snapshot", async () => {
    const stamp = takeStamp()!;
    const row = (channel_id: string, unread_count: number) => ({
      channel_id,
      server_id: null,
      read_message_id: null,
      read_at: null,
      read_order: null,
      membership_at: "2026-10-01T00:00:00Z",
      latest_order: null,
      unread_count,
      mention_count: 0,
      suppress_everyone: false,
      content_hidden: false,
    });
    let resolve!: (r: Response) => void;
    response = () => json([row("a", 0), row("b", 0)]);
    const observer = new QueryObserver(client, {
      queryKey: readKey(stamp),
      queryFn: ({ signal }) => listReadState(signal),
      retry: false,
    });
    const unsubscribe = observer.subscribe(() => {});
    await vi.waitFor(() =>
      expect(client.getQueryData(readKey(stamp))).toHaveLength(2),
    );
    // A debounced refresh for a new message in "b" is in flight while "a"
    // is marked read; its result must not be lost.
    response = () =>
      new Promise((r) => {
        resolve = r;
      });
    void client.invalidateQueries({ queryKey: readKey(stamp) });
    await vi.waitFor(() => expect(resolve).toBeTypeOf("function"));
    response = () => json([row("a", 0), row("b", 1)]);
    await applyMarkedRead(client, stamp, "a", row("a", 0));
    resolve(json([row("a", 3), row("b", 1)]));
    await vi.waitFor(() =>
      expect(client.getQueryData(readKey(stamp))).toEqual([
        row("a", 0),
        row("b", 1),
      ]),
    );
    unsubscribe();
    observer.destroy();
  });
  it("chooses immutable insertion order from delivered rows, excluding optimistic rows", () => {
    const row = (id: string, created_order: number, created_at: string) =>
      ({ id, created_order, created_at }) as Message;
    const olderClock = row("late", 3, "2026-10-05T00:00:00Z");
    const latestClock = row("seen", 2, "2026-10-05T01:00:00Z");
    expect(
      readBoundary([
        olderClock,
        latestClock,
        row("tmp:pending", 99, "2026-10-05T02:00:00Z"),
      ]),
    ).toBe(olderClock);
    expect(
      readBoundary([row("tmp:only", 100, "2026-10-05T02:00:00Z")]),
    ).toBeUndefined();
  });
  it("cancels a stale search during an edit/delete refresh and leaves newer scoped results", async () => {
    let resolve!: (response: Response) => void;
    response = () =>
      new Promise((r) => {
        resolve = r;
      });
    const stamp = takeStamp()!;
    const key = [
      "user",
      stamp.userId,
      stamp.generation,
      "message-search",
      "channel",
      "red fox",
    ];
    const observer = new QueryObserver(client, {
      queryKey: key,
      queryFn: ({ signal }) =>
        searchMessages(
          { in: "channel", channelId: "channel" },
          { q: "red fox", has: [] },
          "newest",
          undefined,
          signal,
        ),
      retry: false,
    });
    const unsubscribe = observer.subscribe(() => {});
    await vi.waitFor(() => expect(resolve).toBeTypeOf("function"));
    response = () => json({ messages: [], has_more: false });
    await refreshChatWorkflows(client, stamp, "channel");
    resolve(json({ messages: [{ id: "deleted" }], has_more: false }));
    await vi.waitFor(() =>
      expect(client.getQueryData(key)).toMatchObject({
        messages: [],
        has_more: false,
      }),
    );
    unsubscribe();
    observer.destroy();
  });
  it("cancels a pre-delete context before refreshing the selected message", async () => {
    let resolve!: (r: Response) => void;
    response = () =>
      new Promise((r) => {
        resolve = r;
      });
    const stamp = takeStamp()!;
    const key = [
      "user",
      stamp.userId,
      stamp.generation,
      "message-context",
      "channel",
      "target",
    ];
    const observer = new QueryObserver(client, {
      queryKey: key,
      queryFn: ({ signal }) => messageContext("channel", "target", signal),
      retry: false,
    });
    const unsubscribe = observer.subscribe(() => {});
    await vi.waitFor(() => expect(resolve).toBeTypeOf("function"));
    const current = {
      target_id: "target",
      messages: [],
      before: "2026-01-01T00:00:00Z|target",
      after: "2026-01-01T00:00:00Z|target",
    };
    response = () => json(current);
    await refreshChatWorkflows(client, stamp, "channel");
    resolve(json({ ...current, messages: [{ id: "deleted" }] }));
    await vi.waitFor(() => expect(client.getQueryData(key)).toEqual(current));
    unsubscribe();
    observer.destroy();
  });
  it("aborts context requests on observer removal and rejects late private snapshots", async () => {
    let resolve!: (r: Response) => void;
    const signals: AbortSignal[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn((_url: RequestInfo | URL, options: RequestInit) => {
        signals.push(options.signal as AbortSignal);
        return new Promise<Response>((r) => {
          resolve = r;
        });
      }),
    );
    const stamp = takeStamp()!;
    const key = [
      "user",
      stamp.userId,
      stamp.generation,
      "message-context",
      "channel",
      "target",
    ];
    let read!: ReturnType<typeof messageContext>;
    const observer = new QueryObserver(client, {
      queryKey: key,
      queryFn: ({ signal }) =>
        (read = messageContext("channel", "target", signal)),
      retry: false,
    });
    const unsubscribe = observer.subscribe(() => {});
    await vi.waitFor(() => expect(signals).toHaveLength(1));
    unsubscribe();
    observer.destroy();
    expect(signals[0]!.aborted).toBe(true);
    resolve(
      json({
        target_id: "target",
        messages: [{ id: "private" }],
        before: "2026-01-01T00:00:00Z|target",
        after: "2026-01-01T00:00:00Z|target",
      }),
    );
    await Promise.allSettled([read]);
    expect(client.getQueryData(key)).toBeUndefined();
  });
  it("debounces separate replay frames, scopes refreshes and lets an in-flight search finish", async () => {
    vi.useFakeTimers();
    const win = new EventTarget() as EventTarget & {
      setInterval: typeof setInterval;
      clearInterval: typeof clearInterval;
    };
    win.setInterval = setInterval;
    win.clearInterval = clearInterval;
    const doc = Object.assign(new EventTarget(), {
      visibilityState: "visible",
    });
    vi.stubGlobal("window", win);
    vi.stubGlobal("document", doc);
    let event!: (event: { c: string }) => void;
    const gateway = {
      onEvent: (callback: typeof event) => {
        event = callback;
        return () => {};
      },
      onCaughtUp: () => () => {},
      onGap: () => () => {},
      onResync: () => () => {},
      onDm: () => () => {},
      onAccount: () => () => {},
      onFresh: () => () => {},
    } as unknown as Gateway;
    const stamp = takeStamp()!;
    const key = [
      "user",
      stamp.userId,
      stamp.generation,
      "message-search",
      "a",
      "query",
    ];
    const other = [...key.slice(0, 4), "b", "query"];
    client.setQueryData(key, "cached");
    client.setQueryData(other, "other");
    let complete!: (result: string) => void;
    let signal!: AbortSignal;
    const query = vi.fn(({ signal: input }: { signal: AbortSignal }) => {
      signal = input;
      return query.mock.calls.length === 1
        ? new Promise<string>((resolve) => {
            complete = resolve;
          })
        : Promise.resolve("current");
    });
    const unrelated = vi.fn(async () => "unrelated");
    const a = new QueryObserver(client, {
      queryKey: key,
      queryFn: query,
      staleTime: Infinity,
    });
    const b = new QueryObserver(client, {
      queryKey: other,
      queryFn: unrelated,
      staleTime: Infinity,
    });
    const stopA = a.subscribe(() => {}),
      stopB = b.subscribe(() => {});
    const inFlight = a.refetch();
    const cleanup = attachReadRecovery(client, stamp, gateway);
    for (let frame = 0; frame < 128; frame++) {
      event({ c: "a" });
      await vi.advanceTimersByTimeAsync(1);
    }
    expect(query).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(750);
    expect(signal.aborted).toBe(false);
    expect(query).toHaveBeenCalledTimes(1);
    expect(unrelated).not.toHaveBeenCalled();
    complete("old snapshot");
    await inFlight;
    await vi.advanceTimersByTimeAsync(0);
    expect(query).toHaveBeenCalledTimes(2);
    expect(client.getQueryData(key)).toBe("current");
    expect(unrelated).not.toHaveBeenCalled();
    cleanup();
    stopA();
    stopB();
    a.destroy();
    b.destroy();
  });

  it("reads events replayed after a reconnect with the rest, once every subscribe is answered (GEL-1026)", async () => {
    const { callbacks, gateway } = recoveryPage();
    const socket = Object.assign(gateway, { catchingUp: true });
    const invalidate = vi.spyOn(client, "invalidateQueries");
    const cleanup = attachReadRecovery(client, takeStamp()!, gateway);
    callbacks.event({ c: "channel" } as never);
    await vi.advanceTimersByTimeAsync(3_000);
    expect(invalidate).not.toHaveBeenCalled();
    socket.catchingUp = false;
    callbacks.ready();
    await vi.advanceTimersByTimeAsync(750);
    expect(invalidate).toHaveBeenCalledTimes(3); // Search, context and private read snapshot.
    cleanup();
  });

  it("coalesces events, reconnects and gaps; detaches on logout and hidden polling", async () => {
    const { document, callbacks, gateway } = recoveryPage();
    const cancel = vi.spyOn(client, "invalidateQueries");
    const cleanup = attachReadRecovery(client, takeStamp()!, gateway);
    callbacks.event({ c: "channel" } as never);
    callbacks.ready();
    callbacks.gap();
    await vi.advanceTimersByTimeAsync(750);
    expect(cancel).toHaveBeenCalledTimes(3); // Search, context and private read snapshot.
    cancel.mockClear();
    document.visibilityState = "hidden";
    await vi.advanceTimersByTimeAsync(15_000);
    expect(cancel).not.toHaveBeenCalled();
    document.visibilityState = "visible";
    document.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(750);
    expect(cancel).toHaveBeenCalledTimes(3);
    cancel.mockClear();
    resetSessionForTests();
    callbacks.resync();
    await Promise.resolve();
    expect(cancel).not.toHaveBeenCalled();
    cleanup();
    expect(Object.keys(callbacks)).toEqual([]);
  });

  it("asks for no second snapshot when the first one already covers the events or focus", async () => {
    const { window, document, callbacks, gateway } = recoveryPage();
    // Enough browser for the snapshot request itself to succeed.
    Object.assign(window, {
      localStorage: {
        getItem: () => null,
        setItem: () => {},
        removeItem: () => {},
      },
    });
    vi.stubGlobal("navigator", {
      locks: {
        request: (_n: string, _o: unknown, run: () => unknown) => run(),
      },
    });
    const stamp = takeStamp()!;
    const options = readStateOptions(stamp);
    const queryFn = vi.fn(options.queryFn);
    const snapshots = () => queryFn.mock.calls.length;
    const observer = new QueryObserver(client, { ...options, queryFn });
    const stop = observer.subscribe(() => {});
    await vi.advanceTimersByTimeAsync(0);
    expect(snapshots()).toBe(1);
    const cleanup = attachReadRecovery(client, stamp, gateway);
    // Connect replays after the snapshot was asked for: one more.
    await vi.advanceTimersByTimeAsync(1);
    callbacks.ready();
    callbacks.dm("dm" as never);
    await vi.advanceTimersByTimeAsync(750);
    expect(snapshots()).toBe(2);
    // An event, then a snapshot asked for by someone else before the flush.
    callbacks.event({ c: "channel" } as never);
    await vi.advanceTimersByTimeAsync(100);
    void observer.refetch();
    await vi.advanceTimersByTimeAsync(750);
    expect(snapshots()).toBe(3);
    // An event after that snapshot was asked for, in the same batch, is not
    // in it: the flush asks again.
    callbacks.event({ c: "channel" } as never);
    await vi.advanceTimersByTimeAsync(100);
    void observer.refetch();
    await vi.advanceTimersByTimeAsync(100);
    callbacks.event({ c: "other" } as never);
    await vi.advanceTimersByTimeAsync(750);
    expect(snapshots()).toBe(5);
    // Clicking back into the window right after a snapshot.
    window.dispatchEvent(new Event("focus"));
    document.dispatchEvent(new Event("visibilitychange"));
    await vi.advanceTimersByTimeAsync(750);
    expect(snapshots()).toBe(5);
    // Deferred, not dropped: once that snapshot is 10 s old, exactly one
    // more catches up with other devices.
    await vi.advanceTimersByTimeAsync(10_000);
    expect(snapshots()).toBe(6);
    // A snapshot that failed covers nothing: focus right after asks again.
    await vi.advanceTimersByTimeAsync(10_000);
    response = () => new Response("{}", { status: 500 });
    window.dispatchEvent(new Event("focus"));
    await vi.advanceTimersByTimeAsync(750);
    const failed = snapshots();
    response = () => json([]);
    window.dispatchEvent(new Event("focus"));
    await vi.advanceTimersByTimeAsync(750);
    expect(snapshots()).toBe(failed + 1);
    cleanup();
    stop();
    observer.destroy();
  });
});

describe("focus refresh of the unread snapshot", () => {
  /** Fake window, document and gateway with a working snapshot request. */
  const browser = () => {
    vi.useFakeTimers();
    const window = new EventTarget() as EventTarget & {
      setInterval: typeof setInterval;
      clearInterval: typeof clearInterval;
    };
    Object.assign(window, {
      setInterval,
      clearInterval,
      localStorage: {
        getItem: () => null,
        setItem: () => {},
        removeItem: () => {},
      },
    });
    const document = Object.assign(new EventTarget(), {
      visibilityState: "visible",
    });
    vi.stubGlobal("window", window);
    vi.stubGlobal("document", document);
    vi.stubGlobal("navigator", {
      locks: {
        request: (_n: string, _o: unknown, run: () => unknown) => run(),
      },
    });
    const gateway = {
      onEvent: () => () => {},
      onCaughtUp: () => () => {},
      onGap: () => () => {},
      onResync: () => () => {},
      onDm: () => () => {},
      onAccount: () => () => {},
      onFresh: () => () => {},
    } as unknown as Gateway;
    const focus = () => window.dispatchEvent(new Event("focus"));
    return { document, gateway, focus };
  };
  /** A first unread snapshot, observed so that invalidation refetches it. */
  const snapshot = async () => {
    const stamp = takeStamp()!;
    const options = readStateOptions(stamp);
    const queryFn = vi.fn(options.queryFn);
    const observer = new QueryObserver(client, { ...options, queryFn });
    const stop = observer.subscribe(() => {});
    await vi.advanceTimersByTimeAsync(0);
    expect(queryFn).toHaveBeenCalledTimes(1);
    return {
      stamp,
      observer,
      snapshots: () => queryFn.mock.calls.length,
      stop: () => {
        stop();
        observer.destroy();
      },
    };
  };
  const invalidated = (
    spy: { mock: { calls: unknown[][] } },
    kind: string,
  ): readonly unknown[][] =>
    spy.mock.calls
      .map(([filter]) => (filter as { queryKey?: unknown[] }).queryKey ?? [])
      .filter((key) => key[3] === kind);

  it("leaves window focus to attachReadRecovery", () => {
    expect(readStateOptions(takeStamp()!).refetchOnWindowFocus).toBe(false);
  });

  it("refreshes on the first focus of a scope without any snapshot", async () => {
    const { gateway, focus } = browser();
    nextScopeGeneration();
    const stamp = takeStamp()!;
    const spy = vi.spyOn(client, "invalidateQueries");
    const cleanup = attachReadRecovery(client, stamp, gateway);
    focus();
    await vi.advanceTimersByTimeAsync(750);
    expect(invalidated(spy, "unread")).toHaveLength(1);
    cleanup();
  });

  it("measures snapshot age on a monotonic clock, not the system clock", async () => {
    const { gateway, focus } = browser();
    const { stamp, snapshots, stop } = await snapshot();
    const cleanup = attachReadRecovery(client, stamp, gateway);
    vi.setSystemTime(Date.now() - 3_600_000);
    focus();
    await vi.advanceTimersByTimeAsync(750);
    expect(snapshots()).toBe(1);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(snapshots()).toBe(2);
    cleanup();
    stop();
  });

  it("drops a deferred focus refresh while the tab is hidden", async () => {
    const { document, gateway, focus } = browser();
    const { stamp, snapshots, stop } = await snapshot();
    const cleanup = attachReadRecovery(client, stamp, gateway);
    focus();
    await vi.advanceTimersByTimeAsync(750);
    document.visibilityState = "hidden";
    await vi.advanceTimersByTimeAsync(10_000);
    expect(snapshots()).toBe(1);
    cleanup();
    stop();
  });

  it("skips a deferred unread request that a newer snapshot covers, but refreshes searches", async () => {
    const { gateway, focus } = browser();
    const { stamp, observer, snapshots, stop } = await snapshot();
    const spy = vi.spyOn(client, "invalidateQueries");
    const cleanup = attachReadRecovery(client, stamp, gateway);
    focus();
    await vi.advanceTimersByTimeAsync(5_000);
    // Asked for after the focus, e.g. by an event-driven refresh.
    void observer.refetch();
    await vi.advanceTimersByTimeAsync(0);
    expect(snapshots()).toBe(2);
    spy.mockClear();
    await vi.advanceTimersByTimeAsync(5_750);
    expect(snapshots()).toBe(2);
    expect(invalidated(spy, "unread")).toHaveLength(0);
    // Every channel, not only the ones events named.
    expect(invalidated(spy, "message-search")).toEqual([
      ["user", stamp.userId, stamp.generation, "message-search"],
    ]);
    expect(invalidated(spy, "message-context")).toEqual([
      ["user", stamp.userId, stamp.generation, "message-context"],
    ]);
    cleanup();
    stop();
  });
});

describe("the unread read after an event (GEL-795)", () => {
  let close = () => {};
  afterEach(() => close());
  const row = (
    channel_id: string,
    latest_order: number,
    unread_count: number,
    read_order = 1,
  ): ReadState => ({
    channel_id,
    server_id: "s",
    read_message_id: null,
    read_at: null,
    read_order,
    membership_at: "2026-10-01T00:00:00Z",
    latest_order,
    unread_count,
    mention_count: 0,
    suppress_everyone: false,
    content_hidden: false,
  });
  /** A window with its first snapshot in, and a server with `rows`. Each
   * entry of `asked` is one unread request: its channels, "all", or "all but"
   * a server. `followed` is what the socket gets the events of. */
  const open = async (rows: ReadState[], { poll = true } = {}) => {
    vi.useFakeTimers();
    const window = Object.assign(new EventTarget(), {
      setInterval: poll ? setInterval : () => 0,
      clearInterval,
      localStorage: {
        getItem: () => null,
        setItem: () => {},
        removeItem: () => {},
      },
    });
    const document = Object.assign(new EventTarget(), {
      visibilityState: "visible",
    });
    vi.stubGlobal("window", window);
    vi.stubGlobal("document", document);
    vi.stubGlobal("navigator", {
      locks: {
        request: (_n: string, _o: unknown, run: () => unknown) => run(),
      },
    });
    const server = {
      rows,
      /** Before the rows of an answer are read, and again before it is in. */
      delay: undefined as (() => Promise<unknown>) | undefined,
      /** Before v0.34 the parameter is ignored. */
      old: false,
      /** What answers instead, once. */
      instead: undefined as (() => Response | Promise<Response>) | undefined,
    };
    const asked: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => {
        const url = new URL(String(input), "http://test");
        if (url.pathname !== "/api/messages/unread") return json([]);
        const channels = url.searchParams.get("channels");
        const except = url.searchParams.get("except_server");
        asked.push(channels ?? (except ? `all but ${except}` : "all"));
        const { instead } = server;
        server.instead = undefined;
        if (instead) return instead();
        await server.delay?.();
        const answer = json(
          channels === null || server.old
            ? server.rows.filter(
                (r) => server.old || !except || r.server_id !== except,
              )
            : server.rows.filter((r) =>
                channels.split(",").includes(r.channel_id),
              ),
        );
        await server.delay?.();
        return answer;
      }),
    );
    const listeners: Record<string, (value?: unknown) => void> = {};
    const on = (type: string) => (callback: () => void) => {
      listeners[type] = callback;
      return () => {};
    };
    const followed = new Set<string>();
    const socket = { status: "open" };
    const gateway = {
      get status() {
        return socket.status;
      },
      follows: ({ s, c }: { s: string; c?: string }) => followed.has(c ?? s),
      onEvent: on("event"),
      onCaughtUp: on("ready"),
      onGap: on("gap"),
      onResync: on("resync"),
      onDm: on("dm"),
      onAccount: on("account"),
      onFresh: on("fresh"),
    } as unknown as Gateway;
    const stamp = takeStamp()!;
    const observe = () =>
      new QueryObserver(client, readStateOptions(stamp)).subscribe(() => {});
    let unsubscribe = observe();
    const detach = attachReadRecovery(client, stamp, gateway);
    close = () => {
      detach();
      unsubscribe();
    };
    await vi.advanceTimersByTimeAsync(0);
    expect(asked).toEqual(["all"]);
    asked.length = 0;
    return {
      server,
      asked,
      followed,
      socket,
      stamp,
      document,
      listeners,
      event: (event: Partial<ChatEvent>) => listeners.event!(event),
      settle: (ms = 800) => vi.advanceTimersByTimeAsync(ms),
      rows: () => client.getQueryData<ReadState[]>(readKey(stamp)),
      unobserve: () => unsubscribe(),
      observe: () => {
        unsubscribe = observe();
      },
      /** Holds the next answer back, with the rows of now. */
      hold: () => {
        const answer = json(server.rows);
        let send!: () => void;
        server.instead = () =>
          new Promise((resolve) => {
            send = () => resolve(answer);
          });
        return () => send();
      },
    };
  };

  it("asks once for the channels with events and leaves the others alone", async () => {
    const page = await open([row("a", 5, 0), row("b", 5, 0), row("x", 5, 0)]);
    page.server.rows = [row("a", 6, 1), row("b", 7, 2), row("x", 9, 4)];
    page.event({ t: "c", c: "a" });
    page.event({ t: "c", c: "b" });
    page.event({ t: "c", c: "a" });
    await page.settle();
    expect(page.asked).toEqual(["a,b"]);
    expect(page.rows()).toEqual([
      row("a", 6, 1),
      row("b", 7, 2),
      row("x", 5, 0),
    ]);
  });

  it("asks for nothing after others join, leave or change their profile", async () => {
    const page = await open([row("a", 5, 0)]);
    const search = [
      "user",
      page.stamp.userId,
      page.stamp.generation,
      "message-search",
    ];
    client.setQueryData(search, "hits");
    page.event({ t: "c", i: "other", d: { k: "j", member: {} } });
    page.event({ t: "c", i: "other", d: { k: "l" } });
    page.event({ t: "e", i: "other", d: { k: "m", profile: {} } });
    await page.settle();
    expect(page.asked).toEqual([]);
    // Hits show names.
    expect(client.getQueryState(search)?.isInvalidated).toBe(true);
  });

  it.each([
    ["the own join", { t: "c", i: user.id, d: { k: "j" } }],
    ["a kick", { t: "d", i: "other", d: { k: "k" } }],
    ["changed rights", { t: "e", d: { k: "a" } }],
    ["an unknown server event", { t: "e", i: "other", d: { k: "new" } }],
    ["an event of an unknown channel", { t: "c", c: "new" }],
  ] satisfies [string, Partial<ChatEvent>][])(
    "reads everything after %s",
    async (_, event) => {
      const page = await open([row("a", 5, 0)]);
      page.event(event);
      await page.settle();
      expect(page.asked).toEqual(["all"]);
    },
  );

  it.each(["ready", "gap", "resync", "dm"])(
    "reads everything after %s, whatever events came with it",
    async (what) => {
      const page = await open([row("a", 5, 0)]);
      page.event({ t: "c", c: "a" });
      page.listeners[what]!();
      await page.settle();
      expect(page.asked).toEqual(["all"]);
    },
  );

  it("reads everything when more channels had events than one request names", async () => {
    const rows = Array.from({ length: 51 }, (_, n) => row(`c${n}`, 5, 0));
    const page = await open(rows);
    for (const { channel_id } of rows) page.event({ t: "c", c: channel_id });
    await page.settle();
    expect(page.asked).toEqual(["all"]);
  });

  it("reads everything when a channel is missing in the answer or the request fails", async () => {
    const page = await open([row("a", 5, 0), row("b", 5, 0)]);
    page.server.rows = [row("a", 6, 1)];
    page.event({ t: "c", c: "a" });
    page.event({ t: "c", c: "b" });
    await page.settle();
    expect(page.asked).toEqual(["a,b", "all"]);
    expect(page.rows()).toEqual([row("a", 6, 1)]);
    page.asked.length = 0;
    page.server.rows = [row("a", 7, 2)];
    page.server.instead = () => new Response("{}", { status: 500 });
    page.event({ t: "c", c: "a" });
    await page.settle();
    expect(page.asked).toEqual(["a", "all"]);
    expect(page.rows()).toEqual([row("a", 7, 2)]);
  });

  it("takes the asked rows alone from an older server's whole answer", async () => {
    const page = await open([row("a", 5, 0), row("b", 5, 3)]);
    page.server.old = true;
    const answer = page.hold();
    page.event({ t: "c", c: "a" });
    await page.settle();
    // Read on another device while the answer is on its way.
    applyReadSync(client, page.stamp, [row("b", 5, 0, 5)]);
    answer();
    await page.settle(0);
    expect(page.asked).toEqual(["a"]);
    expect(page.rows()).toEqual([row("a", 5, 0), row("b", 5, 0, 5)]);
  });

  it("does not undo a mark read or mark unread that came before the answer", async () => {
    const page = await open([row("a", 5, 0, 5)]);
    page.server.rows = [row("a", 6, 1, 5)];
    let answer = page.hold();
    page.event({ t: "c", c: "a" });
    await page.settle();
    page.server.rows = [row("a", 6, 0, 6)];
    await applyMarkedRead(client, page.stamp, "a", row("a", 6, 0, 6));
    answer();
    await page.settle(0);
    expect(page.rows()).toEqual([row("a", 6, 0, 6)]);

    answer = page.hold();
    page.event({ t: "e", c: "a" });
    await page.settle();
    // Behind the position the late answer names.
    page.server.rows = [row("a", 6, 4, 2)];
    applyReadSync(client, page.stamp, [
      { ...row("a", 6, 4, 2), rewound: true },
    ]);
    answer();
    await page.settle(0);
    expect(page.rows()).toEqual([row("a", 6, 4, 2)]);
    expect(page.asked).toEqual(["a", "a", "a", "a"]);
  });

  it("drops an answer that a newer snapshot overtook", async () => {
    const page = await open([row("a", 5, 0)]);
    page.server.rows = [row("a", 6, 1)];
    const answer = page.hold();
    page.event({ t: "c", c: "a" });
    await page.settle();
    // The message is deleted again, and the socket reconnects.
    page.server.rows = [row("a", 5, 0)];
    page.listeners.ready!();
    await page.settle();
    answer();
    await page.settle(0);
    expect(page.asked).toEqual(["a", "all"]);
    expect(page.rows()).toEqual([row("a", 5, 0)]);
  });

  it("waits for a snapshot that may be older than the event", async () => {
    const page = await open([row("a", 5, 0)]);
    const answer = page.hold();
    page.listeners.ready!();
    await page.settle();
    page.server.rows = [row("a", 6, 1)];
    page.event({ t: "c", c: "a" });
    await page.settle();
    expect(page.asked).toEqual(["all"]);
    answer();
    await page.settle(0);
    expect(page.asked).toEqual(["all", "all"]);
    expect(page.rows()).toEqual([row("a", 6, 1)]);
  });

  it("does not let a channel's answer stand in for a snapshot that failed", async () => {
    const page = await open([row("a", 5, 0), row("b", 5, 0)]);
    // The events of "b" are lost in a gap, and the read after it fails.
    page.server.rows = [row("a", 5, 0), row("b", 9, 4)];
    page.server.instead = () => new Response("{}", { status: 500 });
    page.listeners.gap!();
    await page.settle();
    expect(page.rows()).toEqual([row("a", 5, 0), row("b", 5, 0)]);
    page.event({ t: "c", c: "a" });
    await page.settle();
    expect(page.asked).toEqual(["all", "all"]);
    expect(page.rows()).toEqual(page.server.rows);
  });

  it("keeps a snapshot nobody observed owed until somebody does", async () => {
    const page = await open([row("a", 5, 0), row("b", 5, 0)]);
    page.server.rows = [row("a", 6, 1), row("b", 9, 4)];
    page.unobserve();
    page.listeners.gap!();
    await page.settle();
    page.event({ t: "c", c: "a" });
    await page.settle();
    expect(page.asked).toEqual([]);
    page.observe();
    await page.settle(0);
    expect(page.asked).toEqual(["all"]);
    expect(page.rows()).toEqual(page.server.rows);
  });

  it("asks for events during a request once it is answered", async () => {
    const page = await open([row("a", 5, 0), row("b", 5, 0)]);
    page.server.rows = [row("a", 6, 1), row("b", 5, 0)];
    const answer = page.hold();
    page.event({ t: "c", c: "a" });
    await page.settle();
    page.server.rows = [row("a", 6, 1), row("b", 6, 1)];
    page.event({ t: "c", c: "b" });
    await page.settle();
    expect(page.asked).toEqual(["a"]);
    answer();
    await page.settle(0);
    expect(page.asked).toEqual(["a", "b"]);
    expect(page.rows()).toEqual(page.server.rows);
  });

  it("counts a deleted message down and closes no notification", async () => {
    const page = await open([row("a", 6, 1)]);
    vi.mocked(closeMessageNotifications).mockClear();
    // A reaction notice of the channel has the same tag as its messages.
    page.server.rows = [row("a", 5, 0)];
    page.event({ t: "d", c: "a" });
    await page.settle();
    expect(page.asked).toEqual(["a"]);
    expect(page.rows()).toEqual([row("a", 5, 0)]);
    expect(closeMessageNotifications).not.toHaveBeenCalled();
  });

  it("reads everything once a minute in a hidden tab with events", async () => {
    const page = await open([row("a", 5, 0), row("other-server", 5, 0)]);
    page.document.visibilityState = "hidden";
    page.event({ t: "c", c: "a" });
    await page.settle(59_500);
    expect(page.asked).toEqual(["a"]);
    page.server.rows = [row("a", 6, 1), row("other-server", 6, 1)];
    page.event({ t: "c", c: "a" });
    await page.settle(1_000);
    expect(page.asked).toEqual(["a", "all"]);
    expect(page.rows()).toEqual(page.server.rows);
  });

  it("reads everything once a row shows that the user left and came back", async () => {
    const page = await open([row("a", 5, 2), row("b", 5, 2)]);
    const membership_at = "2026-11-01T00:00:00Z";
    page.server.rows = [
      { ...row("a", 6, 1), membership_at },
      { ...row("b", 5, 0), membership_at },
    ];
    page.event({ t: "c", c: "a" });
    await page.settle();
    expect(page.asked).toEqual(["a", "all"]);
    expect(page.rows()).toEqual(page.server.rows);
  });

  it("keeps a read on another device that a snapshot on its way did not know", async () => {
    const page = await open([row("a", 5, 2), row("b", 5, 0)]);
    const answer = page.hold();
    page.listeners.gap!();
    await page.settle();
    const read = row("a", 5, 0, 5);
    page.server.rows = [read, row("b", 5, 0)];
    page.listeners.account!({ op: "rd", d: [read] });
    expect(page.rows()).toEqual(page.server.rows);
    answer();
    await page.settle(0);
    expect(page.rows()![0]).toEqual(row("a", 5, 2));
    await page.settle();
    expect(page.asked).toEqual(["all", "a"]);
    expect(page.rows()).toEqual(page.server.rows);
  });

  it("lets no snapshot somebody else asked for undo a channel's answer", async () => {
    const page = await open([row("a", 5, 0), row("b", 5, 0)]);
    const answer = page.hold();
    void client.invalidateQueries({ queryKey: readKey(page.stamp) });
    page.server.rows = [row("a", 6, 1), row("b", 5, 0)];
    page.event({ t: "c", c: "a" });
    await page.settle();
    answer();
    await page.settle();
    expect(page.rows()).toEqual(page.server.rows);
  });

  const of = (server_id: string, state: ReadState): ReadState => ({
    ...state,
    server_id,
  });
  /** A tab on server `big`, whose events it gets, and a member of `small`,
   * whose it does not; with a direct message. The first poll is done. */
  const tab = async () => {
    const page = await open([
      of("big", row("a", 5, 0)),
      of("big", row("b", 5, 0)),
      of("small", row("x", 5, 0)),
      row("dm", 5, 0),
    ]);
    for (const id of ["big", "a", "b", "small", "dm"]) page.followed.add(id);
    // The subscribes were confirmed after the snapshot was asked for.
    page.listeners.fresh!({ s: "big", c: "a" });
    page.listeners.fresh!({ s: "big", c: "b" });
    await page.settle(15_800);
    expect(page.asked).toEqual(["all"]);
    page.asked.length = 0;
    return page;
  };

  it("polls the server whose events come here once a minute, the others every 15 s", async () => {
    const page = await tab();
    page.server.rows = page.server.rows.map((r) =>
      r.channel_id === "a" ? r : { ...r, latest_order: 6, unread_count: 1 },
    );
    await page.settle(15_000);
    expect(page.asked).toEqual(["all but big"]);
    // Nobody told of b: a lost event, which the next whole read repairs.
    expect(page.rows()).toEqual([
      of("big", row("a", 5, 0)),
      of("big", row("b", 5, 0)),
      of("small", row("x", 6, 1)),
      row("dm", 6, 1),
    ]);
    await page.settle(45_000);
    expect(page.asked).toEqual([
      "all but big",
      "all but big",
      "all but big",
      "all",
    ]);
    expect(page.rows()).toEqual(page.server.rows);
  });

  it("polls everything while the socket is down or misses a channel", async () => {
    const page = await tab();
    page.socket.status = "reconnecting";
    await page.settle(15_000);
    page.socket.status = "open";
    page.followed.delete("b");
    await page.settle(15_000);
    expect(page.asked).toEqual(["all", "all"]);
  });

  it("polls everything once after a channel was first subscribed", async () => {
    const page = await tab();
    page.listeners.fresh!({ s: "big", c: "b" });
    await page.settle(30_000);
    expect(page.asked).toEqual(["all", "all but big"]);
  });

  it("leaves out a server with a forum, which has no messages of its own", async () => {
    const page = await tab();
    page.followed.delete("b");
    client.setQueryData(
      serverKeys.detail(page.stamp.userId, page.stamp.generation, "big"),
      { channels: [{ id: "b", kind: "forum" }] },
    );
    await page.settle(15_000);
    expect(page.asked).toEqual(["all but big"]);
  });

  it("takes conversations that came and went from the poll, and keeps what changed meanwhile", async () => {
    const page = await tab();
    const read = row("dm", 6, 0, 6);
    page.server.rows = [
      of("big", row("a", 5, 0)),
      of("big", row("b", 5, 0)),
      row("dm", 6, 1),
      row("new", 1, 1),
    ];
    const answer = page.hold();
    await page.settle(15_000);
    page.server.rows = [
      ...page.server.rows.slice(0, 2),
      read,
      row("new", 1, 1),
    ];
    page.listeners.account!({ op: "rd", d: [read] });
    answer();
    await page.settle(0);
    expect(page.rows()).toEqual(page.server.rows);
    expect(page.asked).toEqual(["all but big", "dm"]);
  });

  it("reads everything when the poll fails, and copes with an older server", async () => {
    const page = await tab();
    page.server.instead = () => new Response("{}", { status: 500 });
    await page.settle(15_000);
    expect(page.asked).toEqual(["all but big", "all"]);
    page.server.old = true;
    page.server.rows = page.server.rows.map((r) => ({
      ...r,
      latest_order: 6,
      unread_count: 1,
    }));
    await page.settle(15_000);
    expect(page.rows()![0]).toEqual(of("big", row("a", 5, 0)));
    expect(page.rows()!.slice(2)).toEqual(page.server.rows.slice(2));
  });

  it("reads everything on focus and after a block on any device", async () => {
    const page = await tab();
    await page.settle(12_000);
    window.dispatchEvent(new Event("focus"));
    await page.settle();
    page.listeners.account!({ op: "bl" });
    await page.settle();
    expect(page.asked).toEqual(["all", "all"]);
  });

  // Whatever happens in whatever order: once it is quiet, the list is what a
  // full read would answer. The seed of a failure is in its name. With the
  // poll, two conversations are of a server that sends no events.
  it.each(
    [1, 2, 3, 4, 5, 6, 7, 8].flatMap((seed) => [
      { seed, polls: false },
      { seed, polls: true },
    ]),
  )(
    "ends at the server's state after any order of events, seed $seed, polls: $polls",
    async ({ seed, polls }) => {
      let state = Math.imul(seed, 2654435761) >>> 0;
      const below = (n: number) => {
        state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
        return Math.floor((state / 2 ** 32) * n);
      };
      const ids = ["a", "b", "c", "d", "e"];
      const silent = polls ? ["d", "e"] : [];
      // Without silent ones the poll would repair what the events missed.
      const page = await open(
        ids.map((id) =>
          of(silent.includes(id) ? "small" : "big", row(id, 5, 0, 5)),
        ),
        { poll: polls },
      );
      for (const id of ["big", "small", "a", "b", "c"]) page.followed.add(id);
      const wait = (ms: number) =>
        new Promise((resolve) => setTimeout(resolve, ms));
      page.server.delay = () => wait(below(3) * 500);
      let order = 5;
      let connected = true;
      const change = (id: string, next: (old: ReadState) => ReadState) => {
        page.server.rows = page.server.rows.map((r) =>
          r.channel_id === id ? next(r) : r,
        );
        return page.server.rows.find((r) => r.channel_id === id)!;
      };
      const tell = (event: Partial<ChatEvent>) => {
        if (connected && !silent.includes(event.c ?? "")) page.event(event);
      };
      const steps = [
        (id: string) => {
          change(id, (r) => ({
            ...r,
            latest_order: ++order,
            unread_count: r.unread_count + 1,
          }));
          tell({ t: "c", c: id });
        },
        (id: string) => {
          change(id, (r) => ({
            ...r,
            unread_count: Math.max(0, r.unread_count - 1),
          }));
          tell({ t: "d", c: id });
        },
        (id: string) => {
          const read = change(id, (r) => ({
            ...r,
            read_order: r.latest_order,
            unread_count: 0,
          }));
          if (connected) page.listeners.account!({ op: "rd", d: [read] });
        },
        async (id: string) => {
          const read = change(id, (r) => ({
            ...r,
            read_order: r.latest_order,
            unread_count: 0,
          }));
          await wait(below(3) * 300);
          await applyMarkedRead(client, page.stamp, id, read);
        },
        () => tell({ i: "someone", d: { k: "j" } }),
        () => {
          connected = !connected;
          page.socket.status = connected ? "open" : "reconnecting";
          if (connected) page.listeners.ready!();
        },
      ];
      for (let round = 0; round < 60; round++) {
        for (let n = below(6); n >= 0; n--) {
          void steps[below(steps.length)]!(ids[below(ids.length)]!);
          await page.settle(below(4) * 400);
        }
        if (!connected) {
          connected = true;
          page.socket.status = "open";
          page.listeners.ready!();
        }
        await page.settle(polls ? 22_000 : 8_000);
        expect(page.rows(), `round ${round}`).toEqual(page.server.rows);
      }
      expect(page.asked).toContainEqual(
        expect.stringMatching(polls ? /^all but big$/ : /^[a-e]/),
      );
    },
  );
});
