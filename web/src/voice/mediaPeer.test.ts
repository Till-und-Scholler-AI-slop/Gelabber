import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { MediaClientFrame, MediaServerFrame } from "./media.ts";
import type { MediaConnection } from "./mediasoupConnection.ts";
import {
  LOST_SEAT_BUDGET_MS,
  MediaPeer,
  MediaRetry,
  QUICK_RETRY_MS,
} from "./mediaPeer.ts";
import { QUIET_MS } from "./testTiming.ts";

/** The largest value the random source gives, just under 1. */
const MAX_JITTER = 1 - Number.EPSILON;

describe("the answer to a join", () => {
  const joined = {
    v: 4,
    generation: "0b8a1f8e-1111-4222-8333-444455556666",
    routerRtpCapabilities: {},
    c: "voice",
    u: "ada",
  };

  function join(result: unknown) {
    const peer = new MediaPeer();
    let answer: (frame: MediaServerFrame) => void = () => {};
    peer.bind(
      {
        send: (frame) =>
          queueMicrotask(() =>
            answer({
              op: "result",
              id: (frame as { id: number }).id,
              data: result,
            } as unknown as MediaServerFrame),
          ),
        close: () => {},
        onFrame: (handler) => {
          answer = handler;
          return () => {};
        },
        onClose: () => () => {},
      },
      () => {},
    );
    return { peer, reply: peer.request("j", { tk: "ticket", v: 4 }) };
  }

  it("is taken with the seat's generation", async () => {
    const { peer, reply } = join(joined);
    await reply;
    expect(peer.serverGeneration).toBe(joined.generation);
  });

  it.each([undefined, 7, "", "0b8a1f8e", `${joined.generation}0`])(
    "is refused with the generation %s",
    async (generation) => {
      const { peer, reply } = join({ ...joined, generation });
      await expect(reply).rejects.toMatchObject({ code: "invalid_response" });
      expect(peer.accepted).toBe(false);
    },
  );
});

