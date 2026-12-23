import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import type { NoticeDevice } from "../messages/messageNotices.ts";
import {
  reminderNotice,
  reminderNoticeDecision,
  reminderNotificationText,
} from "./reminderNotices.ts";

const AT = "2026-12-19T09:00:00.000Z";
const fields = {
  id: "r1",
  message: "m1",
  channel: "c1",
  server: "s1",
  from: { id: "u2", name: "Bea", avatar_url: null },
  excerpt: "Wer bringt den Beamer mit?",
  at: AT,
};
const notice = reminderNotice({ op: "bm", n: fields })!;

afterEach(() => setLocale("de", { persist: false }));

describe("the notice of a frame `bm`", () => {
  it("is taken as the server sends it, from a deleted author too", () => {
    expect(notice).toEqual(fields);
    const deleted = { id: "u2", name: "", avatar_url: null, deleted: true };
    expect(
      reminderNotice({ op: "bm", n: { ...fields, from: deleted } })?.from,
    ).toEqual(deleted);
    // A direct message names no server.
    expect(
      reminderNotice({ op: "bm", n: { ...fields, server: undefined } })?.server,
    ).toBeNull();
  });

  it("is none where the bookmarks only changed or a field is missing", () => {
    expect(reminderNotice({ op: "bm" })).toBeNull();
    expect(reminderNotice({ op: "bm", n: null })).toBeNull();
    for (const field of ["id", "message", "channel", "from", "excerpt", "at"])
      expect(
        reminderNotice({ op: "bm", n: { ...fields, [field]: undefined } }),
        field,
      ).toBeNull();
  });
});

it("says who wrote the message and what, or only that a reminder is due", () => {
  expect(reminderNotificationText(notice, false)).toEqual({
    title: "Erinnerung: Nachricht von Bea",
    body: "Wer bringt den Beamer mit?",
  });
  expect(reminderNotificationText(notice, true)).toEqual({
    title: "Erinnerung an eine gespeicherte Nachricht",
    body: "",
  });
  setLocale("en", { persist: false });
  expect(reminderNotificationText(notice, false).title).toBe(
    "Reminder: message from Bea",
  );
  expect(reminderNotificationText(notice, true).title).toBe(
    "Reminder of a saved message",
  );
});

it("says that a bot or a webhook wrote the message", () => {
  const title = (kind: object) =>
    reminderNotificationText(
      reminderNotice({
        op: "bm",
        n: { ...fields, from: { ...fields.from, ...kind } },
      })!,
      false,
    ).title;
  expect(title({ bot: true })).toBe("Erinnerung: Nachricht von Bot Bea");
  expect(title({ bot: true, webhook: true })).toBe(
    "Erinnerung: Nachricht von Webhook Bea",
  );
});

describe("where a reminder shows", () => {
  const inFront: NoticeDevice = {
    toasts: true,
    desktop: true,
    openConversationSound: false,
    hidden: false,
    focused: true,
    viewingChannelId: undefined,
    doNotDisturb: false,
    announcedElsewhere: false,
    now: Date.parse(AT) + 1_000,
  };

  it("pops up with the cue in front, also in the message's conversation", () => {
    for (const viewingChannelId of [undefined, "c2", "c1"])
      expect(
        reminderNoticeDecision(notice, { ...inFront, viewingChannelId }),
      ).toEqual({ toast: true, desktop: false, sound: true });
  });

  it("is a system notification too behind another window", () => {
    expect(
      reminderNoticeDecision(notice, { ...inFront, focused: false }),
    ).toEqual({ toast: true, desktop: true, sound: false });
  });

  it("stays quiet in do not disturb", () => {
    expect(
      reminderNoticeDecision(notice, { ...inFront, doNotDisturb: true }),
    ).toEqual({ toast: false, desktop: false, sound: false });
  });
});
