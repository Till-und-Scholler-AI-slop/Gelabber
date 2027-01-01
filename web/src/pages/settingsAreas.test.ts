import { describe, expect, it } from "vitest";

import {
  entrySettingsArea,
  settingsAreas,
  settingsParent,
  settingsPlace,
} from "./settingsAreas.ts";

describe("settings pages", () => {
  it("have Feedback only while the instance takes it", () => {
    expect(settingsAreas(false)).not.toContain("feedback");
    expect(settingsAreas(true)).toContain("feedback");
  });

  it("know the page a page of its own is behind", () => {
    expect(settingsParent("themes")).toBe("appearance");
    expect(settingsParent("appearance")).toBeUndefined();
  });

  // GEL-210.
  it("open sound and video in a call, else the last page, else Appearance", () => {
    expect(entrySettingsArea(false, undefined, false)).toBe("appearance");
    expect(entrySettingsArea(false, "security", false)).toBe("security");
    expect(entrySettingsArea(true, "security", false)).toBe("media");
    // A page that moved, that went, or that the instance no longer has.
    expect(entrySettingsArea(false, "audio", false)).toBe("media");
    expect(entrySettingsArea(false, "gone", false)).toBe("appearance");
    expect(entrySettingsArea(false, "feedback", false)).toBe("appearance");
    expect(entrySettingsArea(false, "feedback", true)).toBe("feedback");
  });

  // Mails already sent, older desktop apps and bookmarks (GEL-257, GEL-919).
  it.each([
    ["profil", "", "profile", ""],
    ["konto", "", "security", ""],
    ["security", "devices", "devices", ""],
    ["security", "device=ABCD", "devices", "device=ABCD"],
    ["security", "password", "security", "password"],
    ["blocked", "", "privacy", "blocked"],
    ["appearance", "language", "app", "language"],
    ["chat", "", "appearance", "messages"],
    ["audio", "output", "media", "output"],
    ["audio", "diagnostics", "diagnostics", ""],
    ["audio", "call-sounds", "sounds", ""],
    ["video", "", "media", "camera"],
    ["notifications", "lock-screen", "privacy", "lock-screen"],
    ["advanced", "", "app", "support"],
    ["about", "whats-new", "app", "about"],
  ])("%s#%s leads to %s#%s", (id, part, area, at) => {
    expect(settingsPlace(id, part)).toEqual({ area, part: at });
  });

  it("does not know an address that never was", () => {
    expect(settingsPlace("gone", "")).toBeUndefined();
  });
});
