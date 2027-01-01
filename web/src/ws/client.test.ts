import { afterEach, describe, expect, it, vi } from "vitest";

import {
  CATCH_UP_LIMIT_MS,
  Gateway,
  type GatewayOptions,
  gatewayUrl,
  LIMITED_RETRY_MS,
  type SocketEvent,
  type SocketLike,
  TOO_MANY_CONNECTIONS,
} from "./client.ts";
import type { ChatEvent, LivePreviewFrame } from "./protocol.ts";
import { useServerVersion } from "../serverVersion.ts";

class FakeSocket implements SocketLike {
  sent: string[] = [];
  closed = false;
  /** A black-holed path: `close()` never completes its handshake. */
  holdClose = false;
  private listeners = new Map<string, Set<(event: SocketEvent) => void>>();

  send(data: string): void {
    this.sent.push(data);
  }

  close(): void {
    this.closed = true;
    if (!this.holdClose) this.emit("close");
  }

  addEventListener(
    type: "open" | "message" | "close" | "error",
    handler: (event: SocketEvent) => void,
  ): void {
    const set = this.listeners.get(type) ?? new Set();
    set.add(handler);
    this.listeners.set(type, set);
  }

  removeEventListener(
    type: "open" | "message" | "close" | "error",
    handler: (event: SocketEvent) => void,
  ): void {
    this.listeners.get(type)?.delete(handler);
  }

  emit(type: "open" | "message" | "close" | "error", data?: string): void {
    for (const handler of this.listeners.get(type) ?? []) {
      handler({ data });
    }
  }

  /** The server's close frame. */
  closeWith(code: number, reason: string): void {
    for (const handler of this.listeners.get("close") ?? []) {
      handler({ code, reason });
    }
  }
}

/** A gateway, not started, and the sockets it opens. */
function connect({
  holdClose = false,
  ...options
}: GatewayOptions & { holdClose?: boolean } = {}) {
  const sockets: FakeSocket[] = [];
  const gateway = new Gateway({
    url: "ws://test/ws",
    retryMs: 10,
    maxRetryMs: 10,
    heartbeatMs: 10_000,
    deadMs: 20_000,
    ...options,
    open: () => {
      const socket = new FakeSocket();
      socket.holdClose = holdClose;
      sockets.push(socket);
      return socket;
    },
  });
  return { gateway, sockets };
}

