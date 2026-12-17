import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const fixture = vi.hoisted(() => ({
  api: vi.fn(),
  logOut: vi.fn(),
}));
vi.mock("../api/client.ts", async (original) => ({
  ...(await original<typeof import("../api/client.ts")>()),
  api: fixture.api,
}));
vi.mock("../components/logout.tsx", () => ({ logOut: fixture.logOut }));

import { ApiError } from "../api/client.ts";
import { setLocale } from "../i18n/locale.ts";
import {
  deviceLabel,
  failsInDialog,
  lastActiveLabel,
  sessionLine,
  sessionsKey,
  signOutDevices,
  signOutHere,
  type DeviceClient,
  type DeviceOs,
} from "./devices.ts";

afterEach(() => setLocale("de", { persist: false }));

const device = (
  client: DeviceClient,
  os: DeviceOs,
  version: string | null = null,
) => ({ client, os, version });

describe("deviceLabel", () => {
  it("names the app and browsers with their version and system", () => {
    for (const [session, label] of [
      [device("desktop", "linux", "0.22"), "Gelabber 0.22 für Linux"],
      [device("firefox", "windows", "133"), "Firefox 133 unter Windows"],
      [device("chrome", "android", "131"), "Chrome 131 unter Android"],
      [device("edge", "windows", "131"), "Edge 131 unter Windows"],
      [device("safari", "ios", "18"), "Safari 18 unter iOS"],
    ] as const)
      expect(deviceLabel(session)).toBe(label);
  });

  it("leaves out a version or system it does not know", () => {
    for (const [session, label] of [
      [device("desktop", "linux"), "Gelabber für Linux"],
      [device("firefox", "windows"), "Firefox unter Windows"],
      [device("browser", "macos"), "Browser unter macOS"],
      [device("desktop", "other", "0.22"), "Gelabber 0.22"],
      [device("firefox", "other"), "Firefox"],
      [device("browser", "other"), "Browser"],
    ] as const)
      expect(deviceLabel(session)).toBe(label);
  });

  it("calls a client it cannot tell an unknown device", () => {
    expect(deviceLabel(device("unknown", "linux"))).toBe("Unbekanntes Gerät");
    expect(deviceLabel(device("unknown", "other"))).toBe("Unbekanntes Gerät");
  });

  it("speaks English with the interface", () => {
    setLocale("en", { persist: false });
    for (const [session, label] of [
      [device("desktop", "windows", "0.22"), "Gelabber 0.22 for Windows"],
      [device("firefox", "linux", "133"), "Firefox 133 on Linux"],
      [device("browser", "android"), "Browser on Android"],
      [device("unknown", "other"), "Unknown device"],
    ] as const)
      expect(deviceLabel(session)).toBe(label);
  });
});

describe("sessionLine", () => {
  const now = new Date(2026, 4, 11, 9, 30);
  const session = {
    created_at: new Date(2026, 4, 3, 12).toISOString(),
    last_used_at: new Date(2026, 4, 10, 12).toISOString(),
    current: false,
  };

  it("says when the device signed in and when it was last active", () => {
    expect(sessionLine(session, now)).toBe(
      "Angemeldet am 3. Mai 2026 · Zuletzt aktiv: gestern",
    );
    expect(sessionLine({ ...session, current: true }, now)).toBe(
      "Angemeldet am 3. Mai 2026 · Zuletzt aktiv: gerade eben",
    );
    setLocale("en", { persist: false });
    expect(sessionLine(session, now)).toBe(
      "Signed in 3 May 2026 · Last active: yesterday",
    );
  });
});

