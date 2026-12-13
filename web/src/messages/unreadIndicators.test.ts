import { describe, expect, it, vi } from "vitest";

import {
  channelPlace,
  setAppBadge,
  titleWith,
  unreadMark,
} from "./unreadIndicators.ts";

describe("unread indicators", () => {
  it("counts mentions and direct messages, dots the rest", () => {
    const row = (
      channel_id: string,
      server_id: string | null,
      unread_count: number,
      mention_count = 0,
    ) => ({ channel_id, server_id, unread_count, mention_count });
    const rows = [
      row("dm", null, 2),
      row("general", "s", 5, 1),
      row("quiet", "s", 3),
      row("read", "s", 0),
    ];
    expect(unreadMark(rows, null, 0)).toEqual({ count: 3, any: true });
    expect(unreadMark(rows, "dm", 0)).toEqual({ count: 1, any: true });
    // Only a dot left: unread, but nothing to count.
    expect(unreadMark([row("quiet", "s", 3)], null, 0)).toEqual({
      count: 0,
      any: true,
    });
    expect(unreadMark([row("dm", null, 4)], "dm", 0)).toEqual({
      count: 0,
      any: false,
    });
    // A muted conversation counts for nothing, until the mute ends.
    const muted = {
      ...row("dm", null, 4),
      muted: true,
      muted_until: "1970-01-01T00:01:00Z",
    };
    expect(unreadMark([muted], null, 0)).toEqual({ count: 0, any: false });
    expect(unreadMark([muted], null, 120_000)).toEqual({ count: 4, any: true });
    // A muted channel adds no dot either.
    expect(
      unreadMark([{ ...row("quiet", "s", 3), muted: true }], null, 0),
    ).toEqual({ count: 0, any: false });
    expect(unreadMark([], null, 0)).toEqual({ count: 0, any: false });
  });

  it("leaves a channel on only mentions out unless it has one", () => {
    const quiet = {
      channel_id: "quiet",
      server_id: "s",
      unread_count: 3,
      mention_count: 0,
      level: "mentions" as const,
    };
    expect(unreadMark([quiet], null, 0)).toEqual({ count: 0, any: false });
    expect(unreadMark([{ ...quiet, mention_count: 1 }], null, 0)).toEqual({
      count: 1,
      any: true,
    });
    // A DM on only mentions still counts: every DM message is for the user.
    expect(
      unreadMark([{ ...quiet, channel_id: "dm", server_id: null }], null, 0),
    ).toEqual({ count: 3, any: true });
  });

  it("counts the mentions of a muted DM", () => {
    const dm = {
      channel_id: "dm",
      server_id: null,
      unread_count: 4,
      mention_count: 1,
      muted: true,
    };
    expect(unreadMark([dm], null, 0)).toEqual({ count: 1, any: true });
    expect(unreadMark([{ ...dm, mention_count: 0 }], null, 0)).toEqual({
      count: 0,
      any: false,
    });
  });

  // GEL-204: the switch hides the dot for plain unread messages, never what
  // counts. Marks inside the app do not pass it and keep their dot.
  it("leaves the dot of plain unread messages out when it is switched off", () => {
    const row = (
      channel_id: string,
      server_id: string | null,
      unread_count: number,
      mention_count = 0,
    ) => ({ channel_id, server_id, unread_count, mention_count });
    const plain = row("quiet", "s", 3);
    const off = unreadMark([plain], null, 0, false);
    expect(off).toEqual({ count: 0, any: false });
    expect(titleWith(null, off)).toBe("Gelabber");
    expect(
      unreadMark(
        [plain, row("general", "s", 5, 1), row("dm", null, 2)],
        null,
        0,
        false,
      ),
    ).toEqual({ count: 3, any: true });
    expect(unreadMark([plain], null, 0)).toEqual({ count: 0, any: true });
  });

  it("formats the tab title", () => {
    const mark = (count: number) => ({ count, any: count > 0 });
    expect(titleWith(null, mark(0))).toBe("Gelabber");
    expect(titleWith(null, mark(1))).toBe("(1) Gelabber");
    expect(titleWith(null, mark(99))).toBe("(99) Gelabber");
    expect(titleWith(null, mark(100))).toBe("(99+) Gelabber");
    expect(titleWith(null, mark(250))).toBe("(99+) Gelabber");
    expect(titleWith(null, { count: 0, any: true })).toBe("• Gelabber");
  });

  // GEL-315: the tab names the place, the unread mark stays in front.
  it("names the place before the app, behind the unread mark", () => {
    const place = channelPlace("allgemein", "Lerngruppe");
    expect(place).toBe("#allgemein · Lerngruppe");
    expect(titleWith(place, { count: 0, any: false })).toBe(
      "#allgemein · Lerngruppe – Gelabber",
    );
    expect(titleWith(place, { count: 3, any: true })).toBe(
      "(3) #allgemein · Lerngruppe – Gelabber",
    );
    expect(titleWith("Anna", { count: 0, any: true })).toBe(
      "• Anna – Gelabber",
    );
    // Read again: the mark goes, the place stays.
    expect(titleWith("Einstellungen", { count: 0, any: false })).toBe(
      "Einstellungen – Gelabber",
    );
  });

  it("sets and clears the app badge where the browser has one", async () => {
    const nav = {
      setAppBadge: vi.fn(() => Promise.resolve()),
      clearAppBadge: vi.fn(() => Promise.resolve()),
    };
    setAppBadge(3, nav);
    setAppBadge(0, nav);
    expect(nav.setAppBadge).toHaveBeenCalledWith(3);
    expect(nav.clearAppBadge).toHaveBeenCalledOnce();
    // No API, a refusing one: nothing thrown.
    setAppBadge(2, {});
    setAppBadge(2, undefined);
    setAppBadge(2, {
      setAppBadge: () => Promise.reject(new Error("not installed")),
    });
    setAppBadge(2, {
      setAppBadge: () => {
        throw new Error("insecure");
      },
    });
  });
});
