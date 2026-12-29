import { afterEach, describe, expect, it } from "vitest";

import { setLocale } from "../i18n/locale.ts";
import { operatorNotificationText } from "./notices.ts";

afterEach(() => setLocale("de", { persist: false }));

// GEL-191: an official message is announced like a direct message.
describe("announcing an official message", () => {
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
