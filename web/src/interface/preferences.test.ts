import { describe, expect, it } from "vitest";

import { parsePreferences, UI_SCALES } from "./preferences.ts";

describe("interface preferences", () => {
  it("keeps the compact text size unless another one was chosen", () => {
    expect(parsePreferences(null).uiScale).toBe("compact");
    expect(parsePreferences({ compactRooms: true }).uiScale).toBe("compact");
    expect(parsePreferences({ uiScale: "huge" }).uiScale).toBe("compact");
    expect(parsePreferences({ uiScale: "large" }).uiScale).toBe("large");
  });

  it("double taps with 👍 until another emoji is chosen (GEL-100)", () => {
    expect(parsePreferences(null).defaultReaction).toBe("👍");
    expect(parsePreferences({ defaultReaction: 1 }).defaultReaction).toBe("👍");
    expect(parsePreferences({ defaultReaction: "🎉" }).defaultReaction).toBe(
      "🎉",
    );
  });

  it("converts emoticons only once switched on (GEL-344)", () => {
    expect(parsePreferences(null).emoticons).toBe(false);
    expect(parsePreferences({ compactRooms: true }).emoticons).toBe(false);
    expect(parsePreferences({ emoticons: true }).emoticons).toBe(true);
  });

  it("shows spoilers on a click unless another choice was made (GEL-112)", () => {
    expect(parsePreferences({ emoticons: true }).spoilers).toBe("click");
    expect(parsePreferences({ spoilers: "never" }).spoilers).toBe("click");
    expect(parsePreferences({ spoilers: "moderated" }).spoilers).toBe(
      "moderated",
    );
  });

  it("shortens busy voice channels until names are asked for (GEL-165)", () => {
    expect(parsePreferences({ compactRooms: true }).participantNames).toBe(
      false,
    );
    expect(parsePreferences({ participantNames: true }).participantNames).toBe(
      true,
    );
  });

  it("scales the interface by an eighth per step", () => {
    expect(UI_SCALES).toEqual({ compact: 1, standard: 1.125, large: 1.25 });
  });
});