describe("gateway client", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("tells why the server ended the session, and only then (GEL-83)", async () => {
    const { gateway, sockets } = connect();
    const ended: string[] = [];
    gateway.onSessionEnded((reason) => ended.push(reason));
    gateway.start();
    sockets[0]?.emit("open");
    // A restart is no end of the session.
    sockets[0]?.closeWith(1012, "restart");
    expect(ended).toEqual([]);
    await vi.waitFor(() => {
      expect(sockets.length).toBe(2);
    });
    sockets[1]?.emit("open");
    sockets[1]?.closeWith(4401, "password_changed");
    expect(ended).toEqual(["password_changed"]);
    // It still reconnects: a cookie replaced meanwhile carries on.
    await vi.waitFor(() => {
      expect(sockets.length).toBe(3);
    });
    gateway.stop();
  });

  it("reports the page in front once, and again after a reconnect", async () => {
    const { gateway, sockets } = connect();
    gateway.start();
    sockets[0]?.emit("open");
    gateway.setInFront(true);
    gateway.setInFront(true);
    const focus = (socket?: FakeSocket) =>
      socket?.sent.filter((frame) => frame.startsWith('{"op":"f"'));
    expect(focus(sockets[0])).toEqual(['{"op":"f","on":true}']);
    sockets[0]?.emit("close");
    await vi.waitFor(() => {
      expect(sockets.length).toBe(2);
    });
    sockets[1]?.emit("open");
    expect(focus(sockets[1])).toEqual(['{"op":"f","on":true}']);
    gateway.setInFront(false);
    expect(focus(sockets[1])).toEqual([
      '{"op":"f","on":true}',
      '{"op":"f","on":false}',
    ]);
    gateway.stop();
  });

  it("says which conversation the page shows while it is in front", async () => {
    const { gateway, sockets } = connect();
    gateway.start();
    sockets[0]?.emit("open");
    const focus = (socket?: FakeSocket) =>
      socket?.sent.filter((frame) => frame.startsWith('{"op":"f"'));
    // In the background a change of conversation says nothing.
    gateway.setShowing("ch1");
    expect(focus(sockets[0])).toEqual([]);
    gateway.setInFront(true);
    gateway.setShowing("ch2");
    gateway.setShowing("ch2");
    gateway.setShowing(null);
    expect(focus(sockets[0])).toEqual([
      '{"op":"f","on":true,"c":"ch1"}',
      '{"op":"f","on":true,"c":"ch2"}',
      '{"op":"f","on":true}',
    ]);
    gateway.setShowing("ch3");
    sockets[0]?.emit("close");
    await vi.waitFor(() => {
      expect(sockets.length).toBe(2);
    });
    sockets[1]?.emit("open");
    expect(focus(sockets[1])).toEqual(['{"op":"f","on":true,"c":"ch3"}']);
    gateway.setInFront(false);
    expect(focus(sockets[1])?.at(-1)).toBe('{"op":"f","on":false}');
    gateway.stop();
  });

  it("hands the directory's frames and a moved call to the account listeners", () => {
    const socket = new FakeSocket();
    const gateway = new Gateway({
      url: "ws://test/ws",
      retryMs: 10,
      maxRetryMs: 10,
      heartbeatMs: 10_000,
      deadMs: 20_000,
      open: () => socket,
    });
    const frames: unknown[] = [];
    const stop = gateway.onAccount((frame) => frames.push(frame));
    gateway.start();
    socket.emit("open");
    socket.emit("message", '{"op":"jn","s":"srv"}');
    socket.emit("message", '{"op":"jq","s":"srv","n":2}');
    socket.emit("message", '{"op":"vm","s":"srv","c":"voice"}');
    // A group changed or was left (GEL-311).
    socket.emit("message", '{"op":"group","c":"g1"}');
    expect(frames).toEqual([
      { op: "jn", s: "srv" },
      { op: "jq", s: "srv", n: 2 },
      { op: "vm", s: "srv", c: "voice" },
      { op: "group", c: "g1" },
    ]);
    stop();
    gateway.stop();
  });

  it("re-announces idle after its subscribes on a reconnect and a resync", async () => {
    const { gateway, sockets } = connect();
    gateway.setTopics([{ s: "srv", c: "ch" }]);
    gateway.start();
    sockets[0]?.emit("open");
    gateway.sendPresence("i", false);
    sockets[0]?.emit("close");
    await vi.waitFor(() => {
      expect(sockets.length).toBe(2);
    });
    sockets[1]?.emit("open");
    // The server counts a subscribe as activity, so idle has to follow it.
    expect(sockets[1]?.sent).toEqual([
      '{"op":"s","s":"srv","c":"ch"}',
      '{"op":"p","st":"i","a":false}',
    ]);
    sockets[1]!.sent.length = 0;
    sockets[1]?.emit("message", '{"op":"resync"}');
    expect(sockets[1]?.sent.at(-1)).toBe('{"op":"p","st":"i"}');
    gateway.sendPresence("o", false);
    sockets[1]!.sent.length = 0;
    sockets[1]?.emit("message", '{"op":"resync"}');
    expect(sockets[1]?.sent).toEqual(['{"op":"s","s":"srv","c":"ch"}']);
    gateway.stop();
  });

  // GEL-198: the server moves nobody whose input it never heard of.
  it("tells a new socket of input that came while there was none", async () => {
    const { gateway, sockets } = connect();
    gateway.start();
    sockets[0]?.emit("open");
    expect(sockets[0]?.sent).toEqual(['{"op":"p","st":"o","a":false}']);
    sockets[0]?.emit("close");
    gateway.sendPresence("o", true);
    for (const a of [true, false]) {
      const next = sockets.length;
      await vi.waitFor(() => expect(sockets.length).toBe(next + 1));
      sockets[next]?.emit("open");
      expect(sockets[next]?.sent).toEqual([`{"op":"p","st":"o","a":${a}}`]);
      sockets[next]?.emit("close");
    }
    gateway.stop();
  });

  // GEL-283: a socket that comes back after an upgrade learns of it.
  it("takes the server's version from a subscribe ack", () => {
    useServerVersion.setState({ server: null });
    const { gateway, sockets } = connect();
    gateway.setTopics([{ s: "srv", c: "ch" }]);
    gateway.start();
    sockets[0]?.emit("open");
    sockets[0]?.emit("message", '{"op":"ok","s":"srv","c":"ch","n":2}');
    expect(useServerVersion.getState().server).toBeNull();
    sockets[0]?.emit(
      "message",
      '{"op":"ok","s":"srv","c":"ch","n":2,"v":"0.15.1"}',
    );
    expect(useServerVersion.getState().server).toBe("0.15.1");
    gateway.stop();
    useServerVersion.setState({ server: null });
  });

  it("resubscribes with last seq after a drop and ignores duplicate events", async () => {
    const { gateway, sockets } = connect();

    const seen: ChatEvent[] = [];
    gateway.onEvent((event) => seen.push(event));
    gateway.setTopics([{ s: "srv", c: "ch" }]);
    gateway.start();
    sockets[0]?.emit("open");

    expect(sockets[0]?.sent).toContain('{"op":"s","s":"srv","c":"ch"}');

    sockets[0]?.emit("message", '{"op":"ok","s":"srv","c":"ch","n":2}');
    sockets[0]?.emit(
      "message",
      '{"op":"e","t":"c","s":"srv","c":"ch","n":3,"i":"m3"}',
    );
    sockets[0]?.emit(
      "message",
      '{"op":"e","t":"c","s":"srv","c":"ch","n":3,"i":"m3"}',
    );
    expect(seen).toHaveLength(1);

    sockets[0]?.emit("close");
    await vi.waitFor(() => {
      expect(sockets.length).toBe(2);
    });
    sockets[1]?.emit("open");

    expect(sockets[1]?.sent).toContain('{"op":"s","s":"srv","c":"ch","n":3}');

    sockets[1]?.emit(
      "message",
      '{"op":"e","t":"e","s":"srv","c":"ch","n":3,"i":"m3"}',
    );
    sockets[1]?.emit(
      "message",
      '{"op":"e","t":"c","s":"srv","c":"ch","n":4,"i":"m4"}',
    );
    expect(seen.map((event) => event.n)).toEqual([3, 4]);

    gateway.stop();
  });

  describe("the moment to read again after a reconnect (GEL-1026)", () => {
    const ok = (s: string, c?: string) =>
      JSON.stringify({ op: "ok", s, ...(c ? { c } : {}), n: 1 });
    /** Reconnected, with `topics` asked for again and none answered. */
    async function reconnected(topics: { s: string; c?: string }[]) {
      vi.useFakeTimers();
      const { gateway, sockets } = connect();
      const caughtUp = vi.fn<() => void>();
      gateway.onCaughtUp(caughtUp);
      gateway.setTopics(topics);
      gateway.start();
      sockets[0]?.emit("open");
      // The page's first connection waits for nothing.
      expect(caughtUp).toHaveBeenCalledTimes(1);
      caughtUp.mockClear();
      sockets[0]?.emit("close");
      await vi.advanceTimersByTimeAsync(0);
      sockets[1]?.emit("open");
      return { gateway, sockets, caughtUp };
    }

    it("comes once every subscribe is answered, refusals too", async () => {
      const { gateway, sockets, caughtUp } = await reconnected([
        { s: "a" },
        { s: "a", c: "x" },
        { s: "gone" },
      ]);
      expect(gateway.catchingUp).toBe(true);
      sockets[1]?.emit("message", ok("a"));
      sockets[1]?.emit("message", ok("a", "x"));
      expect(caughtUp).not.toHaveBeenCalled();
      sockets[1]?.emit("message", '{"op":"err","e":"not_found","s":"gone"}');
      expect(caughtUp).toHaveBeenCalledTimes(1);
      expect(gateway.catchingUp).toBe(false);
      await vi.advanceTimersByTimeAsync(CATCH_UP_LIMIT_MS);
      expect(caughtUp).toHaveBeenCalledTimes(1);
      gateway.stop();
    });

    it("comes after a limit when an answer never does", async () => {
      const { gateway, sockets, caughtUp } = await reconnected([
        { s: "a" },
        { s: "b" },
      ]);
      sockets[1]?.emit("message", ok("a"));
      await vi.advanceTimersByTimeAsync(CATCH_UP_LIMIT_MS - 1);
      expect(caughtUp).not.toHaveBeenCalled();
      await vi.advanceTimersByTimeAsync(1);
      expect(caughtUp).toHaveBeenCalledTimes(1);
      // The late answer changes nothing.
      sockets[1]?.emit("message", ok("b"));
      expect(caughtUp).toHaveBeenCalledTimes(1);
      gateway.stop();
    });

    it("is not put off by sockets that keep dropping", async () => {
      const { gateway, sockets, caughtUp } = await reconnected([{ s: "a" }]);
      for (let waited = 0; waited < CATCH_UP_LIMIT_MS; waited += 500) {
        sockets.at(-1)?.emit("close");
        await vi.advanceTimersByTimeAsync(500);
        sockets.at(-1)?.emit("open");
      }
      expect(caughtUp).toHaveBeenCalledTimes(1);
      gateway.stop();
    });

    it("does not wait for a topic that was given up, nor after sign-out", async () => {
      const { gateway, caughtUp } = await reconnected([{ s: "a" }]);
      gateway.setTopics([]);
      expect(caughtUp).toHaveBeenCalledTimes(1);
      gateway.stop();
      const other = await reconnected([{ s: "a" }]);
      other.gateway.resetSession();
      await vi.advanceTimersByTimeAsync(CATCH_UP_LIMIT_MS);
      expect(other.caughtUp).not.toHaveBeenCalled();
    });
  });

  it("replies to heartbeats and reconnects after silence", async () => {
    vi.useFakeTimers();
    let now = 0;
    const { gateway, sockets } = connect({
      retryMs: 5,
      maxRetryMs: 5,
      heartbeatMs: 20,
      deadMs: 40,
      now: () => now,
    });

    gateway.start();
    sockets[0]?.emit("open");
    sockets[0]?.emit("message", '{"op":"h"}');
    expect(sockets[0]?.sent).toContain('{"op":"h"}');

    now = 50;
    await vi.advanceTimersByTimeAsync(25);
    expect(sockets.length).toBe(2);

    gateway.stop();
  });

  it("reconnects after silence even when the dead socket never reports close", async () => {
    vi.useFakeTimers();
    let now = 0;
    const { gateway, sockets } = connect({
      retryMs: 5,
      maxRetryMs: 5,
      heartbeatMs: 20,
      deadMs: 40,
      now: () => now,
      holdClose: true,
    });

    gateway.start();
    sockets[0]?.emit("open");
    now = 50;
    await vi.advanceTimersByTimeAsync(25);
    expect(sockets[0]?.closed).toBe(true);
    expect(sockets.length).toBe(2);
    // The old socket's close, if it ever comes, must not touch the new one.
    sockets[0]?.emit("close");
    sockets[1]?.emit("open");
    expect(gateway.status).toBe("open");

    gateway.stop();
  });

  it("stays silent across a new socket until the server says something", () => {
    let now = 0;
    const { gateway, sockets } = connect({
      retryMs: 5,
      maxRetryMs: 5,
      heartbeatMs: 20,
      deadMs: 40,
      now: () => now,
    });
    gateway.start();
    sockets[0]?.emit("open");
    sockets[0]?.emit("message", '{"op":"h"}');
    now = 39;
    expect(gateway.silent()).toBe(false);
    now = 40;
    expect(gateway.silent()).toBe(true);

    const atReady: boolean[] = [];
    gateway.onReady(() => atReady.push(gateway.silent()));
    gateway.reconnect();
    expect(sockets[0]?.closed).toBe(true);
    expect(sockets).toHaveLength(2);
    sockets[1]?.emit("open");
    expect(atReady).toEqual([true]);
    sockets[1]?.emit("message", '{"op":"h"}');
    expect(gateway.silent()).toBe(false);

    gateway.stop();
    gateway.reconnect();
    expect(sockets).toHaveLength(2);
  });

  it("gives up on a handshake that never answers", async () => {
    vi.useFakeTimers();
    let now = 0;
    const { gateway, sockets } = connect({
      retryMs: 5,
      maxRetryMs: 5,
      heartbeatMs: 20,
      deadMs: 40,
      now: () => now,
      holdClose: true,
    });

    gateway.start();
    now = 30;
    await vi.advanceTimersByTimeAsync(30);
    expect(sockets.length).toBe(1);
    now = 45;
    await vi.advanceTimersByTimeAsync(15);
    expect(sockets[0]?.closed).toBe(true);
    expect(sockets.length).toBe(2);

    gateway.stop();
  });

  it("reconnects at once when the browser comes back online", async () => {
    vi.useFakeTimers();
    const target = new EventTarget();
    vi.stubGlobal("window", target);
    const { gateway, sockets } = connect({
      retryMs: 1_000,
      maxRetryMs: 1_000,
      heartbeatMs: 60_000,
      deadMs: 120_000,
    });
    try {
      gateway.start();
      sockets[0]?.emit("open");
      // The first retry is immediate; the second waits for the backoff.
      sockets[0]?.emit("close");
      await vi.advanceTimersByTimeAsync(0);
      sockets[1]?.emit("close");
      expect(sockets.length).toBe(2);
      target.dispatchEvent(new Event("online"));
      expect(sockets.length).toBe(3);
      sockets[2]?.emit("open");
      gateway.stop();
      target.dispatchEvent(new Event("online"));
      expect(sockets.length).toBe(3);
    } finally {
      gateway.stop();
      vi.unstubAllGlobals();
    }
  });

  describe("an open socket when the browser comes back online", () => {
    const refused = '{"op":"err","e":"bad_request"}';
    function online() {
      vi.useFakeTimers();
      const target = new EventTarget();
      vi.stubGlobal("window", target);
      const { gateway, sockets } = connect({
        heartbeatMs: 15_000,
        deadMs: 30_000,
        probeMs: 2_500,
        holdClose: true,
      });
      gateway.start();
      sockets[0]?.emit("open");
      return {
        gateway,
        sockets,
        back: () => target.dispatchEvent(new Event("online")),
        probes: (i: number) =>
          sockets[i]?.sent.filter((frame) => frame === '{"op":"?"}').length,
      };
    }
    afterEach(() => vi.unstubAllGlobals());

    it("is replaced within seconds when it does not answer", async () => {
      const { gateway, sockets, back } = online();
      gateway.setTopics([{ s: "s", c: "c" }]);
      sockets[0]?.emit("message", '{"op":"ok","s":"s","c":"c","n":7}');
      await vi.advanceTimersByTimeAsync(5_000);
      back();
      await vi.advanceTimersByTimeAsync(2_499);
      expect(sockets[0]?.closed).toBe(false);
      await vi.advanceTimersByTimeAsync(2);
      expect(sockets[0]?.closed).toBe(true);
      expect(sockets).toHaveLength(2);
      sockets[1]?.emit("open");
      // It carries on from the last event it saw.
      expect(sockets[1]?.sent[0]).toBe('{"op":"s","s":"s","c":"c","n":7}');
      gateway.stop();
    });

    it("is left alone when it answers", async () => {
      const { gateway, sockets, back } = online();
      const errors: unknown[] = [];
      gateway.onErr((err) => errors.push(err));
      back();
      await vi.advanceTimersByTimeAsync(2_000);
      sockets[0]?.emit("message", refused);
      await vi.advanceTimersByTimeAsync(10_000);
      expect(sockets).toHaveLength(1);
      expect(errors).toEqual([]);
      gateway.stop();
    });

    it("is left alone while other frames come, and asked again", async () => {
      const { gateway, sockets, back, probes } = online();
      back();
      await vi.advanceTimersByTimeAsync(100);
      // Perhaps from before the network went.
      sockets[0]?.emit("message", '{"op":"h"}');
      await vi.advanceTimersByTimeAsync(2_400);
      expect(sockets).toHaveLength(1);
      expect(probes(0)).toBe(2);
      await vi.advanceTimersByTimeAsync(2_501);
      expect(sockets).toHaveLength(2);
      gateway.stop();
    });

    it("is asked once at a time while the network flaps", async () => {
      const { gateway, sockets, back, probes } = online();
      for (let i = 0; i < 10; i++) {
        back();
        await vi.advanceTimersByTimeAsync(200);
      }
      expect(probes(0)).toBe(1);
      await vi.advanceTimersByTimeAsync(501);
      expect(sockets).toHaveLength(2);
      // The new socket owes no answer to the old one's question.
      sockets[1]?.emit("open");
      await vi.advanceTimersByTimeAsync(10_000);
      expect(sockets).toHaveLength(2);
      gateway.stop();
    });
  });

  describe("when the app becomes visible again", () => {
    function app(options: Parameters<typeof connect>[0] = {}) {
      vi.useFakeTimers();
      const page = Object.assign(new EventTarget(), {
        visibilityState: "visible",
      });
      vi.stubGlobal("document", page);
      const { gateway, sockets } = connect({
        heartbeatMs: 15_000,
        deadMs: 30_000,
        probeMs: 2_500,
        holdClose: true,
        ...options,
      });
      gateway.start();
      const show = (state: "visible" | "hidden") => {
        page.visibilityState = state;
        page.dispatchEvent(new Event("visibilitychange"));
      };
      return {
        gateway,
        sockets,
        show,
        probes: () =>
          sockets.flatMap(({ sent }) => sent).filter((f) => f === '{"op":"?"}')
            .length,
      };
    }
    afterEach(() => vi.unstubAllGlobals());

    it("replaces a connection that died meanwhile within seconds", async () => {
      const { gateway, sockets, show, probes } = app();
      sockets[0]?.emit("open");
      show("hidden");
      await vi.advanceTimersByTimeAsync(5_000);
      expect(probes()).toBe(0);
      show("visible");
      await vi.advanceTimersByTimeAsync(2_501);
      expect(sockets).toHaveLength(2);
      gateway.stop();
    });

    it("keeps a working connection, at one question per 2.5 s of tab switches", async () => {
      const { gateway, sockets, show, probes } = app();
      sockets[0]?.emit("open");
      let answered = 0;
      for (let i = 0; i < 100; i++) {
        show("hidden");
        await vi.advanceTimersByTimeAsync(50);
        show("visible");
        await vi.advanceTimersByTimeAsync(50);
        while (answered < probes()) {
          answered++;
          sockets[0]?.emit("message", '{"op":"err","e":"bad_request"}');
        }
      }
      expect(probes()).toBeGreaterThan(0);
      expect(probes()).toBeLessThanOrEqual(4);
      await vi.advanceTimersByTimeAsync(5_000);
      expect(sockets).toHaveLength(1);
      gateway.stop();
    });

    it("leaves the waits between attempts to a restarting server as they are", async () => {
      const { gateway, sockets, show } = app({
        retryMs: 2_000,
        maxRetryMs: 2_000,
        holdClose: false,
      });
      sockets[0]?.emit("open");
      await vi.advanceTimersByTimeAsync(5_000);
      sockets[0]?.emit("close");
      await vi.advanceTimersByTimeAsync(0);
      sockets[1]?.emit("close");
      show("hidden");
      show("visible");
      expect(sockets).toHaveLength(2);
      gateway.stop();
    });

    it("starts over an attempt that got no answer", async () => {
      const { gateway, sockets, show } = app();
      show("hidden");
      await vi.advanceTimersByTimeAsync(5_000);
      expect(sockets).toHaveLength(1);
      show("visible");
      expect(sockets).toHaveLength(2);
      gateway.stop();
      await vi.advanceTimersByTimeAsync(5_000);
      show("visible");
      expect(sockets).toHaveLength(2);
    });
  });

  it("probes an open socket when a phone changes its network without going offline", async () => {
    vi.useFakeTimers();
    const connection = Object.assign(new EventTarget(), { type: "wifi" });
    vi.stubGlobal("navigator", { connection });
    const { gateway, sockets } = connect({ probeMs: 2_500, holdClose: true });
    try {
      gateway.start();
      sockets[0]?.emit("open");
      // Only a new estimate of the speed.
      connection.dispatchEvent(new Event("change"));
      await vi.advanceTimersByTimeAsync(3_000);
      expect(sockets).toHaveLength(1);
      connection.type = "cellular";
      connection.dispatchEvent(new Event("change"));
      await vi.advanceTimersByTimeAsync(2_501);
      expect(sockets).toHaveLength(2);
    } finally {
      gateway.stop();
      vi.unstubAllGlobals();
    }
  });

  it("says when other connections of the page may be dead too, and not for a new speed estimate", () => {
    vi.useFakeTimers();
    const target = new EventTarget();
    vi.stubGlobal("window", target);
    const connection = Object.assign(new EventTarget(), { type: "wifi" });
    vi.stubGlobal("navigator", { connection });
    const { gateway } = connect({ probeMs: 2_500 });
    const doubt = vi.fn();
    const off = gateway.onPathDoubt(doubt);
    try {
      gateway.start();
      connection.dispatchEvent(new Event("change"));
      expect(doubt).toHaveBeenCalledTimes(0);
      connection.type = "cellular";
      connection.dispatchEvent(new Event("change"));
      expect(doubt).toHaveBeenCalledTimes(1);
      target.dispatchEvent(new Event("online"));
      expect(doubt).toHaveBeenCalledTimes(2);
      off();
      target.dispatchEvent(new Event("online"));
      expect(doubt).toHaveBeenCalledTimes(2);
    } finally {
      gateway.stop();
      vi.unstubAllGlobals();
    }
  });

  it("asks once per failed streak whether a refused handshake means the session ended", async () => {
    vi.useFakeTimers();
    const { gateway, sockets } = connect({ retryMs: 5, maxRetryMs: 5 });
    let refused = 0;
    gateway.onRefused(() => refused++);

    gateway.start();
    sockets[0]?.emit("open");
    sockets[0]?.emit("close");
    expect(refused).toBe(0);
    for (let attempt = 1; attempt <= 3; attempt += 1) {
      await vi.advanceTimersByTimeAsync(5);
      expect(sockets).toHaveLength(attempt + 1);
      sockets[attempt]?.emit("close");
    }
    expect(refused).toBe(1);
    await vi.advanceTimersByTimeAsync(5);
    sockets[4]?.emit("open");
    sockets[4]?.emit("close");
    await vi.advanceTimersByTimeAsync(5);
    sockets[5]?.emit("close");
    expect(refused).toBe(2);

    gateway.stop();
  });

  it("tells subscribers where the socket stands", async () => {
    vi.useFakeTimers();
    const { gateway, sockets } = connect({ retryMs: 5, maxRetryMs: 5 });
    const seen: string[] = [];
    const off = gateway.onStatus((status) => seen.push(status));

    gateway.start();
    sockets[0]?.emit("open");
    expect(gateway.status).toBe("open");
    sockets[0]?.close();
    expect(gateway.status).toBe("reconnecting");
    await vi.advanceTimersByTimeAsync(1);
    sockets[1]?.emit("open");
    gateway.stop();
    expect(seen).toEqual([
      "connecting",
      "open",
      "reconnecting",
      "reconnecting",
      "open",
      "idle",
    ]);

    off();
    gateway.start();
    expect(seen.at(-1)).toBe("idle");
    gateway.stop();
  });

  it("jitters later reconnects between half and all of the backoff", async () => {
    vi.useFakeTimers();
    const random = vi.spyOn(Math, "random");
    const { gateway, sockets } = connect({
      retryMs: 100,
      maxRetryMs: 400,
      heartbeatMs: 60_000,
      deadMs: 120_000,
    });

    gateway.start();
    // The first retry stays immediate.
    sockets[0]?.emit("close");
    await vi.advanceTimersByTimeAsync(0);
    expect(sockets).toHaveLength(2);
    // No socket opens, so every close is the next attempt:
    // [backoff, Math.random(), expected delay].
    for (const [base, value, delay] of [
      [100, 0, 50],
      [200, 0.999, 200],
      [400, 0, 200],
      [400, 0.999, 400],
    ] as const) {
      random.mockReturnValueOnce(value);
      const count = sockets.length;
      sockets[count - 1]?.emit("close");
      await vi.advanceTimersByTimeAsync(delay - 1);
      expect(sockets, `backoff ${base}`).toHaveLength(count);
      await vi.advanceTimersByTimeAsync(1);
      expect(sockets, `backoff ${base}`).toHaveLength(count + 1);
    }

    gateway.stop();
    random.mockRestore();
  });

  it("backs off when the server closes every socket right after it opens", async () => {
    vi.useFakeTimers();
    const random = vi.spyOn(Math, "random").mockReturnValue(0);
    const { gateway, sockets } = connect({
      retryMs: 100,
      maxRetryMs: 400,
      heartbeatMs: 60_000,
      deadMs: 120_000,
    });

    gateway.start();
    // As a failed subscribe write does: open, then close at once.
    sockets[0]?.emit("open");
    sockets[0]?.emit("close");
    await vi.advanceTimersByTimeAsync(0);
    expect(sockets).toHaveLength(2);
    for (const delay of [50, 100, 200, 200]) {
      const count = sockets.length;
      sockets[count - 1]?.emit("open");
      sockets[count - 1]?.emit("close");
      await vi.advanceTimersByTimeAsync(delay - 1);
      expect(sockets, `delay ${delay}`).toHaveLength(count);
      await vi.advanceTimersByTimeAsync(1);
      expect(sockets, `delay ${delay}`).toHaveLength(count + 1);
    }

    gateway.stop();
    random.mockRestore();
  });

  it("reconnects at once after a socket that stayed up drops", async () => {
    vi.useFakeTimers();
    const random = vi.spyOn(Math, "random").mockReturnValue(0);
    let now = 0;
    const { gateway, sockets } = connect({
      retryMs: 100,
      maxRetryMs: 400,
      heartbeatMs: 60_000,
      deadMs: 120_000,
      now: () => now,
    });

    gateway.start();
    // A streak of failed sockets builds up the backoff…
    sockets[0]?.emit("close");
    await vi.advanceTimersByTimeAsync(0);
    sockets[1]?.emit("close");
    await vi.advanceTimersByTimeAsync(50);
    sockets[2]?.emit("close");
    await vi.advanceTimersByTimeAsync(100);
    expect(sockets).toHaveLength(4);
    // …and a socket that lived through a heartbeat interval clears it.
    sockets[3]?.emit("open");
    now += 60_000;
    sockets[3]?.emit("close");
    await vi.advanceTimersByTimeAsync(0);
    expect(sockets).toHaveLength(5);
    sockets[4]?.emit("close");
    await vi.advanceTimersByTimeAsync(49);
    expect(sockets).toHaveLength(5);
    await vi.advanceTimersByTimeAsync(1);
    expect(sockets).toHaveLength(6);

    gateway.stop();
    random.mockRestore();
  });

  it("reconnects at once after the watchdog drops a socket that stayed up", async () => {
    vi.useFakeTimers();
    const random = vi.spyOn(Math, "random").mockReturnValue(0);
    let now = 0;
    // A black-holed path: only the watchdog notices it.
    const { gateway, sockets } = connect({
      retryMs: 100,
      maxRetryMs: 400,
      heartbeatMs: 20,
      deadMs: 40,
      now: () => now,
      holdClose: true,
    });

    gateway.start();
    // A streak of failed sockets builds up the backoff…
    sockets[0]?.emit("close");
    await vi.advanceTimersByTimeAsync(0);
    sockets[1]?.emit("close");
    await vi.advanceTimersByTimeAsync(50);
    sockets[2]?.emit("close");
    await vi.advanceTimersByTimeAsync(100);
    expect(sockets).toHaveLength(4);
    // …and a socket that went silent after a heartbeat interval clears it.
    sockets[3]?.emit("open");
    now += 50;
    await vi.advanceTimersByTimeAsync(20);
    expect(sockets[3]?.closed).toBe(true);
    // A 0 ms timeout set inside a fake-timer tick runs 1 ms later; the old
    // backoff would wait 200 ms.
    await vi.advanceTimersByTimeAsync(1);
    expect(sockets).toHaveLength(5);

    gateway.stop();
    random.mockRestore();
  });

  it("starts a new session without the old backoff", async () => {
    vi.useFakeTimers();
    const { gateway, sockets } = connect({
      retryMs: 1_000,
      maxRetryMs: 1_000,
      heartbeatMs: 60_000,
      deadMs: 120_000,
    });
    const seen: string[] = [];
    gateway.onStatus((status) => seen.push(status));

    gateway.start();
    sockets[0]?.emit("open");
    sockets[0]?.emit("close");
    await vi.advanceTimersByTimeAsync(0);
    sockets[1]?.emit("open");
    gateway.stop();
    seen.length = 0;
    gateway.start();
    expect(seen).toEqual(["connecting"]);
    sockets[2]?.emit("close");
    await vi.advanceTimersByTimeAsync(0);
    expect(sockets).toHaveLength(4);

    gateway.stop();
  });

  describe("over the account's socket limit (GEL-541)", () => {
    const limitedGateway = () => {
      const { gateway, sockets } = connect({
        retryMs: 100,
        maxRetryMs: 400,
        heartbeatMs: 60_000,
        deadMs: 120_000,
      });
      const seen: string[] = [];
      gateway.onStatus((status) => seen.push(status));
      let ready = 0;
      gateway.onReady(() => ready++);
      return { gateway, sockets, seen, ready: () => ready };
    };
    // The server accepts the upgrade, then closes it at once.
    const refuse = (socket?: FakeSocket) => {
      socket?.emit("open");
      socket?.closeWith(TOO_MANY_CONNECTIONS, "too_many_connections");
    };

    it("opens the gateway on the page's host", () => {
      expect(gatewayUrl()).toBe("/ws");
      vi.stubGlobal("location", { protocol: "https:", host: "chat.test" });
      try {
        expect(gatewayUrl()).toBe("wss://chat.test/ws");
      } finally {
        vi.unstubAllGlobals();
      }
    });

    it("waits the long delay instead of the backoff", async () => {
      vi.useFakeTimers();
      const random = vi.spyOn(Math, "random");
      const { gateway, sockets } = limitedGateway();
      gateway.start();
      for (const [value, delay] of [
        [0, LIMITED_RETRY_MS / 2],
        [0.999, Math.round(LIMITED_RETRY_MS * 0.9995)],
      ] as const) {
        random.mockReturnValueOnce(value);
        const count = sockets.length;
        refuse(sockets[count - 1]);
        expect(gateway.status).toBe("limited");
        await vi.advanceTimersByTimeAsync(delay - 1);
        expect(sockets, `random ${value}`).toHaveLength(count);
        await vi.advanceTimersByTimeAsync(1);
        expect(sockets, `random ${value}`).toHaveLength(count + 1);
      }
      gateway.stop();
      random.mockRestore();
    });

    it("tries again at once when the page comes to the front", async () => {
      vi.useFakeTimers();
      const { gateway, sockets } = limitedGateway();
      gateway.start();
      refuse(sockets[0]);
      gateway.setInFront(true);
      expect(sockets).toHaveLength(2);
      // The long wait is over with it, and a try in flight is left alone.
      gateway.setInFront(false);
      gateway.setInFront(true);
      await vi.advanceTimersByTimeAsync(LIMITED_RETRY_MS);
      expect(sockets).toHaveLength(2);
      gateway.stop();
    });

    it("counts a socket as open only once the server sends a frame on it", async () => {
      vi.useFakeTimers();
      const { gateway, sockets, seen, ready } = limitedGateway();
      gateway.setTopics([{ s: "srv", c: "ch" }]);
      gateway.start();
      refuse(sockets[0]);
      seen.length = 0;
      const readyBefore = ready();

      // Accepted and closed again: no "open", no ready, still limited.
      gateway.setInFront(true);
      refuse(sockets[1]);
      expect(seen).toEqual(["limited"]);
      expect(ready()).toBe(readyBefore);

      // A slot is free: the socket opens, subscribes, and counts once the
      // server answers.
      gateway.setInFront(false);
      gateway.setInFront(true);
      sockets[2]?.emit("open");
      expect(sockets[2]?.sent).toContain('{"op":"s","s":"srv","c":"ch"}');
      expect(gateway.status).toBe("limited");
      expect(ready()).toBe(readyBefore);
      sockets[2]?.emit("message", '{"op":"ok","s":"srv","c":"ch","n":3}');
      expect(gateway.status).toBe("open");
      expect(ready()).toBe(readyBefore + 1);
      expect(gateway.cursorsSnapshot.get("c:ch")).toBe(3);

      // The limit is over: a later drop takes the short backoff.
      sockets[2]?.emit("close");
      expect(gateway.status).toBe("reconnecting");
      await vi.advanceTimersByTimeAsync(400);
      expect(sockets).toHaveLength(4);
      gateway.stop();
    });

    it("forgets the limit when the session stops", () => {
      const { gateway, sockets } = limitedGateway();
      gateway.start();
      refuse(sockets[0]);
      gateway.stop();
      expect(gateway.status).toBe("idle");
      gateway.start();
      expect(gateway.status).toBe("connecting");
      sockets[1]?.emit("open");
      expect(gateway.status).toBe("open");
      gateway.stop();
    });
  });

  it("routes signaling off the chat event stream", () => {
    const { gateway, sockets } = connect();

    const chat: ChatEvent[] = [];
    const sigs: { t: string }[] = [];
    gateway.onEvent((event) => chat.push(event));
    gateway.onSig((event) => sigs.push(event));
    gateway.start();
    sockets[0]?.emit("open");
    gateway.send({ op: "sig", t: "j", s: "srv", c: "voice" });
    expect(sockets[0]?.sent).toContain(
      '{"op":"sig","t":"j","s":"srv","c":"voice"}',
    );

    sockets[0]?.emit(
      "message",
      '{"op":"sig","t":"j","s":"srv","c":"voice","u":"u1"}',
    );
    sockets[0]?.emit("message", '{"op":"e","t":"c","s":"srv","c":"ch","n":1}');
    expect(sigs).toEqual([
      { op: "sig", t: "j", s: "srv", c: "voice", u: "u1" },
    ]);
    expect(chat).toHaveLength(1);

    gateway.stop();
  });

  it("forwards presence and typing without touching chat cursors", () => {
    const { gateway, sockets } = connect();
    const presence: unknown[] = [];
    const typing: unknown[] = [];
    const events: ChatEvent[] = [];
    gateway.onPresence((frame) => presence.push(frame));
    gateway.onTyping((frame) => typing.push(frame));
    gateway.onEvent((event) => events.push(event));
    gateway.setTopics([{ s: "srv", c: "ch" }]);
    gateway.start();
    sockets[0]?.emit("open");
    sockets[0]?.emit("message", '{"op":"ok","s":"srv","c":"ch","n":2}');
    sockets[0]?.emit("message", '{"op":"p","s":"srv","u":"u1","st":"o"}');
    sockets[0]?.emit(
      "message",
      '{"op":"y","s":"srv","c":"ch","u":"u1","on":true}',
    );
    expect(presence).toEqual([{ op: "p", s: "srv", u: "u1", st: "o" }]);
    expect(typing).toEqual([{ op: "y", s: "srv", c: "ch", u: "u1", on: true }]);
    expect(events).toHaveLength(0);
    expect(gateway.cursorsSnapshot.get("c:ch")).toBe(2);

    gateway.sendPresence("i", false);
    gateway.sendTyping("srv", "ch", false);
    expect(sockets[0]?.sent).toContain('{"op":"p","st":"i","a":false}');
    expect(sockets[0]?.sent).toContain(
      '{"op":"y","s":"srv","c":"ch","on":false}',
    );
    gateway.stop();
  });

  it("resetSession forgets topics and resume cursors", () => {
    const { gateway, sockets } = connect();
    const seen: ChatEvent[] = [];
    gateway.onEvent((event) => {
      seen.push(event);
      gateway.resetSession();
    });
    gateway.setTopics([{ s: "srv", c: "ch" }]);
    gateway.start();
    sockets[0]?.emit("open");
    sockets[0]?.emit("message", '{"op":"ok","s":"srv","c":"ch","n":4}');
    expect(gateway.cursorsSnapshot.get("c:ch")).toBe(4);

    sockets[0]?.emit(
      "message",
      '{"op":"e","t":"c","s":"srv","c":"ch","n":5,"i":"m5"}',
    );
    expect(seen).toHaveLength(1);
    expect(gateway.cursorsSnapshot.size).toBe(0);

    gateway.setTopics([{ s: "srv", c: "ch" }]);
    gateway.start();
    sockets.at(-1)?.emit("open");
    const latest = sockets.at(-1);
    expect(latest?.sent).toContain('{"op":"s","s":"srv","c":"ch"}');
    expect(latest?.sent.some((frame) => frame.includes('"n"'))).toBe(false);
    gateway.stop();
  });

  it("keeps gap heads pending and rejects acknowledgements from an older gap or session", () => {
    const { gateway, sockets } = connect();
    gateway.start();
    sockets[0]!.emit("open");
    const frame = (data: unknown) =>
      sockets.at(-1)!.emit("message", JSON.stringify(data));
    frame({ op: "ok", s: "srv", c: "ch", n: 2 });
    frame({ op: "gap", s: "srv", c: "ch" });
    frame({ op: "ok", s: "srv", c: "ch", n: 9 });
    const old = gateway.gapRecoveries()[0]!;
    expect(gateway.cursorsSnapshot.get("c:ch")).toBe(2);
    frame({ op: "gap", s: "srv", c: "ch" });
    frame({ op: "ok", s: "srv", c: "ch", n: 12 });
    const current = gateway.gapRecoveries()[0]!;
    gateway.completeGap(old);
    expect(gateway.gapRecoveries()).toEqual([current]);
    expect(gateway.cursorsSnapshot.get("c:ch")).toBe(2);
    gateway.completeGap(current);
    expect(gateway.cursorsSnapshot.get("c:ch")).toBe(12);
    gateway.resetSession();
    gateway.start();
    sockets.at(-1)!.emit("open");
    frame({ op: "gap", s: "srv", c: "ch" });
    frame({ op: "ok", s: "srv", c: "ch", n: 1 });
    gateway.completeGap(current);
    expect(gateway.cursorsSnapshot.get("c:ch")).toBeUndefined();
    expect(gateway.gapRecoveries()).toHaveLength(1);
    gateway.completeGap(gateway.gapRecoveries()[0]!);
    expect(gateway.cursorsSnapshot.get("c:ch")).toBe(1);
    gateway.stop();
  });

  it("a late close of the previous socket does not drop the next one", async () => {
    class DeferredCloseSocket extends FakeSocket {
      override close(): void {
        // The browser fires close on a later turn. The test emits it.
      }
    }

    const sockets: DeferredCloseSocket[] = [];
    const gateway = new Gateway({
      url: "ws://test/ws",
      heartbeatMs: 60_000,
      open: () => {
        const socket = new DeferredCloseSocket();
        sockets.push(socket);
        return socket;
      },
    });

    gateway.start();
    sockets[0]?.emit("open");
    gateway.resetSession();
    gateway.start();
    const next = sockets[1];
    next?.emit("open");
    expect(sockets).toHaveLength(2);

    sockets[0]?.emit("close");
    sockets[0]?.emit("message", '{"op":"h"}');
    sockets[0]?.emit("open");
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(sockets).toHaveLength(2);
    expect(next?.sent.some((frame) => frame.includes('"op":"h"'))).toBe(false);
    gateway.send({ op: "h" });
    expect(next?.sent).toContain('{"op":"h"}');

    gateway.stop();
    sockets[1]?.emit("close");
    gateway.send({ op: "h" });
    expect(sockets).toHaveLength(2);
  });
});

