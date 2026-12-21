// GEL-111: the status is text, emoji and end, saved as one.

import { describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import {
  nextMidnight,
  statusDraftOf,
  statusPatch,
  untilLabel,
} from "./status.ts";

// 15:00 on this device, whatever its time zone.
const now = new Date(2026, 11, 21, 15, 0);
const none = { status_text: null, status_emoji: null, status_until: null };

describe("the status a PATCH sends", () => {
  it("ends a new status at midnight here by default", () => {
    const draft = { ...statusDraftOf(none, now), text: "Im Zug", emoji: "🚆" };
    expect(draft.end).toBe("today");
    expect(statusPatch(draft, none, now)).toEqual({
      status_text: "Im Zug",
      status_emoji: "🚆",
      status_until: new Date(2026, 11, 22, 0, 0).toISOString(),
    });
    expect(nextMidnight(new Date(2026, 11, 31, 23, 59))).toEqual(
      new Date(2027, 0, 1),
    );
  });

  it("ends it after a mute's length, or never", () => {
    const draft = { text: "Pause", emoji: "", end: "1h" as const };
    expect(statusPatch(draft, none, now).status_until).toBe(
      new Date(2026, 11, 21, 16, 0).toISOString(),
    );
    expect(statusPatch({ ...draft, end: "3d" }, none, now).status_until).toBe(
      new Date(now.getTime() + 3 * 24 * 3600_000).toISOString(),
    );
    expect(
      statusPatch({ ...draft, end: "never" }, none, now).status_until,
    ).toBeNull();
  });

  it("allows an emoji without text", () => {
    expect(
      statusPatch({ text: " ", emoji: "🎧", end: "never" }, none, now),
    ).toEqual({ status_text: "", status_emoji: "🎧", status_until: null });
  });

  it("sends nothing while the status is unchanged, all three once one part changed", () => {
    const until = new Date(2026, 11, 21, 18, 30).toISOString();
    const saved = {
      status_text: "Im Zug",
      status_emoji: "🚆",
      status_until: until,
    };
    const draft = statusDraftOf(saved, now);
    expect(draft).toEqual({ text: "Im Zug", emoji: "🚆", end: "kept" });
    expect(statusPatch(draft, saved, now)).toEqual({});
    // A new emoji keeps the end it had.
    expect(statusPatch({ ...draft, emoji: "🚌" }, saved, now)).toEqual({
      status_text: "Im Zug",
      status_emoji: "🚌",
      status_until: until,
    });
    // A saved status without an end shows "Nicht löschen".
    expect(statusDraftOf({ ...saved, status_until: null }, now).end).toBe(
      "never",
    );
  });

  it("clears all three when text and emoji are gone", () => {
    const saved = {
      status_text: "Im Zug",
      status_emoji: null,
      status_until: null,
    };
    expect(
      statusPatch({ text: "", emoji: "", end: "never" }, saved, now),
    ).toEqual({ status_text: "", status_emoji: "", status_until: null });
    expect(statusPatch({ text: "", emoji: "", end: "1h" }, none, now)).toEqual(
      {},
    );
  });

  it("edits a status whose end has passed as none", () => {
    const saved = {
      status_text: "Im Zug",
      status_emoji: "🚆",
      status_until: new Date(2026, 11, 21, 14, 0).toISOString(),
    };
    expect(statusDraftOf(saved, now)).toEqual({
      text: "",
      emoji: "",
      end: "today",
    });
  });
});

describe("the end a saved status keeps", () => {
  it("is today again when it is the coming midnight", () => {
    const saved = {
      status_text: "Im Zug",
      status_emoji: null,
      status_until: nextMidnight(now).toISOString(),
    };
    const draft = statusDraftOf(saved, now);
    expect(draft.end).toBe("today");
    expect(statusPatch(draft, saved, now)).toEqual({});
  });

  it("says until when, with the day once it is not today", () => {
    setLocale("de", { persist: false });
    expect(untilLabel(new Date(2026, 11, 21, 18, 30).toISOString(), now)).toBe(
      "Bis 18:30",
    );
    expect(untilLabel(new Date(2026, 11, 22, 9, 0).toISOString(), now)).toMatch(
      /^Bis Di\.?, 09:00$/,
    );
  });
});
