import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  SETTLE_MS,
  holdUnread,
  isUnreadHeld,
  releaseUnreadHold,
  viewAtEnd,
} from "./unreadHold.ts";

describe("a conversation marked unread (GEL-225)", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    releaseUnreadHold("c");
    vi.useRealTimers();
  });

  it("stays held while the view stays at the end where it was", () => {
    holdUnread("c");
    viewAtEnd("c", true);
    vi.advanceTimersByTime(10 * SETTLE_MS);
    expect(isUnreadHeld("c")).toBe(true);
  });

  it("ends once the view left the end and stayed back at it for a moment", () => {
    holdUnread("c");
    viewAtEnd("c", true);
    viewAtEnd("c", false);
    viewAtEnd("c", true);
    vi.advanceTimersByTime(SETTLE_MS - 1);
    expect(isUnreadHeld("c")).toBe(true);
    // Away again before the moment was over: the next return starts anew.
    viewAtEnd("c", false);
    vi.advanceTimersByTime(SETTLE_MS);
    expect(isUnreadHeld("c")).toBe(true);
    viewAtEnd("c", true);
    vi.advanceTimersByTime(SETTLE_MS);
    expect(isUnreadHeld("c")).toBe(false);
  });

  it("counts the first return when the view was not at the end as the hold began", () => {
    holdUnread("c");
    viewAtEnd("c", false);
    viewAtEnd("c", true);
    vi.advanceTimersByTime(SETTLE_MS);
    expect(isUnreadHeld("c")).toBe(false);
  });

  it("ends when released, and a pending moment does not end a later hold", () => {
    holdUnread("c");
    viewAtEnd("c", false);
    viewAtEnd("c", true);
    releaseUnreadHold("c");
    expect(isUnreadHeld("c")).toBe(false);
    holdUnread("c");
    vi.advanceTimersByTime(SETTLE_MS);
    expect(isUnreadHeld("c")).toBe(true);
  });

  it("holds each conversation on its own", () => {
    holdUnread("c");
    expect(isUnreadHeld("d")).toBe(false);
    viewAtEnd("d", false);
    viewAtEnd("d", true);
    vi.advanceTimersByTime(SETTLE_MS);
    expect(isUnreadHeld("c")).toBe(true);
    expect(isUnreadHeld("d")).toBe(false);
  });
});