describe("lastActiveLabel", () => {
  // Local times, so the calendar day is the reader's.
  const now = new Date(2026, 10, 11, 9, 30);
  const at = (d: number, h = 12) => new Date(2026, 10, d, h).toISOString();
  const other = (last_used_at: string) =>
    lastActiveLabel({ last_used_at, current: false }, now);

  it("says just now for this device, whatever the time", () => {
    expect(lastActiveLabel({ last_used_at: at(1), current: true }, now)).toBe(
      "Zuletzt aktiv: gerade eben",
    );
  });

  it("names the local calendar day of another device", () => {
    expect(other(new Date(2026, 10, 11, 0, 5).toISOString())).toBe(
      "Zuletzt aktiv: heute",
    );
    // Late yesterday is yesterday, though less than a day ago.
    expect(other(new Date(2026, 10, 10, 23, 50).toISOString())).toBe(
      "Zuletzt aktiv: gestern",
    );
    expect(other(at(9, 1))).toBe("Zuletzt aktiv: vor 2 Tagen");
    expect(other(new Date(2026, 9, 30, 8).toISOString())).toBe(
      "Zuletzt aktiv: vor 12 Tagen",
    );
  });

  it("reads a time ahead of this clock as today", () => {
    expect(other(new Date(2026, 10, 11, 10).toISOString())).toBe(
      "Zuletzt aktiv: heute",
    );
  });

  it("speaks English with the interface", () => {
    setLocale("en", { persist: false });
    expect(lastActiveLabel({ last_used_at: at(1), current: true }, now)).toBe(
      "Last active: just now",
    );
    expect(other(at(10))).toBe("Last active: yesterday");
    expect(other(at(1))).toBe("Last active: 10 days ago");
  });
});

describe("signOutDevices", () => {
  const USER = "00000000-0000-0000-0000-000000000001";
  const OTHER = { id: "00000000-0000-0000-0000-0000000000aa" };
  let client: QueryClient;
  let invalidate: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    fixture.api.mockReset();
    fixture.logOut.mockReset();
    client = new QueryClient();
    invalidate = vi.spyOn(client, "invalidateQueries");
  });

  it("ends another device with the password, then fetches the list again", async () => {
    fixture.api.mockResolvedValue(null);
    await signOutDevices(OTHER, "hunter22", USER, client);
    expect(fixture.api).toHaveBeenCalledWith(`/auth/sessions/${OTHER.id}`, {
      method: "DELETE",
      body: { current_password: "hunter22" },
    });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: sessionsKey(USER) });
    expect(fixture.logOut).not.toHaveBeenCalled();
  });

  it("ends all other devices with the password, then fetches the list again", async () => {
    fixture.api.mockResolvedValue(null);
    await signOutDevices("others", "hunter22", USER, client);
    expect(fixture.api).toHaveBeenCalledWith("/auth/sessions/revoke-others", {
      method: "POST",
      body: { current_password: "hunter22" },
    });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: sessionsKey(USER) });
    expect(fixture.logOut).not.toHaveBeenCalled();
  });

  it("only refreshes the list for a device that is gone already", async () => {
    fixture.api.mockRejectedValue(new ApiError("not_found", 404, "gone"));
    await signOutDevices(OTHER, "hunter22", USER, client);
    expect(invalidate).toHaveBeenCalledWith({ queryKey: sessionsKey(USER) });
  });

  it("reports any other failure and keeps the list", async () => {
    fixture.api.mockRejectedValue(new ApiError("internal", 500, "boom"));
    await expect(
      signOutDevices("others", "hunter22", USER, client),
    ).rejects.toThrow("boom");
    expect(invalidate).not.toHaveBeenCalled();
  });
});

describe("failsInDialog", () => {
  it("keeps a wrong password, a fresh sign-in and a rate limit in the dialog", () => {
    for (const [code, status] of [
      ["validation_failed", 422],
      ["reauth_required", 403],
      ["rate_limited", 429],
    ] as const)
      expect(failsInDialog(new ApiError(code, status, "no")), code).toBe(true);
  });

  it("puts any other failure on the row: the devices are still signed in", () => {
    expect(failsInDialog(new ApiError("internal", 500, "boom"))).toBe(false);
    expect(failsInDialog(new TypeError("Failed to fetch"))).toBe(false);
  });
});

describe("signOutHere", () => {
  beforeEach(() => {
    fixture.api.mockReset();
    fixture.logOut.mockReset();
  });

  it("signs this device out as the user panel does", async () => {
    fixture.logOut.mockResolvedValue(true);
    await expect(signOutHere()).resolves.toBe("signedOutHere");
    expect(fixture.logOut).toHaveBeenCalledOnce();
    expect(fixture.api).not.toHaveBeenCalled();
  });

  it("stays when signing out here was called off", async () => {
    fixture.logOut.mockResolvedValue(false);
    await expect(signOutHere()).resolves.toBe("stayed");
  });
});
