import { afterEach, describe, expect, it, vi } from "vitest";
import {
  BACK_DEPTH,
  clearMessageJump,
  JUMP_TTL_MS,
  peekMessageJump,
  popPlace,
  pushPlace,
  requestMessageJump,
  restoreOf,
  type Place,
} from "./messageJump.ts";

afterEach(() => {
  clearMessageJump("c1");
  vi.useRealTimers();
});

describe("message jump", () => {
  it("opens only the channel it was asked for, until cleared", () => {
    requestMessageJump({ channelId: "c1", messageId: "m1" });
    expect(peekMessageJump("c2")).toBeNull();
    expect(peekMessageJump("c1")).toBe("m1");
    clearMessageJump("c1");
    expect(peekMessageJump("c1")).toBeNull();
  });

  it("is dropped when no page took it up in time", () => {
    vi.useFakeTimers();
    requestMessageJump({ channelId: "c1", messageId: "m1" });
    vi.advanceTimersByTime(JUMP_TTL_MS + 1);
    expect(peekMessageJump("c1")).toBeNull();
  });
});

describe("going back after jumps", () => {
  const listed = (ids: string[]) => (id: string) => ids.includes(id);

  it("goes back through several jumps, newest first", () => {
    let stack = pushPlace([], { at: "list", id: "a", offset: 40 });
    stack = pushPlace(stack, { at: "list", id: "b", offset: -12 });
    const first = popPlace(stack)!;
    expect(first.place).toEqual({ at: "list", id: "b", offset: -12 });
    const second = popPlace(first.rest)!;
    expect(second.place).toEqual({ at: "list", id: "a", offset: 40 });
    expect(popPlace(second.rest)).toBeNull();
  });

  it("goes back and forth more than once", () => {
    let stack: readonly Place[] = [];
    for (let round = 0; round < 3; round++) {
      stack = pushPlace(stack, { at: "list", id: "reply", offset: 100 });
      const popped = popPlace(stack)!;
      expect(popped.place).toEqual({ at: "list", id: "reply", offset: 100 });
      stack = popped.rest;
    }
    expect(stack).toEqual([]);
  });

  it("keeps the newest places only", () => {
    let stack: readonly Place[] = [];
    for (let i = 0; i < BACK_DEPTH + 5; i++)
      stack = pushPlace(stack, { at: "list", id: `m${i}`, offset: 0 });
    expect(stack).toHaveLength(BACK_DEPTH);
    expect(stack[0]).toEqual({ at: "list", id: "m5", offset: 0 });
  });

  it("shows a place in the list when the list has its row", () => {
    expect(restoreOf({ at: "latest" }, listed([]))).toEqual({
      show: "latest",
    });
    expect(
      restoreOf({ at: "list", id: "a", offset: 8 }, listed(["a"])),
    ).toEqual({ show: "list", id: "a", offset: 8 });
    // A place in a context whose row has joined the list.
    expect(
      restoreOf(
        { at: "context", target: "t", id: "a", offset: 8 },
        listed(["a"]),
      ),
    ).toEqual({ show: "list", id: "a", offset: 8 });
  });

  it("opens a context around the row when the list does not have it", () => {
    expect(
      restoreOf({ at: "context", target: "t", id: "a", offset: 8 }, listed([])),
    ).toEqual({ show: "context", target: "t", id: "a", offset: 8 });
    expect(restoreOf({ at: "list", id: "a", offset: 8 }, listed([]))).toEqual({
      show: "context",
      target: "a",
      id: "a",
      offset: 8,
    });
  });
});
