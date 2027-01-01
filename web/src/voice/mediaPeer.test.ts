import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { MediaServerFrame } from "./media.ts";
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