describe("a connection whose path is in doubt (GEL-1107)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  /** A joined peer on a line that answers after `delay` ms, or never. */
  async function line(delay: number | null) {
    const peer = new MediaPeer();
    const state = { delay, mediaBytes: 0, sent: [] as MediaClientFrame[] };
    let hear: (frame: MediaServerFrame) => void = () => {};
    let closed: () => void = () => {};
    const onClosed = vi.fn();
    peer.bind(
      {
        send: (frame) => {
          state.sent.push(frame);
          if (state.delay === null) return;
          setTimeout(
            () =>
              hear(
                frame.op === "j"
                  ? {
                      op: "result",
                      id: frame.id,
                      data: {
                        v: 4,
                        generation: "0b8a1f8e-1111-4222-8333-444455556666",
                        routerRtpCapabilities: {},
                        c: "voice",
                        u: "ada",
                      },
                    }
                  : { op: "err", id: frame.id, e: "bad_request" },
              ),
            state.delay,
          );
        },
        close: () => closed(),
        onFrame: (handler) => {
          hear = handler;
          return () => {};
        },
        onClose: (handler) => {
          closed = handler;
          return () => {};
        },
      },
      () => {},
      onClosed,
    );
    const joining = peer.request("j", { tk: "ticket", v: 4 });
    await vi.advanceTimersByTimeAsync(delay ?? 0);
    await joining;
    peer.connection = {
      close: () => {},
      getStats: async () => [
        { id: "in", type: "inbound-rtp", bytesReceived: state.mediaBytes },
      ],
    } as unknown as MediaConnection;
    const questions = () => state.sent.filter((f) => f.op === "?").length;
    return { peer, state, onClosed, questions, hear: () => hear };
  }

  it("is closed after 3 s of silence", async () => {
    const { peer, state, onClosed } = await line(0);
    state.delay = null;
    const onDead = vi.fn();
    peer.probe(onDead);
    await vi.advanceTimersByTimeAsync(2_999);
    expect(onClosed).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(onClosed).toHaveBeenCalledTimes(1);
    expect(onDead).toHaveBeenCalledTimes(1);
  });

  it.each([1_000, 2_000, 3_000, 4_900])(
    "is kept on a line whose round trip takes %i ms",
    async (delay) => {
      const { peer, onClosed } = await line(delay);
      peer.probe();
      await vi.advanceTimersByTimeAsync(20_000);
      expect(onClosed).not.toHaveBeenCalled();
    },
  );

  it("is kept while sound arrives although the socket lags, and closed once that stops", async () => {
    const { peer, state, onClosed } = await line(0);
    state.delay = null;
    peer.probe();
    for (let i = 0; i < 80; i++) {
      state.mediaBytes += 100;
      await vi.advanceTimersByTimeAsync(100);
    }
    expect(onClosed).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(3_600);
    expect(onClosed).toHaveBeenCalledTimes(1);
  });

  it("is kept when its round trip grows to 5 s all at once", async () => {
    const { peer, state, onClosed } = await line(50);
    state.delay = 5_000;
    peer.probe();
    // What was on its way arrives half a round trip late.
    await vi.advanceTimersByTimeAsync(2_550);
    for (let i = 0; i < 100; i++) {
      state.mediaBytes += 100;
      await vi.advanceTimersByTimeAsync(100);
    }
    expect(onClosed).not.toHaveBeenCalled();
  });

  it("is asked once more when the network changed again, and not for each change", async () => {
    const { peer, state, onClosed, questions } = await line(100);
    for (let i = 0; i < 10; i++) {
      peer.probe();
      await vi.advanceTimersByTimeAsync(20);
    }
    await vi.advanceTimersByTimeAsync(5_000);
    expect(questions()).toBe(2);
    expect(onClosed).not.toHaveBeenCalled();
    // The answer to an earlier question says nothing about the new network.
    peer.probe();
    state.delay = null;
    peer.probe();
    await vi.advanceTimersByTimeAsync(3_600);
    expect(onClosed).toHaveBeenCalledTimes(1);
  });

  it("is not given up for the time the page was frozen", async () => {
    const { peer, state, onClosed, hear } = await line(0);
    state.delay = null;
    peer.probe();
    await vi.advanceTimersByTimeAsync(600);
    // No timer runs in a frozen page; the clock does.
    vi.setSystemTime(Date.now() + 60_000);
    await vi.advanceTimersByTimeAsync(600);
    expect(onClosed).not.toHaveBeenCalled();
    hear()({ op: "err", id: 2, e: "bad_request" });
    await vi.advanceTimersByTimeAsync(10_000);
    expect(onClosed).not.toHaveBeenCalled();
  });

  it("asks nothing of a socket that is closed already", async () => {
    const { peer, questions } = await line(0);
    peer.close();
    peer.probe();
    expect(questions()).toBe(0);
  });
});

