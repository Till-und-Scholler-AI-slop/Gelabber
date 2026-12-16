import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import {
  operatorNoticeDecision,
  operatorNotificationText,
  type OperatorNoticeSituation,
} from "./notices.ts";

const inFront: OperatorNoticeSituation = {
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
    expect(operatorNoticeDecision(inFront)).toEqual({
      toast: true,
      desktop: false,
      sound: true,
    });
    expect(operatorNoticeDecision(behind)).toMatchObject({ desktop: true });
  });

  it("stays quiet while its page is read, and during do not disturb", () => {
    expect(operatorNoticeDecision({ ...inFront, viewing: true })).toEqual({
      toast: false,
      desktop: false,
      sound: false,
    });
    for (const situation of [inFront, behind])
      expect(
        operatorNoticeDecision({ ...situation, doNotDisturb: true }),
      ).toEqual({ toast: false, desktop: false, sound: false });
  });

  it("follows the device's switches", () => {
    expect(operatorNoticeDecision({ ...inFront, toasts: false })).toMatchObject(
      { toast: false },
    );
    expect(operatorNoticeDecision({ ...behind, desktop: false })).toMatchObject(
      { desktop: false },
    );
  });

  it("leaves the system notification to the client that announces it", () => {
    expect(
      operatorNoticeDecision({ ...behind, announcedElsewhere: true }),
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
