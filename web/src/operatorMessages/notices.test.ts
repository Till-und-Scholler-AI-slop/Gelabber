import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import {
  dmNoticeDecision,
  type DmNoticeSituation,
} from "../messages/notify.ts";
import { operatorNotificationText } from "./notices.ts";

const inFront: DmNoticeSituation = {
  toasts: true,
  desktop: true,
  openConversationSound: false,
  hidden: false,
  focused: true,
  viewing: false,
  doNotDisturb: false,
  ageMs: 0,
  announcedElsewhere: false,
};
const behind = { ...inFront, hidden: true, focused: false };

afterEach(() => setLocale("de", { persist: false }));

// GEL-191: an official message is announced like a direct message.
describe("announcing an official message", () => {
  it("pops up with its cue in front, and notifies the system behind", () => {
    expect(dmNoticeDecision(inFront)).toEqual({
      toast: true,
      desktop: false,
      sound: true,
    });
    expect(dmNoticeDecision(behind)).toMatchObject({ desktop: true });
  });

  it("stays quiet while its page is read, and during do not disturb", () => {
    expect(dmNoticeDecision({ ...inFront, viewing: true })).toEqual({
      toast: false,
      desktop: false,
      sound: false,
    });
    for (const situation of [inFront, behind])
      expect(dmNoticeDecision({ ...situation, doNotDisturb: true })).toEqual({
        toast: false,
        desktop: false,
        sound: false,
      });
  });

  it("follows the device's switches", () => {
    expect(dmNoticeDecision({ ...inFront, toasts: false })).toMatchObject({
      toast: false,
    });
    expect(dmNoticeDecision({ ...behind, desktop: false })).toMatchObject({
      desktop: false,
    });
  });

  it("leaves the system notification to the client that announces it", () => {
    expect(
      dmNoticeDecision({ ...behind, announcedElsewhere: true }),
    ).toMatchObject({ desktop: false });
  });

  it("is titled by the conversation, and hides the text when asked to", () => {
    expect(
      operatorNotificationText("gelabber.example", "Wartung **heute**", false),
    ).toEqual({
      title: "gelabber.example (Operator)",
      body: "Wartung heute",
    });
    expect(
      operatorNotificationText("gelabber.example", "Wartung", true),
    ).toEqual({
      title: "gelabber.example (Operator)",
      body: "Neue offizielle Nachricht",
      noCount: true,
    });
    setLocale("en", { persist: false });
    expect(
      operatorNotificationText("gelabber.example", "Wartung", true).body,
    ).toBe("New official message");
  });
});