describe("the reconnect backoff", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  /** The delay of each try until the retry gives up, at this jitter. */
  function delays(jitter: number, retry = new MediaRetry(() => jitter)) {
    const seen: number[] = [];
    let exhausted = false;
    let scheduledAt = Date.now();
    const next = () =>
      retry.schedule(
        () => {
          seen.push(Date.now() - scheduledAt);
          scheduledAt = Date.now();
          next();
        },
        () => {
          exhausted = true;
        },
      );
    next();
    vi.runAllTimers();
    expect(exhausted).toBe(true);
    return seen;
  }

  it("retries soon, then less often, and gives up", () => {
    for (const jitter of [0, 0.5, MAX_JITTER]) {
      const seen = delays(jitter);
      expect(seen.length, `${jitter}`).toBeGreaterThan(1);
      expect(seen[0], `${jitter}`).toBeLessThanOrEqual(300);
      for (let i = 1; i < seen.length; i++)
        expect(seen[i], `${jitter} try ${i}`).toBeGreaterThanOrEqual(
          seen[i - 1]!,
        );
    }
  });

  it("never waits as long as the session tests' quiet time", () => {
    expect(Math.max(...delays(MAX_JITTER))).toBeLessThan(QUIET_MS);
  });

  it("spreads each delay with the jitter", () => {
    const low = delays(0);
    const high = delays(MAX_JITTER);
    expect(high).toHaveLength(low.length);
    low.forEach((delay, i) => expect(high[i]).toBeGreaterThan(delay));
  });

  it("starts over once cancelled", () => {
    const retry = new MediaRetry(() => 0.5);
    const first = delays(0.5, retry);
    retry.cancel();
    expect(retry.active).toBe(false);
    expect(delays(0.5, retry)).toEqual(first);
  });

  it("keeps trying a seat that connected until its budget is spent (GEL-290)", () => {
    const retry = new MediaRetry(() => 0.5);
    const start = Date.now();
    let tries = 0;
    let gaveUpAt: number | null = null;
    const next = () =>
      retry.schedule(
        () => {
          tries += 1;
          next();
        },
        () => {
          gaveUpAt = Date.now();
        },
        { patient: true },
      );
    next();
    vi.runAllTimers();
    expect(tries).toBeGreaterThan(7);
    expect(gaveUpAt! - start).toBeGreaterThanOrEqual(LOST_SEAT_BUDGET_MS);
    expect(gaveUpAt! - start).toBeLessThan(LOST_SEAT_BUDGET_MS + 5_000);
  });

  it("tries a seat that connected about every second at first, then less often", () => {
    const retry = new MediaRetry(() => 0.5);
    const start = Date.now();
    const at: number[] = [];
    const next = () =>
      retry.schedule(
        () => {
          at.push(Date.now() - start);
          next();
        },
        () => {},
        { patient: true },
      );
    next();
    vi.runAllTimers();
    const pauses = at.map((time, i) => time - (at[i - 1] ?? 0));
    expect(pauses.slice(0, 3)).toEqual([250, 500, 1000]);
    const quick = at.filter((time) => time <= QUICK_RETRY_MS);
    expect(Math.max(...pauses.slice(0, quick.length))).toBe(1000);
    // A room of 100 asks the API this often, at most.
    expect(quick.length).toBeLessThanOrEqual(17);
    expect(new Set(pauses.slice(quick.length + 1))).toEqual(new Set([4000]));
  });

  it("does not count a try that was replaced before it ran", () => {
    const retry = new MediaRetry(() => 0.5);
    const pauses: number[] = [];
    for (let i = 0; i < 4; i++) {
      // The closed socket schedules, then the failed start once more.
      retry.schedule(vi.fn(), vi.fn());
      expect(retry.active).toBe(true);
      retry.cancel(false);
      const at = Date.now();
      retry.schedule(() => pauses.push(Date.now() - at), vi.fn());
      vi.runOnlyPendingTimers();
    }
    expect(pauses).toEqual([250, 500, 1000, 2000]);
  });

  it("gives up in time also when every try is replaced", () => {
    const retry = new MediaRetry(() => 0.5);
    const gaveUp = vi.fn();
    const start = Date.now();
    while (!gaveUp.mock.calls.length) {
      retry.schedule(vi.fn(), gaveUp, { patient: true });
      vi.advanceTimersByTime(100);
      retry.cancel(false);
    }
    expect(Date.now() - start).toBeLessThan(LOST_SEAT_BUDGET_MS + 5_000);
  });

  it("tries at once when told the way back opened", () => {
    const retry = new MediaRetry(() => 0.5);
    const seen: string[] = [];
    for (let i = 0; i < 5; i++) {
      retry.schedule(
        () => seen.push("backoff"),
        () => seen.push("gave up"),
      );
      vi.runOnlyPendingTimers();
    }
    retry.schedule(
      () => seen.push("backoff"),
      () => seen.push("gave up"),
    );
    retry.schedule(
      () => seen.push("now"),
      () => seen.push("gave up"),
      {
        now: true,
      },
    );
    vi.advanceTimersByTime(0);
    expect(seen.at(-1)).toBe("now");
    vi.runAllTimers();
    expect(seen.at(-1)).toBe("now");
  });
});