describe("epoch-aware transport", () => {
  function setup() {
    const socket = new FakeSocket();
    const gateway = new Gateway({ open: () => socket });
    const events: ChatEvent[] = [];
    gateway.onEvent((event) => events.push(event));
    gateway.setTopics([{ s: "s", c: "c" }]);
    gateway.start();
    socket.emit("open");
    const frame = (body: unknown) =>
      socket.emit("message", JSON.stringify(body));
    return { gateway, socket, events, frame };
  }
  it("accepts smaller new-epoch events and resumes with the new pair only after REST", () => {
    const { gateway, socket, events, frame } = setup();
    try {
      frame({ op: "ok", s: "s", c: "c", ep: "old", n: 500 });
      frame({ op: "gap", s: "s", c: "c", ep: "new" });
      frame({ op: "ok", s: "s", c: "c", ep: "new", n: 0 });
      frame({ op: "e", s: "s", c: "c", ep: "new", n: 1, t: "c", i: "m", r: 9 });
      frame({ op: "e", s: "s", c: "c", ep: "new", n: 1, t: "c", i: "m", r: 9 });
      expect(events.map((e) => e.n)).toEqual([1]);
      expect(gateway.topicCursorsSnapshot.get("c:c")).toEqual({
        ep: "old",
        n: 500,
      });
      gateway.completeGap(gateway.gapRecoveries()[0]!);
      expect(gateway.topicCursorsSnapshot.get("c:c")).toEqual({
        ep: "new",
        n: 1,
      });
      socket.sent.length = 0;
      gateway.setTopics([]);
      gateway.setTopics([{ s: "s", c: "c" }]);
      expect(socket.sent.map((s) => JSON.parse(s))).toContainEqual({
        op: "s",
        s: "s",
        c: "c",
        ep: "new",
        n: 1,
      });
    } finally {
      gateway.stop();
    }
  });
  it("does not finalize a fast REST read before the authoritative ok head arrives", () => {
    const { gateway, frame } = setup();
    try {
      frame({ op: "ok", s: "s", c: "c", ep: "epoch", n: 100 });
      frame({ op: "gap", s: "s", c: "c", ep: "epoch" });
      gateway.completeGap(gateway.gapRecoveries()[0]!);
      expect(gateway.topicCursorsSnapshot.get("c:c")).toEqual({
        ep: "epoch",
        n: 100,
      });
      expect(gateway.gapRecoveries()).toEqual([]); // Already reconciled, no REST loop while waiting for ok.
      frame({ op: "ok", s: "s", c: "c", ep: "epoch", n: 0 });
      expect(gateway.topicCursorsSnapshot.get("c:c")).toEqual({
        ep: "epoch",
        n: 0,
      });
    } finally {
      gateway.stop();
    }
  });
  it("notices an epoch change on a live event even without a preceding gap", () => {
    const { gateway, events, frame } = setup();
    try {
      frame({ op: "ok", s: "s", c: "c", ep: "old", n: 100 });
      frame({ op: "e", s: "s", c: "c", ep: "new", n: 1, t: "e", i: "m", r: 3 });
      expect(events).toHaveLength(1);
      expect(gateway.gapRecoveries()).toHaveLength(1);
      gateway.completeGap(gateway.gapRecoveries()[0]!);
      expect(gateway.topicCursorsSnapshot.get("c:c")).toEqual({
        ep: "new",
        n: 1,
      });
    } finally {
      gateway.stop();
    }
  });
  it("passes on new preview images of Lives (GEL-222)", () => {
    const { gateway, events, frame } = setup();
    const previews: LivePreviewFrame[] = [];
    gateway.onLivePreview((preview) => previews.push(preview));
    try {
      frame({ op: "lp", s: "s", c: "lounge", u: "ada", n: 5 });
      frame({ op: "lp", s: "s", c: "lounge", u: "ada" });
      expect(previews).toEqual([
        { op: "lp", s: "s", c: "lounge", u: "ada", n: 5 },
        { op: "lp", s: "s", c: "lounge", u: "ada" },
      ]);
      expect(events).toEqual([]);
    } finally {
      gateway.stop();
    }
  });
  it("follows a topic from its confirmation until a gap or the unsubscribe", () => {
    const { gateway, frame } = setup();
    const topic = { s: "s", c: "c" };
    try {
      gateway.setTopics([topic]);
      expect(gateway.follows(topic)).toBe(false);
      frame({ op: "ok", s: "s", c: "c", n: 4, ep: "one" });
      expect(gateway.follows(topic)).toBe(true);
      frame({ op: "gap", s: "s", c: "c", ep: "one" });
      expect(gateway.follows(topic)).toBe(false);
      for (const gap of gateway.gapRecoveries()) gateway.completeGap(gap);
      frame({ op: "ok", s: "s", c: "c", n: 9, ep: "one" });
      expect(gateway.follows(topic)).toBe(true);
      gateway.setTopics([]);
      expect(gateway.follows(topic)).toBe(false);
    } finally {
      gateway.stop();
    }
  });
  it("resync resubscribes every topic and reaches sockets with no topics; private DM stays off chat", () => {
    const { gateway, socket, events, frame } = setup();
    let resyncs = 0;
    const discovered: string[] = [];
    gateway.onResync(() => resyncs++);
    gateway.onDm((id) => discovered.push(id));
    try {
      gateway.setTopics([{ s: "s" }, { s: "s", c: "c" }]);
      socket.sent.length = 0;
      frame({ op: "resync" });
      expect(
        socket.sent.map((s) => JSON.parse(s)).filter((s) => s.op === "s"),
      ).toHaveLength(2);
      gateway.setTopics([]);
      frame({ op: "resync" });
      frame({ op: "dm", c: "private" });
      expect(resyncs).toBe(2);
      expect(discovered).toEqual(["private"]);
      expect(events).toEqual([]);
    } finally {
      gateway.stop();
    }
  });
});

it("acknowledges an epoch gap followed only by live delivery after reconciliation", () => {
  const socket = new FakeSocket();
  const gateway = new Gateway({ open: () => socket });
  const events: ChatEvent[] = [];
  gateway.onEvent((e) => events.push(e));
  gateway.start();
  socket.emit("open");
  const frame = (body: unknown) => socket.emit("message", JSON.stringify(body));
  try {
    frame({ op: "ok", s: "s", c: "c", ep: "old", n: 100 });
    frame({ op: "gap", s: "s", c: "c", ep: "new" });
    frame({ op: "e", s: "s", c: "c", ep: "new", n: 1, t: "c", i: "m", r: 50 });
    expect(events).toHaveLength(1);
    expect(gateway.cursorsSnapshot.get("c:c")).toBe(100);
    gateway.completeGap(gateway.gapRecoveries()[0]!);
    expect(gateway.topicCursorsSnapshot.get("c:c")).toEqual({
      ep: "new",
      n: 1,
    });
  } finally {
    gateway.stop();
  }
});
