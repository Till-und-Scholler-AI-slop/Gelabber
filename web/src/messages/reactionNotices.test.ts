import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import type { NoticeDevice } from "./messageNotices.ts";
import {
  reactionNotice,
  reactionNoticeDecision,
  reactionNotificationText,
  reactionSentence,
  type ReactionNotice,
} from "./reactionNotices.ts";

const AT = "2026-12-17T10:00:00.000Z";

/** An `rx` frame as the server sends it for a server channel. */
const frame = {
  op: "rx",
  message: "0b7a3c52-6f0e-4d8e-9c55-2f1e3b9a7d10",
  channel: "c-allgemein",
  server: "s-runde",
  emoji: "👍",
  from: { id: "u-ada", name: "Ada", avatar_url: "/api/avatars/ada.webp" },
  others: 3,
  excerpt: "hallo zusammen",
  at: AT,
};

const notice: ReactionNotice = {
  message: frame.message,
  channel: frame.channel,
  server: frame.server,
  emoji: frame.emoji,
  from: frame.from,
  others: 3,
  excerpt: frame.excerpt,
  at: AT,
};

afterEach(() => setLocale("de", { persist: false }));

// GEL-231: the frame is checked where it is applied; one this client
// cannot show announces nothing.
describe("reactionNotice", () => {
  it("takes the frame of a server channel", () => {
    expect(reactionNotice(frame)).toEqual(notice);
  });

  it("takes a direct message's frame, which names no server", () => {
    expect(
      reactionNotice({
        ...frame,
        server: undefined,
        from: { id: "u-ada", name: "Ada", avatar_url: null },
        others: 0,
      }),
    ).toEqual({
      ...notice,
      server: null,
      from: { id: "u-ada", name: "Ada", avatar_url: null },
      others: 0,
    });
  });

  it("rejects a frame it cannot show", () => {
    const broken: Record<string, unknown>[] = [
      { ...frame, message: undefined },
      { ...frame, message: "" },
      { ...frame, channel: 7 },
      { ...frame, server: 7 },
      { ...frame, emoji: "" },
      { ...frame, from: null },
      { ...frame, from: "Ada" },
      { ...frame, from: { ...frame.from, id: undefined } },
      { ...frame, from: { ...frame.from, name: "" } },
      { ...frame, from: { ...frame.from, avatar_url: 5 } },
      { ...frame, others: -1 },
      { ...frame, others: 1.5 },
      { ...frame, others: "3" },
      { ...frame, excerpt: null },
      { ...frame, at: "gestern" },
      { ...frame, at: undefined },
    ];
    for (const value of broken)
      expect(reactionNotice(value), JSON.stringify(value)).toBeNull();
  });
});

describe("the sentence of a notice", () => {
  const by = (others: number) => ({ ...notice, others });

  it("names who reacted, and how many others did", () => {
    expect(reactionSentence(by(0))).toBe(
      "Ada hat mit 👍 auf deine Nachricht reagiert",
    );
    expect(reactionSentence(by(1))).toBe(
      "Ada und 1 weitere Person haben mit 👍 auf deine Nachricht reagiert",
    );
    expect(reactionSentence(by(3))).toBe(
      "Ada und 3 weitere haben mit 👍 auf deine Nachricht reagiert",
    );
  });

  it("says that a bot reacted", () => {
    const from = { ...frame.from, bot: true };
    expect(reactionSentence(reactionNotice({ ...frame, from })!)).toBe(
      "Bot Ada und 3 weitere haben mit 👍 auf deine Nachricht reagiert",
    );
  });

  it("says the same in English", () => {
    setLocale("en", { persist: false });
    expect(reactionSentence(by(0))).toBe("Ada reacted with 👍 to your message");
    expect(reactionSentence(by(1))).toBe(
      "Ada and 1 other reacted with 👍 to your message",
    );
    expect(reactionSentence(by(3))).toBe(
      "Ada and 3 others reacted with 👍 to your message",
    );
  });

  it("titles the system notification, the message below unless hidden", () => {
    expect(reactionNotificationText(notice, false)).toEqual({
      title: "Ada und 3 weitere haben mit 👍 auf deine Nachricht reagiert",
      body: "hallo zusammen",
    });
    expect(reactionNotificationText(notice, true)).toEqual({
      title: "Ada und 3 weitere haben mit 👍 auf deine Nachricht reagiert",
      body: "",
    });
  });
});

describe("announcing a notice", () => {
  const inFront: NoticeDevice = {
    toasts: true,
    desktop: true,
    openConversationSound: false,
    hidden: false,
    focused: true,
    viewingChannelId: "c-other",
    doNotDisturb: false,
    now: Date.parse(AT) + 500,
    announcedElsewhere: false,
  };
  const behind = { ...inFront, hidden: true, focused: false };
  const nothing = { toast: false, desktop: false, sound: false };

  it("pops up with its cue in front, and notifies the system behind", () => {
    expect(reactionNoticeDecision(notice, inFront)).toEqual({
      toast: true,
      desktop: false,
      sound: true,
    });
    expect(reactionNoticeDecision(notice, behind)).toMatchObject({
      desktop: true,
    });
  });

  it("stays quiet while its conversation is read", () => {
    expect(
      reactionNoticeDecision(notice, {
        ...inFront,
        viewingChannelId: notice.channel,
      }),
    ).toEqual(nothing);
    // On screen behind another window, it is not being read.
    expect(
      reactionNoticeDecision(notice, {
        ...inFront,
        focused: false,
        viewingChannelId: notice.channel,
      }),
    ).toMatchObject({ toast: false, desktop: true });
  });

  it("says nothing during do not disturb", () => {
    for (const device of [inFront, behind])
      expect(
        reactionNoticeDecision(notice, { ...device, doNotDisturb: true }),
      ).toEqual(nothing);
  });

  it("follows the device's switches", () => {
    expect(
      reactionNoticeDecision(notice, { ...inFront, toasts: false }),
    ).toMatchObject({ toast: false });
    expect(
      reactionNoticeDecision(notice, { ...behind, desktop: false }),
    ).toMatchObject({ desktop: false });
  });

  it("leaves the system notification to the client that announces it", () => {
    expect(
      reactionNoticeDecision(notice, { ...behind, announcedElsewhere: true }),
    ).toMatchObject({ desktop: false });
  });

  it("drops a notice that comes too late to be news", () => {
    expect(
      reactionNoticeDecision(notice, {
        ...behind,
        now: Date.parse(AT) + 60_000,
      }),
    ).toEqual(nothing);
  });
});
