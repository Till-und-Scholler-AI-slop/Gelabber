import { describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";

import {
  badgeOf,
  isMuted,
  mentionedServers,
  outsideBadgeOf,
  sumBadges,
  unreadLabel,
  wantsNotification,
} from "./notifyLevel.ts";
import {
  conversationSetting,
  type InServer,
  type NotificationSetting,
} from "./notificationSettings.ts";

const NOW = Date.parse("2026-10-17T12:00:00Z");
const later = "2026-10-17T13:00:00Z";
const earlier = "2026-10-17T11:00:00Z";
const channel = (over: object = {}) => ({
  channel_id: "c",
  server_id: "s",
  unread_count: 3,
  mention_count: 0,
  ...over,
});
const dm = (over: object = {}) => ({
  channel_id: "d",
  server_id: null,
  unread_count: 2,
  mention_count: 0,
  ...over,
});

describe("notification levels", () => {
  it("ends a mute on the clock", () => {
    expect(isMuted({ muted: true, muted_until: later }, NOW)).toBe(true);
    expect(isMuted({ muted: true, muted_until: earlier }, NOW)).toBe(false);
    expect(isMuted({ muted: true, muted_until: null }, NOW)).toBe(true);
    expect(isMuted({ muted: false }, NOW)).toBe(false);
    expect(isMuted(undefined, NOW)).toBe(false);
  });

  it("shows a dot for ordinary unread and a number for mentions", () => {
    expect(badgeOf(channel(), null, NOW)).toEqual({ count: 0, dot: true });
    expect(badgeOf(channel({ mention_count: 2 }), null, NOW)).toEqual({
      count: 2,
      dot: true,
    });
    expect(badgeOf(channel({ unread_count: 0 }), null, NOW)).toEqual({
      count: 0,
      dot: false,
    });
    // DMs always count.
    expect(badgeOf(dm(), null, NOW)).toEqual({ count: 2, dot: true });
    // The conversation being read shows nothing.
    expect(badgeOf(channel({ mention_count: 1 }), "c", NOW)).toEqual({
      count: 0,
      dot: false,
    });
  });

  it("hides muted unread but keeps mentions unless the level is nothing", () => {
    const muted = { muted: true, muted_until: null };
    expect(badgeOf(channel({ ...muted, mention_count: 1 }), null, NOW)).toEqual(
      { count: 1, dot: false },
    );
    expect(badgeOf(channel(muted), null, NOW)).toEqual({
      count: 0,
      dot: false,
    });
    expect(
      badgeOf(channel({ level: "none", mention_count: 4 }), null, NOW),
    ).toEqual({ count: 0, dot: false });
    expect(badgeOf(dm(muted), null, NOW)).toEqual({ count: 0, dot: false });
    // A muted DM counts its mentions, like a muted channel.
    expect(badgeOf(dm({ ...muted, mention_count: 1 }), null, NOW)).toEqual({
      count: 1,
      dot: false,
    });
    expect(badgeOf(dm({ level: "none", mention_count: 1 }), null, NOW)).toEqual(
      { count: 0, dot: false },
    );
    // An expired mute is no mute.
    expect(
      badgeOf(channel({ muted: true, muted_until: earlier }), null, NOW),
    ).toEqual({ count: 0, dot: true });
  });

  it("keeps a channel on only mentions bold, but not outside the page", () => {
    const quiet = channel({ level: "mentions" });
    expect(badgeOf(quiet, null, NOW)).toEqual({ count: 0, dot: true });
    expect(outsideBadgeOf(quiet, null, NOW)).toEqual({ count: 0, dot: false });
    expect(
      outsideBadgeOf(
        channel({ level: "mentions", mention_count: 2 }),
        null,
        NOW,
      ),
    ).toEqual({ count: 2, dot: false });
    expect(outsideBadgeOf(channel(), null, NOW)).toEqual({
      count: 0,
      dot: true,
    });
  });

  it("adds badges up", () => {
    expect(
      sumBadges([
        { count: 1, dot: false },
        { count: 0, dot: true },
        { count: 2, dot: false },
      ]),
    ).toEqual({ count: 3, dot: true });
    expect(sumBadges([])).toEqual({ count: 0, dot: false });
  });

  it("announces by level and mute", () => {
    const plain = { dm: false, mentioned: false };
    const mention = { dm: false, mentioned: true };
    expect(wantsNotification(undefined, plain, NOW)).toBe(true);
    expect(wantsNotification({ level: "all" }, plain, NOW)).toBe(true);
    expect(wantsNotification({ level: "mentions" }, plain, NOW)).toBe(false);
    expect(wantsNotification({ level: "mentions" }, mention, NOW)).toBe(true);
    expect(
      wantsNotification(
        { level: "mentions" },
        { dm: true, mentioned: false },
        NOW,
      ),
    ).toBe(true);
    expect(wantsNotification({ level: "none" }, mention, NOW)).toBe(false);
    expect(
      wantsNotification({ muted: true, muted_until: later }, mention, NOW),
    ).toBe(false);
    expect(
      wantsNotification({ muted: true, muted_until: earlier }, plain, NOW),
    ).toBe(true);
  });
});

describe("servers where a mention waits", () => {
  it("are those with a counted mention, with their count, not with plain unread messages", () => {
    const rows = [
      channel({ channel_id: "a", server_id: "quiet" }),
      channel({ channel_id: "b", server_id: "asked", mention_count: 1 }),
      channel({ channel_id: "c", server_id: "asked", mention_count: 2 }),
      // A direct message has a number too, but is no server.
      dm(),
    ];
    expect(mentionedServers(rows, null, NOW)).toEqual(new Map([["asked", 3]]));
  });

  it("leave out the channel being read and one set to nothing", () => {
    const rows = [
      channel({ channel_id: "open", server_id: "here", mention_count: 1 }),
      channel({
        channel_id: "off",
        server_id: "silent",
        mention_count: 1,
        level: "none",
      }),
    ];
    expect(mentionedServers(rows, "open", NOW).size).toBe(0);
    expect(mentionedServers(rows, null, NOW)).toEqual(new Map([["here", 1]]));
  });
});

describe("a conversation without an unread row", () => {
  const setting = (
    scope: NotificationSetting["scope"],
    id: string,
    change: Partial<NotificationSetting>,
  ): NotificationSetting => ({
    scope,
    id,
    level: null,
    muted: false,
    muted_until: null,
    voice: false,
    live: null,
    suppress_everyone: false,
    ...change,
  });
  const s1 = {
    id: "s1",
    defaultLevel: "all" as const,
    categoryId: null as string | null,
  };

  it("follows its server's own setting", () => {
    const settings = [setting("server", "s1", { muted: true })];
    const muted = conversationSetting(settings, "c1", s1, 0);
    expect(wantsNotification(muted, { dm: false, mentioned: false }, 0)).toBe(
      false,
    );
    expect(
      conversationSetting(
        settings,
        "c1",
        { id: "s2", defaultLevel: "all", categoryId: null },
        0,
      ),
    ).toEqual({
      level: "all",
      muted: false,
      muted_until: null,
      suppress_everyone: false,
    });
    expect(conversationSetting(undefined, "c1", s1, 0)).toBeUndefined();
    // Whether @everyone and @here count is the server's (GEL-207).
    const ignoring = [setting("server", "s1", { suppress_everyone: true })];
    expect(conversationSetting(ignoring, "c1", s1, 0)?.suppress_everyone).toBe(
      true,
    );
    expect(
      conversationSetting(ignoring, "dm", null, 0)?.suppress_everyone,
    ).toBe(false);
  });

  it("falls back to the server's default, not to all (GEL-203)", () => {
    const quiet = {
      id: "s1",
      defaultLevel: "mentions" as const,
      categoryId: null,
    };
    const plain = { dm: false, mentioned: false };
    expect(conversationSetting([], "c1", quiet, 0)?.level).toBe("mentions");
    expect(
      wantsNotification(conversationSetting([], "c1", quiet, 0), plain, 0),
    ).toBe(false);
    // The member's own choice for the server wins over the default.
    const own = [setting("server", "s1", { level: "all" })];
    expect(conversationSetting(own, "c1", quiet, 0)?.level).toBe("all");
  });

  it("takes its own setting before its server's", () => {
    const settings = [
      setting("server", "s1", { level: "none" }),
      setting("channel", "c1", { level: "all" }),
      setting("channel", "c2", { muted: true }),
      setting("channel", "dm", { level: "mentions" }),
    ];
    const plain = { dm: false, mentioned: false };
    expect(conversationSetting(settings, "c1", s1, 0)?.level).toBe("all");
    expect(
      wantsNotification(conversationSetting(settings, "c1", s1, 0), plain, 0),
    ).toBe(true);
    // Inheriting the level, muted by itself.
    expect(conversationSetting(settings, "c2", s1, 0)).toEqual({
      level: "none",
      muted: true,
      muted_until: null,
      suppress_everyone: false,
    });
    // A DM has no server, only its own setting.
    expect(conversationSetting(settings, "dm", null, 0)?.level).toBe(
      "mentions",
    );
  });

  it("takes its category's level and mute between its own and the server's (GEL-171)", () => {
    const inCategory = { ...s1, categoryId: "k1" };
    const settings = [
      setting("server", "s1", { level: "none" }),
      setting("category", "k1", { level: "mentions", muted: true }),
      setting("channel", "c2", { level: "all" }),
      setting("channel", "c3", { muted: true }),
    ];
    const at = (id: string, place: InServer = inCategory) =>
      conversationSetting(settings, id, place, 0);
    expect(at("c1")).toMatchObject({ level: "mentions", muted: true });
    // A level of its own lifts the channel out of the category's mute.
    expect(at("c2")).toMatchObject({ level: "all", muted: false });
    expect(at("c3")).toMatchObject({ level: "mentions", muted: true });
    expect(at("c1", { ...s1, categoryId: null })).toMatchObject({
      level: "none",
      muted: false,
    });
  });

  it("is muted until the later of two running mutes", () => {
    const soon = new Date(NOW + 60_000).toISOString();
    const later = new Date(NOW + 3_600_000).toISOString();
    const gone = new Date(NOW - 60_000).toISOString();
    const both = [
      setting("server", "s1", { muted: true, muted_until: soon }),
      setting("channel", "c1", { muted: true, muted_until: later }),
    ];
    expect(conversationSetting(both, "c1", s1, NOW)).toMatchObject({
      muted: true,
      muted_until: later,
    });
    const expired = [
      setting("server", "s1", { muted: true, muted_until: soon }),
      setting("channel", "c1", { muted: true, muted_until: gone }),
    ];
    expect(conversationSetting(expired, "c1", s1, NOW)).toMatchObject({
      muted: true,
      muted_until: soon,
    });
  });
});

describe("unread label", () => {
  it("says unread for a dot and for every count", () => {
    expect(unreadLabel({ count: 0, dot: false })).toBeNull();
    expect(unreadLabel({ count: 0, dot: true })).toBe("Ungelesene Nachrichten");
    expect(unreadLabel({ count: 1, dot: true })).toBe(
      "1 ungelesene Benachrichtigung",
    );
    expect(unreadLabel({ count: 7, dot: false })).toBe(
      "7 ungelesene Benachrichtigungen",
    );
    expect(unreadLabel({ count: 120, dot: true })).toBe(
      "Mehr als 99 ungelesene Benachrichtigungen",
    );
  });

  it("speaks English after a switch", () => {
    setLocale("en", { persist: false });
    try {
      expect(unreadLabel({ count: 0, dot: true })).toBe("Unread messages");
      expect(unreadLabel({ count: 1, dot: true })).toBe(
        "1 unread notification",
      );
      expect(unreadLabel({ count: 7, dot: false })).toBe(
        "7 unread notifications",
      );
    } finally {
      setLocale("de", { persist: false });
    }
  });
});
