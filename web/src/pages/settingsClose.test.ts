import { describe, expect, it } from "vitest";

import {
  escapeClosesSettings,
  isSettingsPath,
  isWorkspacePlace,
  nextSettingsOrigin,
  serverSettingsFallback,
} from "./settingsClose.ts";

describe("where settings close to", () => {
  it("knows the settings pages", () => {
    for (const path of [
      "/settings",
      "/settings/",
      "/settings/audio",
      "/s/s1/settings",
      "/s/s1/settings/",
    ])
      expect(isSettingsPath(path), path).toBe(true);
    for (const path of [
      "/s/s1",
      "/s/s1/c/settings",
      "/d/settings",
      "/settingsx",
    ])
      expect(isSettingsPath(path), path).toBe(false);
  });

  it("knows the workspace places settings can return to", () => {
    for (const path of [
      "/",
      "/s/s1",
      "/s/s1/c/c1",
      "/s/s1/whiteboard",
      "/d",
      "/d/abc",
      "/d/friends",
      "/discover",
      "/join-requests",
      "/operator",
      "/operator/servers",
    ])
      expect(isWorkspacePlace(path), path).toBe(true);
    for (const path of ["/s/s1/settings", "/settings/audio", "/login", "/dx"])
      expect(isWorkspacePlace(path), path).toBe(false);
  });

  it("keeps the last workspace place while settings are open", () => {
    const opened = nextSettingsOrigin(null, "/d/abc", "/d/abc");
    expect(opened).toBe("/d/abc");
    expect(
      nextSettingsOrigin(opened, "/settings/audio", "/settings/audio"),
    ).toBe("/d/abc");
    expect(nextSettingsOrigin(opened, "/s/s1/settings", "/s/s1/settings")).toBe(
      "/d/abc",
    );
    expect(nextSettingsOrigin(opened, "/discover", "/discover?q=rust")).toBe(
      "/discover?q=rust",
    );
  });

  it("forgets the origin outside the workspace", () => {
    for (const [pathname, href] of [
      ["/login", "/login?redirect=%2Fsettings%2Fkonto"],
      ["/invite/x1", "/invite/x1"],
      ["/register", "/register"],
    ])
      expect(nextSettingsOrigin("/d/abc", pathname, href), pathname).toBeNull();
  });

  it("falls back to the server's last channel", () => {
    expect(serverSettingsFallback("s1", "c9")).toBe("/s/s1/c/c9");
    expect(serverSettingsFallback("s1", undefined)).toBe("/s/s1");
  });
});

describe("Esc in settings", () => {
  const plain = {
    key: "Escape",
    repeat: false,
    isComposing: false,
    defaultPrevented: false,
    shiftKey: false,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    target: null as EventTarget | null,
  };
  const on = (tagName: string) => ({ tagName }) as unknown as EventTarget;

  it("closes on a plain Esc nothing else used", () => {
    expect(escapeClosesSettings(plain, false)).toBe(true);
    for (const other of [
      { defaultPrevented: true },
      { shiftKey: true },
      { ctrlKey: true },
      { metaKey: true },
      { altKey: true },
      { repeat: true },
      { isComposing: true },
      { key: "Enter" },
    ])
      expect(
        escapeClosesSettings({ ...plain, ...other }, false),
        JSON.stringify(other),
      ).toBe(false);
    expect(escapeClosesSettings(plain, true)).toBe(false);
    expect(
      escapeClosesSettings({ ...plain, target: on("SELECT") }, false),
    ).toBe(false);
    expect(escapeClosesSettings({ ...plain, target: on("INPUT") }, false)).toBe(
      true,
    );
  });
});
