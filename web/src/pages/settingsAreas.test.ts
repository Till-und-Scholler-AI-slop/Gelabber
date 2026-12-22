import { describe, expect, it } from "vitest";

import { entrySettingsArea, visibleSettingsAreas } from "./settingsAreas.ts";

const ids = (...args: Parameters<typeof visibleSettingsAreas>) =>
  visibleSettingsAreas(...args).map((area) => area.id);

describe("settings areas", () => {
  it("lists Feedback only while the instance takes it", () => {
    expect(ids(false)).not.toContain("feedback");
    expect(ids(true)).toContain("feedback");
  });

  it("lists Chat after Appearance", () => {
    expect(ids(false)[ids(false).indexOf("appearance") + 1]).toBe("chat");
  });

  // GEL-210.
  it("opens Audio in a call, else the last area, else Appearance", () => {
    expect(entrySettingsArea(false, undefined, false)).toBe("appearance");
    expect(entrySettingsArea(false, "security", false)).toBe("security");
    expect(entrySettingsArea(true, "security", false)).toBe("audio");
    expect(entrySettingsArea(true, undefined, false)).toBe("audio");
    // An area that went, or that the instance no longer has.
    expect(entrySettingsArea(false, "gone", false)).toBe("appearance");
    expect(entrySettingsArea(false, "feedback", false)).toBe("appearance");
    expect(entrySettingsArea(false, "feedback", true)).toBe("feedback");
  });

  it("always lists App, installed or not", () => {
    // Once installed it still offers the desktop app and says it is installed.
    expect(ids(false)).toContain("app");
    expect(ids(true)).toContain("app");
  });
});
